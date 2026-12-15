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

pub async fn clean_object(pool: &PgPool, storage: &Storage, key: &str) -> Result<(), sqlx::Error> {
    match storage.delete(key).await {
        Ok(()) | Err(object_store::Error::NotFound { .. }) => {
            sqlx::query("DELETE FROM object_cleanup WHERE object_key = $1")
                .bind(key)
                .execute(pool)
                .await?;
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
}
