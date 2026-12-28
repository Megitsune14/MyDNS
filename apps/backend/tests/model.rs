use mydns::model::{
    BlocklistFormat, BlocklistSource, ClientCount, Device, DomainCount, PatternType, QueryAction,
    QueryLog, Rule, RuleType, Settings, StatsHourly, SyncSchedule, SyncStatus, Timestamp, User,
};
use serde_json::{json, to_value};

fn at() -> Timestamp {
    "2026-12-22T10:00:00Z".parse().unwrap()
}

#[test]
fn timestamps_always_have_three_decimals_like_javascript() {
    assert_eq!(at().to_string(), "2026-12-22T10:00:00.000Z");
    let millis = Timestamp::from_millis(at().as_millis() + 7);
    assert_eq!(millis.to_string(), "2026-12-22T10:00:00.007Z");
    assert_eq!(to_value(millis).unwrap(), "2026-12-22T10:00:00.007Z");
}

#[test]
fn json_matches_the_shared_typescript_types() {
    let time = "2026-12-22T10:00:00.000Z";
    assert_eq!(
        to_value(Settings::defaults(at())).unwrap(),
        json!({
            "_id": "global", "upstreams": ["1.1.1.1", "8.8.8.8"], "blockResponse": "null_ip",
            "cacheMaxEntries": 10000, "cacheMinTtl": 60, "cacheMaxTtl": 86400,
            "logRetentionDays": 7, "logBlockedOnly": false, "rateLimitPerIp": 100,
            "updatedAt": time,
        })
    );
    let user = User {
        id: "u".into(),
        username: "admin".into(),
        password_hash: "secret".into(),
        created_at: at(),
    };
    assert_eq!(
        to_value(user).unwrap(),
        json!({ "_id": "u", "username": "admin", "createdAt": time })
    );
    let source = BlocklistSource {
        id: "s".into(),
        name: "List".into(),
        url: "https://lists.example".into(),
        enabled: true,
        format: BlocklistFormat::Hosts,
        last_sync_at: None,
        last_sync_status: SyncStatus::Pending,
        entry_count: 0,
        schedule: SyncSchedule::Daily,
    };
    assert_eq!(
        to_value(source).unwrap(),
        json!({
            "_id": "s", "name": "List", "url": "https://lists.example", "enabled": true,
            "format": "hosts", "lastSyncAt": null, "lastSyncStatus": "pending",
            "entryCount": 0, "schedule": "daily",
        })
    );
    let rule = Rule {
        id: "r".into(),
        kind: RuleType::Deny,
        pattern: "*.ads.example".into(),
        pattern_type: PatternType::Wildcard,
        comment: None,
        enabled: true,
        priority: 0,
        created_at: at(),
    };
    assert_eq!(
        to_value(rule).unwrap(),
        json!({
            "_id": "r", "type": "deny", "pattern": "*.ads.example", "patternType": "wildcard",
            "comment": null, "enabled": true, "priority": 0, "createdAt": time,
        })
    );
    let log = QueryLog {
        id: "1".into(),
        timestamp: at(),
        client_ip: "10.0.0.1".into(),
        client_mac: None,
        device_id: None,
        domain: "ads.example".into(),
        qtype: 28,
        action: QueryAction::Blocked,
        block_reason: Some("blocklist".into()),
        response_time_ms: 0,
        upstream: None,
    };
    assert_eq!(
        to_value(log).unwrap(),
        json!({
            "_id": "1", "timestamp": time, "clientIp": "10.0.0.1", "clientMac": null,
            "deviceId": null, "domain": "ads.example", "qtype": 28, "action": "blocked",
            "blockReason": "blocklist", "responseTimeMs": 0, "upstream": null,
        })
    );
    let device = Device {
        id: "d".into(),
        ip: "10.0.0.1".into(),
        mac: None,
        hostname: None,
        alias: Some("NAS".into()),
        first_seen: at(),
        last_seen: at(),
        query_count: 2,
        blocked_count: 1,
        tags: vec!["lan".into()],
    };
    assert_eq!(
        to_value(device).unwrap(),
        json!({
            "_id": "d", "ip": "10.0.0.1", "mac": null, "hostname": null, "alias": "NAS",
            "firstSeen": time, "lastSeen": time, "queryCount": 2, "blockedCount": 1,
            "tags": ["lan"],
        })
    );
    let domain = DomainCount {
        domain: "a.example".into(),
        count: 2,
    };
    let stats = StatsHourly {
        id: "h".into(),
        hour: at(),
        total_queries: 2,
        blocked_queries: 0,
        unique_clients: 1,
        top_domains: vec![domain],
        top_blocked: vec![],
        top_clients: vec![ClientCount {
            ip: "10.0.0.1".into(),
            count: 2,
        }],
    };
    assert_eq!(
        to_value(stats).unwrap(),
        json!({
            "_id": "h", "hour": time, "totalQueries": 2, "blockedQueries": 0, "uniqueClients": 1,
            "topDomains": [{ "domain": "a.example", "count": 2 }], "topBlocked": [],
            "topClients": [{ "ip": "10.0.0.1", "count": 2 }],
        })
    );
}
