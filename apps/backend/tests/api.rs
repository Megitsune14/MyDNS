use std::{io::Read, time::Duration};

use flate2::read::GzDecoder;
use futures_util::StreamExt;
use hickory_proto::{op::ResponseCode, rr::RecordType};
use mydns::{
    config::DatabaseConfig,
    db,
    model::{LogFilter, LogOrder, NewQueryLog, QueryAction, Timestamp},
};
use serde_json::{Value, json};
use tokio_tungstenite::{connect_async, tungstenite::Message};

mod support;
use support::store;
use support::{
    FakeUpstream, addresses,
    app::{PASSWORD, TestApp},
    ask_udp, contract, query,
};

const UNKNOWN_ID: &str = "0123456789abcdef01234567";

fn log(age_ms: i64, client: &str, domain: &str, action: QueryAction) -> NewQueryLog {
    NewQueryLog {
        timestamp: Timestamp::now().minus_millis(age_ms),
        client_ip: client.into(),
        domain: domain.into(),
        qtype: 1,
        action,
        block_reason: (action == QueryAction::Blocked).then(|| "blocklist".into()),
        response_time_ms: 4,
        upstream: (action == QueryAction::Allowed).then(|| "1.1.1.1".into()),
    }
}

async fn insert(app: &TestApp, logs: &[NewQueryLog]) {
    let path = app.dir.path().join("mydns.db");
    let storage = db::connect(&DatabaseConfig::Sqlite { path }).await.unwrap();
    store(&*storage, logs, &[]).await;
    storage.sync_devices_from_logs().await.unwrap();
    storage.close().await;
}

#[tokio::test]
async fn every_api_route_but_login_needs_a_valid_token() {
    let mut app = TestApp::start().await;
    let valid = std::mem::take(&mut app.token);
    let routes = [
        ("GET", "/auth/me"),
        ("GET", "/stats/overview"),
        ("GET", "/stats/timeline"),
        ("GET", "/stats/top/domains"),
        ("GET", "/stats/top/blocked"),
        ("GET", "/stats/top/clients"),
        ("GET", "/queries"),
        ("DELETE", "/queries"),
        ("GET", "/queries/export"),
        ("GET", "/blocklists/sources"),
        ("POST", "/blocklists/sources"),
        ("PATCH", "/blocklists/sources/x"),
        ("DELETE", "/blocklists/sources/x"),
        ("POST", "/blocklists/sources/x/sync"),
        ("POST", "/blocklists/sync-all"),
        ("GET", "/blocklists/status"),
        ("GET", "/rules"),
        ("POST", "/rules"),
        ("PATCH", "/rules/x"),
        ("DELETE", "/rules/x"),
        ("GET", "/devices"),
        ("GET", "/devices/x"),
        ("PATCH", "/devices/x"),
        ("GET", "/devices/x/queries"),
        ("GET", "/settings"),
        ("PATCH", "/settings"),
        ("POST", "/settings/password"),
        ("GET", "/system/info"),
        ("POST", "/system/cache/flush"),
    ];
    let forged = format!("{}x", &valid[..valid.len() - 1]);
    for (method, path) in routes {
        let path = format!("/api/v1{path}");
        app.token = String::new();
        let missing = app.send(method, &path, None).await.error();
        assert_eq!(missing, (401, "Non autorisé".into()), "{method} {path}");
        app.token = forged.clone();
        let wrong = app.send(method, &path, None).await.error();
        assert_eq!(wrong, (401, "Token invalide".into()), "{method} {path}");
    }
}

#[tokio::test]
async fn the_openapi_document_is_served_committed_and_complete() {
    let mut app = TestApp::start().await;
    app.token = String::new();
    let document = app.get("/api/v1/openapi.json").await.json();
    let committed = include_str!("../../../packages/shared/openapi.json");
    let committed: Value = serde_json::from_str(committed).unwrap();
    assert!(document == committed, "run `pnpm api:generate`");

    for (path, item) in document["paths"].as_object().unwrap() {
        for (method, operation) in item.as_object().unwrap() {
            let session = operation["security"] == json!([{ "session": [] }]);
            assert_eq!(session, path != "/api/v1/auth/login", "{method} {path}");
            let parameters = operation["parameters"].as_array().into_iter().flatten();
            let ids = parameters.filter(|parameter| parameter["in"] == "path");
            assert_eq!(ids.count(), path.matches('{').count(), "{method} {path}");
        }
    }
}

