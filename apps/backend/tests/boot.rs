//! Runs the real binary, as systemd or Docker would.
#![cfg(unix)]

use std::{
    collections::HashMap,
    ffi::OsStr,
    io::{BufRead, BufReader},
    net::SocketAddr,
    os::unix::ffi::OsStrExt,
    process::{Child, ChildStdout, Command, Stdio},
    time::Duration,
};

use hickory_proto::rr::RecordType;
use mydns::{
    config::DatabaseConfig,
    db,
    model::{LogFilter, LogOrder, SettingsPatch},
};
use serde_json::{Value, json};

mod support;
use support::{
    FakeUpstream, addresses,
    app::{seed_source, serve_text},
    ask_tcp, ask_udp, query,
};

struct Server {
    child: Child,
    logs: BufReader<ChildStdout>,
}

impl Server {
    fn start<V: AsRef<OsStr> + Copy>(vars: &[(&str, V)]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_mydns"))
            .env_clear()
            .envs(vars.iter().copied())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let logs = BufReader::new(child.stdout.take().unwrap());
        Self { child, logs }
    }

    fn terminate(&mut self) {
        let pid = self.child.id().to_string();
        assert!(Command::new("kill").arg(pid).status().unwrap().success());
        self.logs_until("stopped");
        assert!(self.child.wait().unwrap().success());
    }

