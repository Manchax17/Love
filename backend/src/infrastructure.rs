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
        clean_object(pool, storage, &key).await?;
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