#[tokio::test]
async fn login_and_password_change() {
    let app = TestApp::start().await;
    let login = async |password: &str| {
        let body = json!({ "username": "admin", "password": password });
        app.post("/api/v1/auth/login", body).await
    };
    let session = login(PASSWORD).await.json();
    assert_eq!(session["user"]["username"], "admin");
    assert_eq!(session["user"].as_object().unwrap().len(), 3);
    let me = app.get("/api/v1/auth/me").await.json();
    assert_eq!(me, session["user"]);

    let denied = (401, "Identifiants incorrects".into());
    assert_eq!(login("wrong").await.error(), denied);
    let nobody = json!({ "username": "nobody", "password": "x" });
    let unknown = app.post("/api/v1/auth/login", nobody).await;
    assert_eq!(unknown.error(), denied);
    let empty = app.post("/api/v1/auth/login", json!({})).await;
    assert_eq!(empty.error(), (400, "Données invalides".into()));

    let change = async |current: &str, new: &str| {
        let body = json!({ "currentPassword": current, "newPassword": new });
        app.post("/api/v1/settings/password", body).await
    };
    let short = change(PASSWORD, "short").await.error();
    let message = "String must contain at least 8 character(s)";
    let expected = json!({ "formErrors": [], "fieldErrors": { "newPassword": [message] } });
    assert_eq!(short, (400, expected));
    let wrong = change("wrong", "long enough").await.error();
    assert_eq!(wrong, (400, "Mot de passe actuel incorrect".into()));
    let changed = change(PASSWORD, "long enough").await;
    assert_eq!(changed.json(), json!({ "ok": true }));
    assert_eq!(login(PASSWORD).await.status, 401);
    assert_eq!(login("long enough").await.status, 200);
}

#[tokio::test]
async fn rules_apply_to_dns_as_soon_as_they_change() {
    let app = TestApp::start().await;
    let blocked = async |domain: &str| {
        let response = ask_udp(app.dns, &query(domain, RecordType::A)).await;
        addresses(&response) == ["0.0.0.0"]
    };
    assert!(blocked("ads.example").await);

    let rule = json!({ "type": "allow", "pattern": "ads.example" });
    let created = app.post("/api/v1/rules", rule).await;
    assert_eq!(created.status, 201);
    let created = created.json();
    let id = created["_id"].as_str().unwrap();
    let expected = json!({
        "_id": id, "type": "allow", "pattern": "ads.example", "patternType": "exact",
        "comment": null, "enabled": true, "priority": 0, "createdAt": created["createdAt"],
    });
    assert_eq!(created, expected);
    app.patch(
        "/api/v1/settings",
        json!({ "upstreams": ["127.0.0.1:1"], "rateLimitPerIp": 1000 }),
    )
    .await;
    assert!(!blocked("ads.example").await);

    let path = format!("/api/v1/rules/{id}");
    let updated = app
        .patch(&path, json!({ "type": "deny", "comment": "x" }))
        .await;
    assert_eq!(updated.json()["type"], "deny");
    assert_eq!(updated.json()["comment"], "x");
    assert!(blocked("ads.example").await);
    assert_eq!(
        app.get("/api/v1/rules?type=deny").await.json()[0]["_id"],
        id
    );
    assert_eq!(app.get("/api/v1/rules?type=allow").await.json(), json!([]));
    assert_eq!(app.delete(&path).await.json(), json!({ "ok": true }));
    let gone = (404, "Règle introuvable".into());
    assert_eq!(app.delete(&path).await.error(), gone);
    assert_eq!(app.patch(&path, json!({})).await.error(), gone);
}