    /// Reads logs until a line contains `needle`, returning everything read.
    fn logs_until(&mut self, needle: &str) -> String {
        let mut seen = String::new();
        loop {
            let start = seen.len();
            let read = self.logs.read_line(&mut seen).unwrap();
            assert_ne!(read, 0, "exited before logging {needle:?}:\n{seen}");
            if seen[start..].contains(needle) {
                return seen;
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn port_after(logs: &str) -> u16 {
    logs.trim_end().rsplit(':').next().unwrap().parse().unwrap()
}

fn login(url: &str, http: &reqwest::Client) -> impl Future<Output = String> {
    let body = json!({ "username": "admin", "password": "hunter2" }).to_string();
    let request = http.post(format!("{url}/api/v1/auth/login")).body(body);
    async move {
        let reply = request.send().await.unwrap().text().await.unwrap();
        let reply: Value = serde_json::from_str(&reply).unwrap();
        reply["token"].as_str().unwrap().into()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn filters_dns_end_to_end_and_keeps_its_state_across_a_restart() {
    let hosts = "0.0.0.0 ads.example\n".to_owned();
    let lists = serve_text(HashMap::from([("/hosts", hosts)])).await;
    let upstream = FakeUpstream::answering(300).await;
    let dir = tempfile::tempdir().unwrap();
    seed_source(dir.path(), &format!("{lists}/hosts")).await;
    let vars = [
        ("HTTP_PORT", "0"),
        ("DNS_PORT", "0"),
        ("DNS_BIND", "127.0.0.1"),
        ("DATA_DIR", dir.path().to_str().unwrap()),
        ("ADMIN_PASSWORD", "hunter2"),
    ];
    let http = reqwest::Client::new();

    let mut server = Server::start(&vars);
    let logs = server.logs_until("dns server listening");
    assert!(logs.contains("backend=sqlite"), "{logs}");
    assert!(
        logs.contains("JWT_SECRET is a public example value"),
        "{logs}"
    );
    assert!(!logs.contains("hunter2"), "{logs}");
    let dns = SocketAddr::from(([127, 0, 0, 1], port_after(&logs)));
    let logs = server.logs_until("http server listening");
    let url = format!("http://127.0.0.1:{}", port_after(&logs));
    server.logs_until("blocklist index ready entries=1");

    let health = http.get(format!("{url}/health")).send().await.unwrap();
    assert_eq!(health.status(), 200);
    let healthcheck = |port: &str| {
        Command::new(env!("CARGO_BIN_EXE_mydns"))
            .arg("healthcheck")
            .env("HTTP_PORT", port)
            .status()
            .unwrap()
            .success()
    };
    assert!(healthcheck(url.rsplit(':').next().unwrap()));
    assert!(!healthcheck("1"));
    let token = login(&url, &http).await;
    let send = async |method: &str, path: &str, body: Value| {
        let request = http
            .request(method.parse().unwrap(), format!("{url}/api/v1{path}"))
            .bearer_auth(&token)
            .body(body.to_string());
        let reply = request.send().await.unwrap();
        assert!(reply.status().is_success(), "{method} {path}");
        serde_json::from_str::<Value>(&reply.text().await.unwrap()).unwrap()
    };
    let upstreams = json!({ "upstreams": [upstream.address.to_string()] });
    send("PATCH", "/settings", upstreams).await;
    let rule = json!({ "type": "deny", "pattern": "*.casino.example", "patternType": "wildcard" });
    send("POST", "/rules", rule).await;

    let resolve = async |dns, domain: &str| {
        let request = query(domain, RecordType::A);
        let udp = ask_udp(dns, &request).await;
        assert_eq!(addresses(&udp), addresses(&ask_tcp(dns, &request).await));
        addresses(&udp).concat()
    };
    assert_eq!(resolve(dns, "ads.example").await, "0.0.0.0");
    assert_eq!(resolve(dns, "www.casino.example").await, "0.0.0.0");
    assert_eq!(resolve(dns, "www.example").await, "192.0.2.1");
    assert_eq!(upstream.queries(), 1);
    server.terminate();

    let mut server = Server::start(&vars);
    let logs = server.logs_until("dns server listening");
    assert!(logs.contains("blocklist index ready entries=1"), "{logs}");
    let dns = SocketAddr::from(([127, 0, 0, 1], port_after(&logs)));
    let logs = server.logs_until("http server listening");
    let url = format!("http://127.0.0.1:{}", port_after(&logs));
    assert_eq!(resolve(dns, "ads.example").await, "0.0.0.0");
    assert_eq!(resolve(dns, "www.casino.example").await, "0.0.0.0");
    assert_eq!(resolve(dns, "www.example").await, "192.0.2.1");

    let token = login(&url, &http).await;
    let overview = http
        .get(format!("{url}/api/v1/queries"))
        .bearer_auth(token)
        .send();
    let logs = overview.await.unwrap().text().await.unwrap();
    let logs: Value = serde_json::from_str(&logs).unwrap();
    assert!(logs["total"].as_i64().unwrap() >= 6, "{logs}");
    server.terminate();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_killed_server_keeps_the_log_of_what_it_answered() {
    let upstream = FakeUpstream::answering(300).await;
    let dir = tempfile::tempdir().unwrap();
    let database = DatabaseConfig::Sqlite {
        path: dir.path().join("mydns.db"),
    };
    let storage = db::connect(&database).await.unwrap();
    let settings = SettingsPatch {
        upstreams: Some(vec![upstream.address.to_string()]),
        rate_limit_per_ip: Some(1_000_000),
        ..SettingsPatch::default()
    };
    storage.update_settings(settings).await.unwrap();
    let vars = [
        ("HTTP_PORT", "0"),
        ("DNS_PORT", "0"),
        ("DNS_BIND", "127.0.0.1"),
        ("DATA_DIR", dir.path().to_str().unwrap()),
    ];
    for _ in 0..3 {
        let mut server = Server::start(&vars);
        let logs = server.logs_until("dns server listening");
        let dns = SocketAddr::from(([127, 0, 0, 1], port_after(&logs)));
        for _ in 0..200 {
            ask_udp(dns, &query("www.example", RecordType::A)).await;
        }
        // Far less than the time between two writes to the database.
        tokio::time::sleep(Duration::from_millis(50)).await;
        server.child.kill().unwrap();
    }
    let mut server = Server::start(&vars);
    server.logs_until("http server listening");
    server.terminate();
    let filter = LogFilter::default();
    let page = storage.query_logs(&filter, LogOrder::NEWEST_FIRST, 1, 1);
    assert_eq!(page.await.unwrap().total, 600);
    storage.close().await;
}

#[test]
fn a_port_already_in_use_is_reported() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    let dir = tempfile::tempdir().unwrap();
    let mut server = Server::start(&[
        ("DATA_DIR", dir.path().to_str().unwrap()),
        ("DNS_BIND", "127.0.0.1"),
        ("DNS_PORT", &port),
        ("HTTP_PORT", "0"),
    ]);
    let logs = server.logs_until("ERROR");
    assert!(logs.contains(&format!("127.0.0.1:{port}")), "{logs}");
    assert_eq!(server.child.wait().unwrap().code(), Some(1));
}

#[test]
fn sigterm_stops_it_while_the_database_does_not_answer() {
    let mut server = Server::start(&[
        ("DB_BACKEND", "mongodb"),
        ("MONGODB_URI", "mongodb://127.0.0.1:1/mydns"),
    ]);

    server.logs_until("starting");
    server.terminate();
}

#[test]
fn a_value_that_is_not_unicode_is_refused() {
    let password = OsStr::from_bytes(b"caf\xe9");
    let mut server = Server::start(&[("ADMIN_PASSWORD", password)]);

    let logs = server.logs_until("ERROR");
    assert!(logs.contains("ADMIN_PASSWORD"), "{logs}");
    assert_eq!(server.child.wait().unwrap().code(), Some(1));
}

#[test]
fn invalid_configuration_exits_with_the_reason() {
    let mut server = Server::start(&[("DB_BACKEND", "mysql")]);

    let logs = server.logs_until("ERROR");
    assert!(logs.contains("DB_BACKEND"), "{logs}");
    assert_eq!(server.child.wait().unwrap().code(), Some(1));
}
