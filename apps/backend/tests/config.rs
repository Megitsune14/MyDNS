use std::path::Path;

use mydns::config::{Config, ConfigError, DatabaseConfig};

fn load(vars: &[(&str, &str)]) -> Result<Config, ConfigError> {
    Config::from_lookup(|name| {
        vars.iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.into())
    })
}

#[test]
fn unset_variables_use_the_documented_defaults() {
    let config = load(&[]).unwrap();

    assert_eq!(config.dns_addr.to_string(), "0.0.0.0:53");
    assert_eq!(config.http_port, 3000);
    assert_eq!(config.data_dir, Path::new("/data"));
    assert_eq!(config.frontend_dir, Path::new("apps/frontend/dist"));
    assert_eq!(config.admin_username, "admin");
    assert_eq!(config.admin_password.expose(), "changeme");
    assert_eq!(config.jwt_secret.expose(), "dev-secret-change-me");
    assert!(matches!(&config.database, DatabaseConfig::Sqlite { path }
        if path == Path::new("/data/mydns.db")));
}

#[test]
fn every_variable_overrides_its_default() {
    let config = load(&[
        ("DNS_PORT", "5353"),
        ("DNS_BIND", "::1"),
        ("HTTP_PORT", "8080"),
        ("DATA_DIR", "/srv/mydns"),
        ("FRONTEND_DIR", "/srv/www"),
        ("ADMIN_USERNAME", "root"),
        ("ADMIN_PASSWORD", " hunter2 "),
        ("JWT_SECRET", "s3cret"),
        ("DB_BACKEND", "sqlite"),
    ])
    .unwrap();

    assert_eq!(config.dns_addr.to_string(), "[::1]:5353");
    assert_eq!(config.http_port, 8080);
    assert_eq!(config.data_dir, Path::new("/srv/mydns"));
    assert_eq!(config.frontend_dir, Path::new("/srv/www"));
    assert_eq!(config.admin_username, "root");
    assert_eq!(config.admin_password.expose(), " hunter2 ");
    assert_eq!(config.jwt_secret.expose(), "s3cret");
    assert!(matches!(&config.database, DatabaseConfig::Sqlite { path }
        if path == Path::new("/srv/mydns/mydns.db")));
    assert_eq!(config.warnings, Vec::<String>::new());
}

#[test]
fn empty_values_count_as_unset() {
    let config = load(&[("HTTP_PORT", ""), ("JWT_SECRET", ""), ("DB_BACKEND", "")]).unwrap();

    assert_eq!(config.http_port, 3000);
    assert_eq!(config.jwt_secret.expose(), "dev-secret-change-me");
    assert!(matches!(config.database, DatabaseConfig::Sqlite { .. }));
}

#[test]
fn postgres_uses_database_url() {
    let url = "postgres://mydns:pw@db/mydns";
    let config = load(&[("DB_BACKEND", "postgres"), ("DATABASE_URL", url)]).unwrap();

    assert!(matches!(&config.database, DatabaseConfig::Postgres { url: u } if u.expose() == url));
}

#[test]
fn postgres_requires_a_postgres_database_url() {
    let missing = load(&[("DB_BACKEND", "postgres")]).unwrap_err();
    assert!(missing.to_string().contains("DATABASE_URL"));

    let wrong = load(&[
        ("DB_BACKEND", "postgres"),
        ("DATABASE_URL", "mysql://mydns:hunter2@db/mydns"),
    ])
    .unwrap_err()
    .to_string();
    assert!(wrong.contains("DATABASE_URL"));
    assert!(!wrong.contains("hunter2"));
}

#[test]
fn mongodb_uses_mongodb_uri_with_the_node_default() {
    let default = load(&[("DB_BACKEND", "mongodb")]).unwrap();
    assert!(matches!(&default.database, DatabaseConfig::Mongodb { uri }
        if uri.expose() == "mongodb://localhost:27017/mydns"));

    let uri = "mongodb://mongo:27017/mydns";
    let config = load(&[("DB_BACKEND", "mongodb"), ("MONGODB_URI", uri)]).unwrap();
    assert!(matches!(&config.database, DatabaseConfig::Mongodb { uri: u } if u.expose() == uri));
}

#[test]
fn invalid_values_name_the_variable() {
    for (name, value) in [
        ("DNS_PORT", "dns"),
        ("HTTP_PORT", "70000"),
        ("DNS_BIND", "not-an-ip"),
        ("DB_BACKEND", "mysql"),
    ] {
        let message = load(&[(name, value)]).unwrap_err().to_string();
        assert!(message.contains(name), "{message}");
        assert!(message.contains(value), "{message}");
    }
}

#[test]
fn warns_about_published_credentials() {
    let warnings = load(&[]).unwrap().warnings.join("\n");

    assert!(warnings.contains("ADMIN_PASSWORD"));
    assert!(warnings.contains("JWT_SECRET"));

    let compose = load(&[("JWT_SECRET", "change-this-secret")]).unwrap();
    assert!(compose.warnings.join("\n").contains("JWT_SECRET"));
}

#[test]
fn warns_when_a_database_url_is_ignored() {
    // An existing MongoDB deployment that does not set DB_BACKEND would
    // otherwise start on an empty SQLite file without any hint.
    let config = load(&[("MONGODB_URI", "mongodb://mongo:27017/mydns")]).unwrap();
    assert!(config.warnings.iter().any(|w| w.contains("MONGODB_URI")));

    let config = load(&[
        ("DB_BACKEND", "mongodb"),
        ("DATABASE_URL", "postgres://db/mydns"),
    ])
    .unwrap();
    assert!(config.warnings.iter().any(|w| w.contains("DATABASE_URL")));
}

#[test]
fn debug_output_hides_secrets() {
    let config = load(&[
        ("ADMIN_PASSWORD", "hunter2"),
        ("JWT_SECRET", "hunter2"),
        ("DB_BACKEND", "postgres"),
        ("DATABASE_URL", "postgres://mydns:hunter2@db/mydns"),
    ])
    .unwrap();

    assert!(!format!("{config:?}").contains("hunter2"));
}