#[tokio::test]
async fn invalid_regex_rules_are_refused() {
    let app = TestApp::start().await;
    let rules = "/api/v1/rules";
    let rule = |pattern: &str, pattern_type: &str| json!({ "type": "deny", "pattern": pattern, "patternType": pattern_type });
    let refused = |reply: support::app::Reply| {
        assert_eq!(reply.status, 400, "{}", reply.text);
        assert_eq!(
            reply.json()["error"]["fieldErrors"],
            json!({ "pattern": ["Invalid regex"] })
        );
    };
    refused(app.post(rules, rule("(unclosed", "regex")).await);
    refused(app.post(rules, rule("/(unclosed/", "regex")).await);
    assert_eq!(app.get(rules).await.json(), json!([]));

    let exact = app.post(rules, rule("(unclosed", "exact")).await.json();
    let exact = format!("{rules}/{}", exact["_id"].as_str().unwrap());
    refused(app.patch(&exact, json!({ "patternType": "regex" })).await);
    let regex = app.post(rules, rule(r"/^ads\./", "regex")).await.json();
    let regex = format!("{rules}/{}", regex["_id"].as_str().unwrap());
    refused(app.patch(&regex, json!({ "pattern": "(unclosed" })).await);

    let fixed = json!({ "pattern": "closed", "patternType": "regex" });
    assert_eq!(app.patch(&exact, fixed).await.status, 200);
    assert_eq!(
        app.patch(&regex, json!({ "enabled": false })).await.status,
        200
    );
}

#[tokio::test]
async fn invalid_bodies_report_errors_like_zod() {
    let app = TestApp::start().await;
    let fields = async |method: &str, path: &str, body: Value| {
        let reply = app.send(method, path, Some(body.to_string())).await;
        assert_eq!(reply.status, 400, "{}", reply.text);
        assert_eq!(reply.json()["error"]["formErrors"], json!([]));
        reply.json()["error"]["fieldErrors"].clone()
    };
    let rule = json!({ "type": "block", "pattern": "", "priority": 1.5, "enabled": "yes" });
    assert_eq!(
        fields("POST", "/api/v1/rules", rule).await,
        json!({
            "type": ["Invalid enum value. Expected 'allow' | 'deny', received 'block'"],
            "pattern": ["String must contain at least 1 character(s)"],
            "priority": ["Expected integer, received float"],
            "enabled": ["Expected boolean, received string"],
        })
    );
    assert_eq!(
        fields(
            "POST",
            "/api/v1/blocklists/sources",
            json!({ "url": "nope" })
        )
        .await,
        json!({ "name": ["Required"], "url": ["Invalid url"] })
    );
    let too_long = format!("{:a<2049}", "https://lists.example/");
    let source = json!({ "name": "Longue", "url": too_long });
    assert_eq!(
        fields("POST", "/api/v1/blocklists/sources", source).await,
        json!({ "url": ["String must contain at most 2048 character(s)"] })
    );
    let settings = json!({ "upstreams": [], "cacheMaxEntries": 5, "rateLimitPerIp": 5000 });
    assert_eq!(
        fields("PATCH", "/api/v1/settings", settings).await,
        json!({
            "upstreams": ["Array must contain at least 1 element(s)"],
            "cacheMaxEntries": ["Number must be greater than or equal to 100"],
            "rateLimitPerIp": ["Number must be less than or equal to 1000"],
        })
    );

    let list = app.post("/api/v1/rules", json!([])).await;
    assert_eq!(
        list.json()["error"]["formErrors"],
        json!(["Expected object, received array"])
    );
    let broken = app.send("POST", "/api/v1/rules", Some("{".into())).await;
    assert_eq!(broken.error(), (400, "JSON invalide".into()));
}

