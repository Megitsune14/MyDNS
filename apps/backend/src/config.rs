//! Typed configuration, read once from the environment at startup.
//!
//! Nothing else in the crate reads environment variables. The one exception is
//! `RUST_LOG`, which the log subscriber reads in `main`.

use std::{
    env,
    ffi::OsString,
    fmt,
    net::{IpAddr, SocketAddr},
    path::PathBuf,
};

const DEFAULT_ADMIN_PASSWORD: &str = "changeme";
const DEFAULT_JWT_SECRET: &str = "dev-secret-change-me";
/// Values published in this repository: the defaults above, plus the examples
/// in `deploy/docker-compose.yml` and `.env.example`.
const PUBLIC_SECRETS: [&str; 4] = [
    DEFAULT_ADMIN_PASSWORD,
    DEFAULT_JWT_SECRET,
    "change-this-secret",
    "change-this-secret-in-production",
];

#[derive(Debug)]
pub struct Config {
    pub dns_addr: SocketAddr,
    /// The HTTP server always listens on every interface.
    pub http_port: u16,
    pub data_dir: PathBuf,
    /// The built React app.
    pub frontend_dir: PathBuf,
    pub admin_username: String,
    pub admin_password: Secret,
    pub jwt_secret: Secret,
    pub database: DatabaseConfig,
    /// Accepted but suspicious settings, for the caller to log.
    pub warnings: Vec<String>,
}

#[derive(Debug)]
pub enum DatabaseConfig {
    Sqlite { path: PathBuf },
    Postgres { url: Secret },
    Mongodb { uri: Secret },
}

impl DatabaseConfig {
    /// The `DB_BACKEND` value that selects this backend.
    pub fn backend(&self) -> &'static str {
        match self {
            Self::Sqlite { .. } => "sqlite",
            Self::Postgres { .. } => "postgres",
            Self::Mongodb { .. } => "mongodb",
        }
    }
}

/// A value that must not reach logs: `Debug` redacts it.
pub struct Secret(String);

impl Secret {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{name}={value:?} is invalid: expected {expected}")]
    Invalid {
        name: &'static str,
        value: String,
        expected: &'static str,
    },
    #[error("{name} is not valid Unicode")]
    NotUnicode { name: &'static str },
    #[error("DB_BACKEND=postgres needs DATABASE_URL to be a postgres:// or postgresql:// URL")]
    PostgresUrl,
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| env::var_os(name))
    }

    /// Builds the configuration from any variable source. An empty value counts
    /// as unset, so Compose's `${VAR:-}` falls back to the default.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<OsString>) -> Result<Self, ConfigError> {
        let get = |name: &'static str| {
            lookup(name)
                .filter(|value| !value.is_empty())
                .map(|value| value.into_string())
                .transpose()
                .map_err(|_| ConfigError::NotUnicode { name })
        };
        let mut warnings = Vec::new();

        let dns_port = port("DNS_PORT", get("DNS_PORT")?, 53)?;
        let dns_bind = get("DNS_BIND")?.unwrap_or_else(|| "0.0.0.0".into());
        let dns_ip: IpAddr = dns_bind.trim().parse().map_err(|_| ConfigError::Invalid {
            name: "DNS_BIND",
            value: dns_bind,
            expected: "an IP address",
        })?;
        let data_dir = PathBuf::from(get("DATA_DIR")?.unwrap_or_else(|| "/data".into()));

        let backend = get("DB_BACKEND")?.unwrap_or_else(|| "sqlite".into());
        let database_url = get("DATABASE_URL")?;
        let mongodb_uri = get("MONGODB_URI")?;
        let mut ignored = |name: &str, value: &Option<String>| {
            if value.is_some() {
                warnings.push(format!("{name} is set but DB_BACKEND={backend} ignores it"));
            }
        };
        let database = match backend.as_str() {
            "sqlite" => {
                ignored("DATABASE_URL", &database_url);
                ignored("MONGODB_URI", &mongodb_uri);
                DatabaseConfig::Sqlite {
                    path: data_dir.join("mydns.db"),
                }
            }
            "postgres" => {
                ignored("MONGODB_URI", &mongodb_uri);
                let url = database_url
                    .filter(|url| {
                        url.starts_with("postgres://") || url.starts_with("postgresql://")
                    })
                    .ok_or(ConfigError::PostgresUrl)?;
                DatabaseConfig::Postgres { url: Secret(url) }
            }
            "mongodb" => {
                ignored("DATABASE_URL", &database_url);
                let uri = mongodb_uri.unwrap_or_else(|| "mongodb://localhost:27017/mydns".into());
                DatabaseConfig::Mongodb { uri: Secret(uri) }
            }
            _ => {
                return Err(ConfigError::Invalid {
                    name: "DB_BACKEND",
                    value: backend,
                    expected: "sqlite, postgres or mongodb",
                });
            }
        };

        let mut secret = |name: &'static str, default: &str| {
            let value = get(name)?.unwrap_or_else(|| default.into());
            if PUBLIC_SECRETS.contains(&value.as_str()) {
                warnings.push(format!("{name} is a public example value, set your own"));
            }
            Ok(Secret(value))
        };

        Ok(Self {
            dns_addr: SocketAddr::new(dns_ip, dns_port),
            http_port: port("HTTP_PORT", get("HTTP_PORT")?, 3000)?,
            data_dir,
            frontend_dir: get("FRONTEND_DIR")?
                .unwrap_or_else(|| "apps/frontend/dist".into())
                .into(),
            admin_username: get("ADMIN_USERNAME")?.unwrap_or_else(|| "admin".into()),
            admin_password: secret("ADMIN_PASSWORD", DEFAULT_ADMIN_PASSWORD)?,
            jwt_secret: secret("JWT_SECRET", DEFAULT_JWT_SECRET)?,
            database,
            warnings,
        })
    }
}

fn port(name: &'static str, value: Option<String>, default: u16) -> Result<u16, ConfigError> {
    let Some(value) = value else {
        return Ok(default);
    };
    value.trim().parse().map_err(|_| ConfigError::Invalid {
        name,
        value,
        expected: "a port between 0 and 65535",
    })
}
