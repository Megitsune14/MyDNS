use std::{borrow::Cow, fmt, ops::Range, str::FromStr};

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

macro_rules! text_enum {
    ($name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
        pub enum $name {
            $(#[serde(rename = $text)] $variant),+
        }

        impl $name {
            pub const VALUES: &'static [&'static str] = &[$($text),+];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }
        }

        impl FromStr for $name {
            type Err = UnknownValue;

            fn from_str(value: &str) -> Result<Self, UnknownValue> {
                match value {
                    $($text => Ok(Self::$variant),)+
                    _ => Err(UnknownValue {
                        kind: stringify!($name),
                        value: value.into(),
                    }),
                }
            }
        }
    };
}

#[derive(Debug, thiserror::Error)]
#[error("{value:?} is not a {kind}")]
pub struct UnknownValue {
    kind: &'static str,
    value: String,
}

text_enum!(BlockResponse { Nxdomain => "nxdomain", NullIp => "null_ip" });
text_enum!(QueryAction { Allowed => "allowed", Blocked => "blocked", Cached => "cached" });
text_enum!(RuleType { Allow => "allow", Deny => "deny" });
text_enum!(PatternType { Exact => "exact", Wildcard => "wildcard", Regex => "regex" });
text_enum!(BlocklistFormat { Hosts => "hosts", Domains => "domains", Adblock => "adblock" });
text_enum!(SyncSchedule { Daily => "daily", Weekly => "weekly", Manual => "manual" });
text_enum!(StatsPeriod { Day => "24h", Week => "7d", Month => "30d", Quarter => "90d" });
text_enum!(LogSort { Timestamp => "timestamp", Domain => "domain", ResponseTime => "responseTimeMs" });
text_enum!(SortDirection { Asc => "asc", Desc => "desc" });
text_enum!(SyncStatus { Ok => "ok", Error => "error", Pending => "pending" });

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(i64);

impl Timestamp {
    pub const HOUR_MS: i64 = 3_600_000;
    pub const DAY_MS: i64 = 24 * Self::HOUR_MS;

    const MAX_MS: i64 = 8_640_000_000_000_000;

    pub fn now() -> Self {
        Self(jiff::Timestamp::now().as_millisecond())
    }

    pub const fn from_millis(millis: i64) -> Self {
        Self(millis)
    }

    pub const fn as_millis(self) -> i64 {
        self.0
    }

    pub const fn minus_millis(self, millis: i64) -> Self {
        Self(self.0.saturating_sub(millis))
    }

    pub const fn onwards(self) -> Range<Self> {
        self..Self(Self::MAX_MS)
    }

    pub const fn start_of_hour(self) -> Self {
        Self(self.0 - self.0.rem_euclid(Self::HOUR_MS))
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let timestamp = jiff::Timestamp::from_millisecond(self.0).map_err(|_| fmt::Error)?;
        write!(f, "{timestamp:.3}")
    }
}

impl FromStr for Timestamp {
    type Err = jiff::Error;

    fn from_str(value: &str) -> Result<Self, jiff::Error> {
        let timestamp: jiff::Timestamp = value.parse()?;
        Ok(Self(timestamp.as_millisecond()))
    }
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl JsonSchema for Timestamp {
    fn schema_name() -> Cow<'static, str> {
        "Timestamp".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "format": "date-time" })
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(D::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(rename = "_id")]
    pub id: &'static str,
    pub upstreams: Vec<String>,
    pub block_response: BlockResponse,
    pub cache_max_entries: i64,
    pub cache_min_ttl: i64,
    pub cache_max_ttl: i64,
    pub log_retention_days: i64,
    pub log_blocked_only: bool,
    pub rate_limit_per_ip: i64,
    pub updated_at: Timestamp,
}

impl Settings {
    pub const ID: &'static str = "global";