#[tokio::test]
async fn blocklist_sources_can_be_added_synced_disabled_and_removed() {
    let app = TestApp::start().await;
    let page = std::collections::HashMap::from([("/list", "*.casino.example\n".to_owned())]);
    let url = format!("{}/list", support::app::serve_text(page).await);
    let sources = "/api/v1/blocklists/sources";

    let created = app
        .post(sources, json!({ "name": "Casinos", "url": url }))
        .await;
    assert_eq!(created.status, 201);
    let source = created.json();
    assert_eq!(source["format"], "domains");
    assert_eq!(source["lastSyncStatus"], "pending");
    assert_eq!(source["lastSyncAt"], Value::Null);
    let path = format!("{sources}/{}", source["_id"].as_str().unwrap());

    let status = app.send("POST", &format!("{path}/sync"), None).await.json();
    assert_eq!(status["entryCount"], 3);
    assert_eq!(status["syncing"], false);
    assert!(status["lastSyncAt"].is_string());
    assert_eq!(app.get("/api/v1/blocklists/status").await.json(), status);
    let listed = app.get(sources).await.json();
    assert_eq!(listed[0]["name"], "Casinos");
    assert_eq!(listed[0]["lastSyncStatus"], "ok");
    assert_eq!(listed[0]["entryCount"], 1);

    let blocked = async || {
        let request = query("www.casino.example", RecordType::A);
        ask_udp(app.dns, &request).await.answers.len() == 1
    };
    app.patch("/api/v1/settings", json!({ "upstreams": ["127.0.0.1:1"] }))
        .await;
    assert!(blocked().await);
    let disabled = app.patch(&path, json!({ "enabled": false })).await;
    assert_eq!(disabled.json()["enabled"], false);
    assert!(!blocked().await);

    assert_eq!(app.delete(&path).await.json(), json!({ "ok": true }));
    let gone = (404, "Source introuvable".into());
    assert_eq!(app.delete(&path).await.error(), gone);
    let sync = app.send("POST", &format!("{path}/sync"), None).await;
    assert_eq!(sync.error(), gone);
    let all = app.send("POST", "/api/v1/blocklists/sync-all", None).await;
    assert_eq!(all.json()["entryCount"], 2);
}

#[tokio::test]
async fn queries_are_paginated_filtered_exported_and_deleted() {
    let app = TestApp::start().await;
    insert(
        &app,
        &[
            log(3000, "10.0.0.1", "ads.example", QueryAction::Blocked),
            log(2000, "10.0.0.1", "www.example", QueryAction::Allowed),
            log(1000, "10.0.0.2", "we,ird.example", QueryAction::Cached),
        ],
    )
    .await;

    let page = app.get("/api/v1/queries?page=2&limit=2").await.json();
    assert_eq!(page["total"], 3);
    assert_eq!(page["page"], 2);
    assert_eq!(page["limit"], 2);
    assert_eq!(page["totalPages"], 2);
    assert_eq!(page["items"][0]["domain"], "ads.example");
    let total = async |filter: &str| {
        let reply = app.get(&format!("/api/v1/queries?{filter}")).await;
        assert_eq!(reply.status, 200, "{filter}");
        reply.json()["total"].as_i64().unwrap()
    };
    assert_eq!(total("action=blocked").await, 1);
    assert_eq!(total("domain=WWW").await, 1);
    assert_eq!(total("clientIp=10.0.0.1&domain=").await, 2);
    assert_eq!(total("from=2099-01-01T00:00:00.000Z").await, 0);
    let first = async |order: &str| {
        let page = app.get(&format!("/api/v1/queries?{order}")).await.json();
        page["items"][0]["domain"].as_str().unwrap().to_owned()
    };
    assert_eq!(first("sort=domain&direction=asc").await, "ads.example");
    assert_eq!(first("sort=domain").await, "www.example");
    for invalid in [
        "sort=nope",
        "direction=up",
        "action=nope",
        "limit=501",
        "page=0",
        "page=x",
        "from=yesterday",
        "domain=(",
    ] {
        let reply = app.get(&format!("/api/v1/queries?{invalid}")).await;
        assert_eq!(
            reply.error(),
            (400, "Filtres invalides".into()),
            "{invalid}"
        );
    }

    let export = app.get("/api/v1/queries/export?clientIp=10.0.0.2").await;
    assert_eq!(export.headers["content-type"], "text/csv; charset=utf-8");
    assert_eq!(
        export.headers["content-disposition"],
        "attachment; filename=\"mydns-queries.csv\""
    );
    let (header, row) = export.text.split_once('\n').unwrap();
    assert_eq!(
        header,
        "timestamp,clientIp,domain,action,blockReason,responseTimeMs,upstream"
    );
    assert!(
        row.ends_with(",10.0.0.2,\"we,ird.example\",cached,,4,"),
        "{row}"
    );

    let deleted = app.delete("/api/v1/queries").await;
    assert_eq!(deleted.json(), json!({ "deleted": 3 }));
    assert_eq!(total("").await, 0);
}

