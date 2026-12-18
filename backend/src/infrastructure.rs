use std::{env, time::Duration};

use axum::{body::Bytes, http::Uri};
use object_store::{
    ClientOptions, ObjectStoreExt,
    aws::{AmazonS3, AmazonS3Builder},
    path::Path,
};
use sqlx::PgPool;

use crate::error::ApiError;

#[derive(Clone)]
pub(crate) struct Storage(AmazonS3);

impl Storage {
    pub fn from_env() -> Result<Self, &'static str> {
        let endpoint = env::var("S3_ENDPOINT").unwrap_or_else(|_| "http://127.0.0.1:19000".into());
        let uri = endpoint.parse::<Uri>().map_err(|_| "invalid S3_ENDPOINT")?;
        let local_http = uri.scheme_str() == Some("http") && uri.host() == Some("127.0.0.1");
        if !local_http && uri.scheme_str() != Some("https") {
            return Err("S3_ENDPOINT must be HTTPS or loopback HTTP");
        }
        let access = env::var("S3_ACCESS_KEY_ID").map_err(|_| "S3_ACCESS_KEY_ID is required")?;
        let secret =
            env::var("S3_SECRET_ACCESS_KEY").map_err(|_| "S3_SECRET_ACCESS_KEY is required")?;
        if access.is_empty() || secret.is_empty() {
            return Err("S3 credentials must not be empty");
        }
        Self::build(endpoint, access, secret, local_http)
    }

    fn build(
        endpoint: String,
        access: String,
        secret: String,
        local_http: bool,
    ) -> Result<Self, &'static str> {
        AmazonS3Builder::new()
            .with_region(env::var("S3_REGION").unwrap_or_else(|_| "garage".into()))
            .with_bucket_name(
                env::var("GARAGE_DEFAULT_BUCKET").unwrap_or_else(|_| "dateapp-private".into()),
            )
            .with_endpoint(endpoint)
            .with_access_key_id(access)
            .with_secret_access_key(secret)
            .with_disable_bulk_delete(true)
            .with_client_options(ClientOptions::new().with_timeout(Duration::from_secs(10)))
            .with_allow_http(local_http)
            .build()
            .map(Self)
            .map_err(|_| "could not configure S3 storage")
    }

    #[cfg(test)]
    pub(crate) fn unavailable_for_tests() -> Self {
        Self::build(
            "http://127.0.0.1:9".into(),
            "synthetic-access".into(),
            "synthetic-secret".into(),
            true,
        )
        .expect("valid unavailable test storage")
    }

    pub async fn put(&self, key: &str, bytes: Vec<u8>) -> Result<(), ApiError> {
        self.0
            .put(&Path::from(key), bytes.into())
            .await
            .map_err(storage_error)?;
        Ok(())
    }

    pub async fn get(&self, key: &str) -> Result<Bytes, ApiError> {
        self.0
            .get(&Path::from(key))
            .await
            .map_err(storage_error)?
            .bytes()
            .await
            .map_err(storage_error)
    }

    async fn delete(&self, key: &str) -> Result<(), object_store::Error> {
        self.0.delete(&Path::from(key)).await
    }
}

fn storage_error(_: object_store::Error) -> ApiError {
    ApiError(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        "storage_unavailable",
    )
}

pub async fn clean_objects(pool: &PgPool, storage: &Storage) -> Result<(), sqlx::Error> {
    let keys = sqlx::query_scalar::<_, String>(
        "SELECT object_key FROM object_cleanup WHERE eligible_at <= now() ORDER BY eligible_at LIMIT 32",
    ).fetch_all(pool).await?;
    for key in keys {
        if clean_object(pool, storage, &key).await.is_err() {
            tracing::warn!("could not acknowledge object cleanup");
        }
    }
    Ok(())
}

