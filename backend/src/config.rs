use std::{env, net::SocketAddr};

pub struct Config {
    pub bind_addr: SocketAddr,
    pub database_url: String,
    pub location_ttl_seconds: i32,
}

impl Config {
    pub fn from_env() -> Result<Self, &'static str> {
        let bind_addr = env::var("BIND_ADDR")
            .unwrap_or_else(|_| "127.0.0.1:3000".into())
            .parse()
            .map_err(|_| "BIND_ADDR must be an IP address and port")?;
        let database_url = env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is required")?;
        if database_url.trim().is_empty() {
            return Err("DATABASE_URL is required");
        }
        let location_ttl_seconds = env::var("LOCATION_TTL_SECONDS")
            .unwrap_or_else(|_| "900".into())
            .parse()
            .map_err(|_| "LOCATION_TTL_SECONDS must be an integer")?;
        Ok(Self {
            location_ttl_seconds,
            bind_addr,
            database_url,
        })
    }
}