#[tokio::test]
async fn statistics_and_devices_come_from_the_logs() {
    let app = TestApp::start().await;
    let day = Timestamp::DAY_MS;
    insert(
        &app,
        &[
            log(1000, "10.0.0.1", "ads.example", QueryAction::Blocked),
            log(1000, "10.0.0.1", "www.example", QueryAction::Allowed),
            log(1000, "10.0.0.2", "www.example", QueryAction::Cached),
            log(2 * day, "10.0.0.3", "old.example", QueryAction::Allowed),
        ],
    )
    .await;

    let overview = app.get("/api/v1/stats/overview").await.json();
    assert_eq!(overview["totalQueries24h"], 3);
    assert_eq!(overview["blockedQueries24h"], 1);
    assert_eq!(overview["blockedPercent"], 33);
    assert_eq!(overview["activeClients24h"], 2);
    assert_eq!(overview["blocklistEntries"], 2);
    assert_eq!(overview["cacheHitRate"], 0);
    let total = async |period: &str| -> i64 {
        let path = format!("/api/v1/stats/timeline?period={period}");
        let points = app.get(&path).await.json();
        let points = points.as_array().unwrap().iter();
        points.map(|point| point["total"].as_i64().unwrap()).sum()
    };
    assert_eq!(total("24h").await, 3);
    assert_eq!(total("7d").await, 4);
    assert_eq!(total("90d").await, 4);
    let old = format!(
        "from={}&to={}",
        Timestamp::now().minus_millis(3 * day),
        Timestamp::now().minus_millis(day)
    );
    assert_eq!(total(&format!("24h&{old}")).await, 1);
    let top = app.get(&format!("/api/v1/stats/top/domains?{old}")).await;
    assert_eq!(top.json(), json!([{ "domain": "old.example", "count": 1 }]));
    let clients = app.get("/api/v1/stats/top/clients?period=7d").await.json();
    assert_eq!(clients.as_array().unwrap().len(), 3);
    let top = app.get("/api/v1/stats/top/domains?limit=1").await.json();
    assert_eq!(top, json!([{ "domain": "www.example", "count": 2 }]));
    let blocked = app.get("/api/v1/stats/top/blocked").await.json();
    assert_eq!(blocked, json!([{ "domain": "ads.example", "count": 1 }]));

    let devices = app.get("/api/v1/devices").await.json();
    let device = devices
        .as_array()
        .unwrap()
        .iter()
        .find(|device| device["ip"] == "10.0.0.1")
        .unwrap();
    let path = format!("/api/v1/devices/{}", device["_id"].as_str().unwrap());
    let patch = json!({ "alias": "NAS", "tags": ["lan"] });
    let renamed = app.patch(&path, patch).await.json();
    assert_eq!(renamed["alias"], "NAS");
    assert_eq!(app.get(&path).await.json(), renamed);
    let clients = app.get("/api/v1/stats/top/clients").await.json();
    assert_eq!(
        clients,
        json!([
            { "ip": "10.0.0.1", "count": 2, "alias": "NAS" },
            { "ip": "10.0.0.2", "count": 1, "alias": null },
        ])
    );
    let queries = app.get(&format!("{path}/queries?limit=1")).await.json();
    assert_eq!(queries["total"], 2);
    assert_eq!(queries["totalPages"], 2);

    let unknown = format!("/api/v1/devices/{UNKNOWN_ID}");
    let gone = (404, "Appareil introuvable".into());
    assert_eq!(app.get(&unknown).await.error(), gone);
    assert_eq!(app.patch(&unknown, json!({})).await.error(), gone);
    assert_eq!(app.get(&format!("{unknown}/queries")).await.error(), gone);
}