/// Reclaim the queue row under its lock before touching Garage.
///
/// Claiming first means an open attach transaction either wins the row (the
/// claim then finds nothing and the object is left alone) or this pass wins it
/// (the attach then finds no staged row and fails without publishing a photo
/// that points at a deleted object). A row whose object is referenced by a
/// live photo is stale: acknowledge it without deleting the object. Object
/// deletion errors other than "not found" retain the row for a later pass,
/// and an acknowledgement failure still surfaces after the object is gone so
/// the batch continues and a retry tolerates the absent object.
pub async fn clean_object(pool: &PgPool, storage: &Storage, key: &str) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let claimed: Option<String> = sqlx::query_scalar(
        "SELECT object_key FROM object_cleanup WHERE object_key = $1 FOR UPDATE",
    )
    .bind(key)
    .fetch_optional(&mut *tx)
    .await?;
    if claimed.is_none() {
        return Ok(());
    }
    let referenced: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM photos WHERE object_key = $1)")
            .bind(key)
            .fetch_one(&mut *tx)
            .await?;
    if referenced {
        sqlx::query("DELETE FROM object_cleanup WHERE object_key = $1")
            .bind(key)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok(());
    }
    match storage.delete(key).await {
        Ok(()) | Err(object_store::Error::NotFound { .. }) => {
            sqlx::query("DELETE FROM object_cleanup WHERE object_key = $1")
                .bind(key)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
        }
        Err(_) => tracing::warn!("object cleanup failed; entry retained"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[sqlx::test]
    async fn cleanup_pass_continues_after_one_acknowledgement_fails(pool: PgPool) {
        let storage = Storage::from_env().expect("test S3 configuration");
        let id = Uuid::new_v4();
        let older = format!("test-cleanup-older/{id}");
        let later = format!("test-cleanup-later/{id}");
        for key in [&older, &later] {
            assert!(
                storage
                    .put(key, b"disposable cleanup test object".to_vec())
                    .await
                    .is_ok(),
                "write synthetic object"
            );
        }
        sqlx::query(
            "INSERT INTO object_cleanup (object_key, eligible_at)
             VALUES ($1, now() - interval '2 minutes'), ($2, now() - interval '1 minute')",
        )
        .bind(&older)
        .bind(&later)
        .execute(&pool)
        .await
        .expect("seed two entries in a fixed order");
        // Count the attempt even though its DELETE rolls back, as in the HTTP deletion test.
        sqlx::raw_sql(
            "CREATE SEQUENCE test_cleanup_ack_attempts;
             CREATE FUNCTION test_fail_cleanup_ack() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
                 PERFORM nextval('test_cleanup_ack_attempts');
                 RAISE EXCEPTION 'synthetic cleanup acknowledgement failure';
             END;
             $$;
             CREATE TRIGGER test_fail_cleanup_ack BEFORE DELETE ON object_cleanup
             FOR EACH ROW WHEN (OLD.object_key LIKE 'test-cleanup-older/%')
             EXECUTE FUNCTION test_fail_cleanup_ack();",
        )
        .execute(&pool)
        .await
        .expect("reject acknowledgement for only the older object");

        let pass = clean_objects(&pool, &storage).await;
        let attempts: (i64, bool) =
            sqlx::query_as("SELECT last_value, is_called FROM test_cleanup_ack_attempts")
                .fetch_one(&pool)
                .await
                .expect("read acknowledgement attempts");
        let queued: Vec<String> =
            sqlx::query_scalar("SELECT object_key FROM object_cleanup ORDER BY eligible_at")
                .fetch_all(&pool)
                .await
                .expect("read retained entries");
        let older_object = storage.0.head(&Path::from(older.as_str())).await;
        let later_object = storage.0.head(&Path::from(later.as_str())).await;

        // Retry before asserting so both test objects are cleaned up even on RED.
        sqlx::query("DROP TRIGGER test_fail_cleanup_ack ON object_cleanup")
            .execute(&pool)
            .await
            .expect("restore acknowledgements");
        clean_objects(&pool, &storage).await.expect("retry cleanup");
        let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM object_cleanup")
            .fetch_one(&pool)
            .await
            .expect("read queue after retry");

        assert_eq!(attempts, (1, true));
        assert!(matches!(
            older_object,
            Err(object_store::Error::NotFound { .. })
        ));
        assert_eq!(queued, [older], "only the older entry should remain");
        assert!(matches!(
            later_object,
            Err(object_store::Error::NotFound { .. })
        ));
        assert!(pass.is_ok(), "the batch scan succeeded");
        assert_eq!(remaining, 0, "retry acknowledges the already absent object");
    }

    #[sqlx::test]
    async fn cleanup_never_deletes_an_object_referenced_by_an_open_attach(pool: PgPool) {
        use std::time::Instant;

        let storage = Storage::from_env().expect("test S3 configuration");
        let id = Uuid::new_v4();
        let key = format!("test-active/{id}");
        let owner: Uuid = sqlx::query_scalar(
            "INSERT INTO users (email, display_name, password_hash) \
             VALUES ($1, 'Alex', 'unused') RETURNING id",
        )
        .bind(format!("active-{id}@example.test"))
        .fetch_one(&pool)
        .await
        .expect("seed owner");
        let partner: Uuid = sqlx::query_scalar(
            "INSERT INTO users (email, display_name, password_hash) \
             VALUES ($1, 'Blair', 'unused') RETURNING id",
        )
        .bind(format!("partner-{id}@example.test"))
        .fetch_one(&pool)
        .await
        .expect("seed partner");
        let couple: Uuid = sqlx::query_scalar("INSERT INTO couples DEFAULT VALUES RETURNING id")
            .fetch_one(&pool)
            .await
            .expect("seed couple");
        sqlx::query(
            "INSERT INTO couple_members (user_id, couple_id, slot) VALUES ($1, $3, 1), ($2, $3, 2)",
        )
        .bind(owner)
        .bind(partner)
        .bind(couple)
        .execute(&pool)
        .await
        .expect("seed members");
        assert!(
            storage.put(&key, b"active object".to_vec()).await.is_ok(),
            "write staged object"
        );
        let eligible_at: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
            "INSERT INTO object_cleanup (object_key, eligible_at) \
             VALUES ($1, clock_timestamp() + interval '2 seconds') RETURNING eligible_at",
        )
        .bind(&key)
        .fetch_one(&pool)
        .await
        .expect("stage cleanup row");

        // Hold an attach transaction open: it references the object and has
        // already removed the staged cleanup row, but has not committed.
        let mut tx = pool.begin().await.expect("attach transaction");
        let removed: u64 = sqlx::query(
            "DELETE FROM object_cleanup WHERE object_key = $1 AND eligible_at > clock_timestamp()",
        )
        .bind(&key)
        .execute(&mut *tx)
        .await
        .expect("attach removes staged row")
        .rows_affected();
        assert_eq!(removed, 1);
        let photo: Uuid = sqlx::query_scalar(
            "INSERT INTO photos (owner_id, couple_id, object_key, byte_size) \
             VALUES ($1, $2, $3, 13) RETURNING id",
        )
        .bind(owner)
        .bind(couple)
        .bind(&key)
        .fetch_one(&mut *tx)
        .await
        .expect("attach inserts photo row");

        // Wait until the staged row becomes eligible (condition on the
        // database clock, not a fixed delay), then run a maintenance pass
        // concurrently with the still-open attach transaction.
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let due: bool = sqlx::query_scalar("SELECT clock_timestamp() >= $1::timestamptz")
                .bind(eligible_at)
                .fetch_one(&pool)
                .await
                .expect("read database clock");
            if due {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "staged row never became eligible"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        let pass_pool = pool.clone();
        let pass_storage = storage.clone();
        let pass = tokio::spawn(async move { clean_objects(&pass_pool, &pass_storage).await });
        let object_deadline = Instant::now() + Duration::from_secs(4);
        loop {
            if matches!(
                storage.0.head(&Path::from(key.as_str())).await,
                Err(object_store::Error::NotFound { .. })
            ) {
                break;
            }
            if pass.is_finished() || Instant::now() >= object_deadline {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        tx.commit().await.expect("commit attach transaction");
        let _ = pass.await;

        let survived = storage.get(&key).await;
        // Clean up the synthetic photo and object even when the assertion fails.
        sqlx::query("DELETE FROM photos WHERE id = $1")
            .bind(photo)
            .execute(&pool)
            .await
            .expect("remove synthetic photo");
        clean_objects(&pool, &storage)
            .await
            .expect("final cleanup pass");

        assert!(
            matches!(&survived, Ok(bytes) if bytes.as_ref() == b"active object"),
            "maintenance must not delete an object referenced by a committed photo"
        );
    }
}
