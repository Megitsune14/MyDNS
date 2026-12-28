use std::{collections::HashMap, net::SocketAddr, path::Path, time::Duration};

use axum::{Router, routing::get};
use mydns::{
    app::App,
    config::{Config, DatabaseConfig},
    db,
    model::{BlocklistFormat, NewBlocklistSource, SyncSchedule},
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::{net::TcpListener, time::Instant};

use super::contract;

pub const PASSWORD: &str = "correct horse";
pub const SECRET: &str = "test-secret";

pub async fn serve_text(pages: HashMap<&'static str, String>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let router = pages
        .into_iter()
        .fold(Router::new(), |router, (path, text)| {
            router.route(path, get(move || async move { text }))
        });
    tokio::spawn(async move { axum::serve(listener, router).await });
    url
}

pub async fn seed_source(data_dir: &Path, url: &str) {
    let path = data_dir.join("mydns.db");
    let storage = db::connect(&DatabaseConfig::Sqlite { path }).await.unwrap();
    let source = NewBlocklistSource {
        name: "Local".into(),
        url: url.into(),
        enabled: true,
        format: BlocklistFormat::Hosts,
        schedule: SyncSchedule::Daily,
    };
    storage.create_blocklist_source(source).await.unwrap();
    storage.close().await;
}

pub struct TestApp {
    pub dns: SocketAddr,
    pub url: String,
    pub token: String,
    pub http: reqwest::Client,
    pub dir: TempDir,
    app: Option<App>,
}

pub struct Reply {
    pub status: u16,
    pub headers: reqwest::header::HeaderMap,
    pub text: String,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or_else(|_| panic!("not JSON: {}", self.text))
    }

    pub fn error(&self) -> (u16, Value) {
        (self.status, self.json()["error"].clone())
    }
}

pub fn config(vars: &[(&str, &str)]) -> Config {
    Config::from_lookup(|name| {
        vars.iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.into())
    })
    .unwrap()
}

impl TestApp {
    pub async fn start() -> Self {
        let hosts = "0.0.0.0 ads.example\n0.0.0.0 tracker.example\n".to_owned();
        let url = serve_text(HashMap::from([("/hosts", hosts)])).await;
        let dir = tempfile::tempdir().unwrap();
        seed_source(dir.path(), &format!("{url}/hosts")).await;
        std::fs::create_dir(dir.path().join("www")).unwrap();
        std::fs::write(dir.path().join("www/index.html"), "<!doctype html>app").unwrap();
        std::fs::create_dir(dir.path().join("www/assets")).unwrap();
        std::fs::write(dir.path().join("www/assets/main.js"), "run()").unwrap();

        let data = dir.path().to_str().unwrap().to_owned();
        let app = App::start(&config(&[
            ("DATA_DIR", &data),
            ("FRONTEND_DIR", &format!("{data}/www")),
            ("DNS_BIND", "127.0.0.1"),
            ("DNS_PORT", "0"),
            ("HTTP_PORT", "0"),
            ("ADMIN_PASSWORD", PASSWORD),
            ("JWT_SECRET", SECRET),
        ]))
        .await
        .unwrap();
        let mut test = Self {
            dns: app.dns_address,
            url: format!("http://127.0.0.1:{}", app.http_address.port()),
            token: String::new(),
            http: reqwest::Client::new(),
            dir,
            app: Some(app),
        };
        let login = test
            .post(
                "/api/v1/auth/login",
                json!({ "username": "admin", "password": PASSWORD }),
            )
            .await;
        assert_eq!(login.status, 200, "{}", login.text);
        test.token = login.json()["token"].as_str().unwrap().into();
        test.wait_for("the first sync", async |test| {
            let status = test.get("/api/v1/blocklists/status").await.json();
            status["entryCount"] == 2 && status["syncing"] == false
        })
        .await;
        test
    }

    pub async fn send(&self, method: &str, path: &str, body: Option<String>) -> Reply {
        let verb = method.parse().unwrap();
        let mut request = self
            .http
            .request(verb, format!("{}{path}", self.url))
            .bearer_auth(&self.token)
            .header("x-forwarded-for", random_address());
        if let Some(body) = body.clone() {
            request = request
                .header("content-type", "application/json")
                .body(body);
        }
        let response = request.send().await.unwrap();
        let reply = Reply {
            status: response.status().as_u16(),
            headers: response.headers().clone(),
            text: response.text().await.unwrap(),
        };
        contract::check(method, path, body.as_deref(), &reply);
        reply
    }

    pub async fn get(&self, path: &str) -> Reply {
        self.send("GET", path, None).await
    }

    pub async fn delete(&self, path: &str) -> Reply {
        self.send("DELETE", path, None).await
    }

    pub async fn post(&self, path: &str, body: Value) -> Reply {
        self.send("POST", path, Some(body.to_string())).await
    }

    pub async fn patch(&self, path: &str, body: Value) -> Reply {
        self.send("PATCH", path, Some(body.to_string())).await
    }

    pub async fn wait_for(&self, what: &str, mut done: impl AsyncFnMut(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !done(self).await {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    pub async fn stop(mut self) -> TempDir {
        self.app.take().unwrap().stop().await;
        self.dir
    }
}

fn random_address() -> String {
    std::net::Ipv4Addr::from_bits(rand::random()).to_string()
}