#[tokio::test]
async fn settings_and_cache_flush_apply_to_the_running_server() {
    let app = TestApp::start().await;
    let upstream = FakeUpstream::answering(300).await;
    let settings = app
        .patch(
            "/api/v1/settings",
            json!({ "upstreams": [upstream.address.to_string()], "blockResponse": "nxdomain" }),
        )
        .await
        .json();
    assert_eq!(settings["blockResponse"], "nxdomain");
    assert_eq!(settings["cacheMaxEntries"], 10_000);
    assert_eq!(app.get("/api/v1/settings").await.json(), settings);

    let ads = ask_udp(app.dns, &query("ads.example", RecordType::A)).await;
    assert_eq!(ads.metadata.response_code, ResponseCode::NXDomain);
    for _ in 0..2 {
        ask_udp(app.dns, &query("www.example", RecordType::A)).await;
    }
    assert_eq!(upstream.queries(), 1);
    let info = app.get("/api/v1/system/info").await.json();
    assert_eq!(
        info["cache"],
        json!({ "size": 1, "maxEntries": 10_000, "hits": 1, "misses": 1 })
    );
    assert_eq!(info["dns"]["port"], app.dns.port());
    assert_eq!(info["dns"]["queriesTotal"], 3);
    assert_eq!(info["dns"]["queriesBlocked"], 1);
    assert_eq!(info["blocklist"]["entries"], 2);
    assert!(info["memoryUsage"]["rss"].as_u64().unwrap() > 1_000_000);

    let flushed = app.send("POST", "/api/v1/system/cache/flush", None).await;
    assert_eq!(flushed.json(), json!({ "ok": true }));
    ask_udp(app.dns, &query("www.example", RecordType::A)).await;
    assert_eq!(upstream.queries(), 2);
}

#[tokio::test]
async fn the_live_stream_sends_queries_to_authenticated_clients() {
    let app = TestApp::start().await;
    let ws = app.url.replace("http", "ws");
    let (mut stream, _) = connect_async(format!("{ws}/ws/live?token={}", app.token))
        .await
        .unwrap();
    ask_udp(app.dns, &query("ads.example", RecordType::A)).await;
    let message = tokio::time::timeout(Duration::from_secs(5), stream.next()).await;
    let event: Value =
        serde_json::from_str(message.unwrap().unwrap().unwrap().to_text().unwrap()).unwrap();
    contract::check_live_event(&event);
    assert_eq!(event["type"], "query");
    assert_eq!(event["data"]["domain"], "ads.example");
    assert_eq!(event["data"]["action"], "blocked");
    assert_eq!(event["data"]["blockReason"], "blocklist");
    assert_eq!(event["data"]["clientIp"], "127.0.0.1");

    for url in [format!("{ws}/ws/live"), format!("{ws}/ws/live?token=bad")] {
        let (mut stream, _) = connect_async(url).await.unwrap();
        let Some(Ok(Message::Close(Some(frame)))) = stream.next().await else {
            panic!("expected a close frame");
        };
        assert_eq!(u16::from(frame.code), 4401);
        assert_eq!(frame.reason.as_str(), "Non autorisé");
    }
}

#[tokio::test]
async fn serves_the_frontend_with_security_headers() {
    let app = TestApp::start().await;
    let script = app.get("/assets/main.js").await;
    assert_eq!((script.status, script.text.as_str()), (200, "run()"));
    for path in ["/", "/requetes", "/appareils/123"] {
        let page = app.get(path).await;
        assert_eq!(
            (page.status, page.text.as_str()),
            (200, "<!doctype html>app")
        );
        assert_eq!(page.headers["content-type"], "text/html");
        assert_eq!(page.headers["x-frame-options"], "DENY");
        assert_eq!(page.headers["x-content-type-options"], "nosniff");
        let policy = page.headers["content-security-policy"].to_str().unwrap();
        assert!(policy.contains("connect-src 'self' ws: wss:"));
    }
    assert_eq!(app.get("/api/v1/nothing").await.status, 404);
    let traversal = app.get("/..%2fmydns.db").await;
    assert_eq!(traversal.text, "<!doctype html>app");
}