    pub fn defaults(updated_at: Timestamp) -> Self {
        Self {
            id: Self::ID,
            upstreams: vec!["1.1.1.1".into(), "8.8.8.8".into()],
            block_response: BlockResponse::NullIp,
            cache_max_entries: 10_000,
            cache_min_ttl: 60,
            cache_max_ttl: 86_400,
            log_retention_days: 7,
            log_blocked_only: false,
            rate_limit_per_ip: 100,
            updated_at,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SettingsPatch {
    pub upstreams: Option<Vec<String>>,
    pub block_response: Option<BlockResponse>,
    pub cache_max_entries: Option<i64>,
    pub cache_min_ttl: Option<i64>,
    pub cache_max_ttl: Option<i64>,
    pub log_retention_days: Option<i64>,
    pub log_blocked_only: Option<bool>,
    pub rate_limit_per_ip: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct User {
    #[serde(rename = "_id")]
    pub id: String,
    pub username: String,
    #[serde(skip)]
    pub password_hash: String,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BlocklistSource {
    #[serde(rename = "_id")]
    pub id: String,
    pub name: String,
    pub url: String,
    pub enabled: bool,
    pub format: BlocklistFormat,
    pub last_sync_at: Option<Timestamp>,
    pub last_sync_status: SyncStatus,
    pub entry_count: i64,
    pub schedule: SyncSchedule,
}

#[derive(Clone, Debug)]
pub struct NewBlocklistSource {
    pub name: String,
    pub url: String,
    pub enabled: bool,
    pub format: BlocklistFormat,
    pub schedule: SyncSchedule,
}

impl NewBlocklistSource {
    pub fn defaults() -> [Self; 2] {
        [
            Self {
                name: "Steven Black Unified".into(),
                url: "https://raw.githubusercontent.com/StevenBlack/hosts/master/hosts".into(),
                enabled: true,
                format: BlocklistFormat::Hosts,
                schedule: SyncSchedule::Daily,
            },
            Self {
                name: "OISD Big".into(),
                url: "https://big.oisd.nl/domainswild".into(),
                enabled: true,
                format: BlocklistFormat::Domains,
                schedule: SyncSchedule::Daily,
            },
        ]
    }
}

#[derive(Clone, Debug, Default)]
pub struct BlocklistSourcePatch {
    pub name: Option<String>,
    pub url: Option<String>,
    pub enabled: Option<bool>,
    pub format: Option<BlocklistFormat>,
    pub schedule: Option<SyncSchedule>,
    pub last_sync_at: Option<Timestamp>,
    pub last_sync_status: Option<SyncStatus>,
    pub entry_count: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    #[serde(rename = "_id")]
    pub id: String,
    #[serde(rename = "type")]
    pub kind: RuleType,
    pub pattern: String,
    pub pattern_type: PatternType,
    pub comment: Option<String>,
    pub enabled: bool,
    pub priority: i64,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug)]
pub struct NewRule {
    pub kind: RuleType,
    pub pattern: String,
    pub pattern_type: PatternType,
    pub comment: Option<String>,
    pub enabled: bool,
    pub priority: i64,
}

#[derive(Clone, Debug, Default)]
pub struct RulePatch {
    pub kind: Option<RuleType>,
    pub pattern: Option<String>,
    pub pattern_type: Option<PatternType>,
    pub comment: Option<Option<String>>,
    pub enabled: Option<bool>,
    pub priority: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QueryLog {
    #[serde(rename = "_id")]
    pub id: String,
    pub timestamp: Timestamp,
    pub client_ip: String,
    pub client_mac: Option<String>,
    pub device_id: Option<String>,
    pub domain: String,
    pub qtype: i64,
    pub action: QueryAction,
    pub block_reason: Option<String>,
    pub response_time_ms: i64,
    pub upstream: Option<String>,
}

#[derive(Clone, Debug)]
pub struct NewQueryLog {
    pub timestamp: Timestamp,
    pub client_ip: String,
    pub domain: String,
    pub qtype: u16,
    pub action: QueryAction,
    pub block_reason: Option<String>,
    pub response_time_ms: i64,
    pub upstream: Option<String>,
}

/// Consecutive queries of a journal, from position `start` up to `end`.
#[derive(Clone, Debug, Default)]
pub struct LogBatch {
    pub journal: i64,
    pub start: i64,
    pub end: i64,
    pub logs: Vec<NewQueryLog>,
    pub devices: Vec<DeviceActivity>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogFilter {
    pub action: Option<QueryAction>,
    pub domain: Option<String>,
    pub client_ip: Option<String>,
    pub from: Option<Timestamp>,
    pub to: Option<Timestamp>,
}

/// Logs with the same value are ordered from the newest to the oldest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogOrder {
    pub sort: LogSort,
    pub direction: SortDirection,
}

impl LogOrder {
    pub const NEWEST_FIRST: Self = Self {
        sort: LogSort::Timestamp,
        direction: SortDirection::Desc,
    };
}

#[derive(Clone, Debug)]
pub struct LogPage {
    pub items: Vec<QueryLog>,
    pub total: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    #[serde(rename = "_id")]
    pub id: String,
    pub ip: String,
    pub mac: Option<String>,
    pub hostname: Option<String>,
    pub alias: Option<String>,
    pub first_seen: Timestamp,
    pub last_seen: Timestamp,
    pub query_count: i64,
    pub blocked_count: i64,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct DevicePatch {
    pub alias: Option<Option<String>>,
    pub tags: Option<Vec<String>>,
}

#[derive(Clone, Debug)]
pub struct DeviceActivity {
    pub ip: String,
    pub first_seen: Timestamp,
    pub last_seen: Timestamp,
    pub queries: i64,
    pub blocked: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogTotals {
    pub total: i64,
    pub blocked: i64,
    pub clients: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct TimelinePoint {
    pub hour: Timestamp,
    pub total: i64,
    pub blocked: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DomainCount {
    pub domain: String,
    pub count: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClientCount {
    pub ip: String,
    pub count: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HourlyStats {
    pub hour: Timestamp,
    pub totals: LogTotals,
    pub top_domains: Vec<DomainCount>,
    pub top_blocked: Vec<DomainCount>,
    pub top_clients: Vec<ClientCount>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsHourly {
    #[serde(rename = "_id")]
    pub id: String,
    pub hour: Timestamp,
    pub total_queries: i64,
    pub blocked_queries: i64,
    pub unique_clients: i64,
    pub top_domains: Vec<DomainCount>,
    pub top_blocked: Vec<DomainCount>,
    pub top_clients: Vec<ClientCount>,
}