#[tokio::test]
async fn text_is_gzipped_for_clients_that_accept_it() {
    let app = TestApp::start().await;
    let script = "console.log('mydns');".repeat(500);
    let assets = app.dir.path().join("www/assets");
    std::fs::write(assets.join("big.js"), &script).unwrap();
    std::fs::write(assets.join("font.woff2"), &script).unwrap();
    let get = async |path: &str, encoding: &str| {
        let request = app.http.get(format!("{}{path}", app.url));
        let request = request
            .bearer_auth(&app.token)
            .header("accept-encoding", encoding);
        request.send().await.unwrap()
    };

    let settings = app.get("/api/v1/settings").await.text;
    for (path, expected) in [("/assets/big.js", &script), ("/api/v1/settings", &settings)] {
        let zipped = get(path, "gzip, deflate").await;
        assert_eq!(zipped.headers()["content-encoding"], "gzip", "{path}");
        assert_eq!(zipped.headers()["vary"], "accept-encoding", "{path}");
        assert_eq!(zipped.headers()["x-content-type-options"], "nosniff");
        let body = zipped.bytes().await.unwrap();
        assert!(body.len() < expected.len(), "{path}");
        let mut text = String::new();
        GzDecoder::new(&body[..]).read_to_string(&mut text).unwrap();
        assert_eq!(&text, expected);

        let plain = get(path, "identity").await;
        assert!(!plain.headers().contains_key("content-encoding"), "{path}");
        assert_eq!(&plain.text().await.unwrap(), expected);
    }

    let mut compressed =
        flate2::read::GzEncoder::new(script.as_bytes(), flate2::Compression::best());
    let mut bytes = Vec::new();
    compressed.read_to_end(&mut bytes).unwrap();
    std::fs::write(assets.join("big.js.gz"), &bytes).unwrap();
    let asset = get("/assets/big.js", "gzip").await;
    assert_eq!(asset.headers()["content-encoding"], "gzip");
    assert_eq!(asset.headers()["vary"], "accept-encoding");
    assert_eq!(asset.content_length(), Some(bytes.len() as u64));
    assert_eq!(asset.bytes().await.unwrap().as_ref(), bytes);
    let plain = get("/assets/big.js", "identity").await;
    assert_eq!(plain.text().await.unwrap(), script);

    let font = get("/assets/font.woff2", "gzip").await;
    assert_eq!(font.headers()["content-type"], "font/woff2");
    assert!(!font.headers().contains_key("content-encoding"));
}

#[tokio::test]
async fn the_api_is_rate_limited_per_client() {
    let app = TestApp::start().await;
    let url = format!("{}/api/v1/auth/me", app.url);
    let request = async |client: &str| {
        let request = app.http.get(&url).header("x-forwarded-for", client);
        request.send().await.unwrap().status().as_u16()
    };
    for _ in 0..120 {
        assert_eq!(request("203.0.113.1, 10.0.0.1").await, 401);
    }
    assert_eq!(request("203.0.113.1").await, 429);
    assert_eq!(request("203.0.113.2").await, 401);
}

#[tokio::test]
async fn health_answers_and_stopping_keeps_the_last_queries() {
    let app = TestApp::start().await;
    let health = app.get("/health").await;
    assert_eq!(health.status, 200);
    let expected = json!({ "status": "ok", "dns": true, "mongo": true });
    assert_eq!(health.json(), expected);

    for _ in 0..5 {
        ask_udp(app.dns, &query("ads.example", RecordType::A)).await;
    }
    let dir = app.stop().await;
    let path = dir.path().join("mydns.db");
    let storage = db::connect(&DatabaseConfig::Sqlite { path }).await.unwrap();
    let page = storage
        .query_logs(&LogFilter::default(), LogOrder::NEWEST_FIRST, 1, 10)
        .await;
    assert_eq!(page.unwrap().total, 5);
}
