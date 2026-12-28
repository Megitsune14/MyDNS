//! What the API answers, apart from the records of `model`.

use aide::{
    OperationOutput,
    generate::GenContext,
    openapi::{MediaType, Operation, Response as Documented, SchemaObject},
};
use axum::{
    Json,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use schemars::JsonSchema;
use serde::Serialize;

use super::{ApiError, validate::FieldErrors};
use crate::model::{QueryLog, Timestamp, User};

pub type ApiResult<T> = Result<Json<T>, ApiError>;

/// JSON with the status 201.
pub struct Created<T>(pub T);

impl<T: Serialize> IntoResponse for Created<T> {
    fn into_response(self) -> Response {
        (StatusCode::CREATED, Json(self.0)).into_response()
    }
}

impl<T: JsonSchema> OperationOutput for Created<T> {
    type Inner = T;

    fn inferred_responses(
        ctx: &mut GenContext,
        operation: &mut Operation,
    ) -> Vec<(Option<u16>, Documented)> {
        let response = Json::<T>::operation_response(ctx, operation);
        response
            .map(|response| (Some(201), response))
            .into_iter()
            .collect()
    }
}

pub struct Csv(pub String);

impl IntoResponse for Csv {
    fn into_response(self) -> Response {
        let headers = [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"mydns-queries.csv\"",
            ),
        ];
        (headers, self.0).into_response()
    }
}

impl OperationOutput for Csv {
    type Inner = String;

    fn inferred_responses(
        ctx: &mut GenContext,
        _: &mut Operation,
    ) -> Vec<(Option<u16>, Documented)> {
        let schema = SchemaObject {
            json_schema: ctx.schema.subschema_for::<String>(),
            external_docs: None,
            example: None,
        };
        let media = MediaType {
            schema: Some(schema),
            ..MediaType::default()
        };
        let response = Documented {
            content: [("text/csv".into(), media)].into_iter().collect(),
            ..Documented::default()
        };
        vec![(Some(200), response)]
    }
}

#[derive(Serialize, JsonSchema)]
pub struct ErrorBody {
    pub error: ErrorDetail,
}

#[derive(Serialize, JsonSchema)]
#[serde(untagged)]
pub enum ErrorDetail {
    Message(&'static str),
    Fields(FieldErrors),
}

impl OperationOutput for ApiError {
    type Inner = ErrorBody;

    fn inferred_responses(
        ctx: &mut GenContext,
        operation: &mut Operation,
    ) -> Vec<(Option<u16>, Documented)> {
        let response = Json::<ErrorBody>::operation_response(ctx, operation);
        response
            .map(|response| (None, response))
            .into_iter()
            .collect()
    }
}

#[derive(Serialize, JsonSchema)]
pub struct Done {
    ok: bool,
}

pub const DONE: Done = Done { ok: true };

#[derive(Serialize, JsonSchema)]
pub struct Session {
    pub token: String,
    pub user: User,
}

#[derive(Serialize, JsonSchema)]
pub struct StatsOverview {
    #[serde(rename = "totalQueries24h")]
    pub total_queries: i64,
    #[serde(rename = "blockedQueries24h")]
    pub blocked_queries: i64,
    #[serde(rename = "blockedPercent")]
    pub blocked_percent: i64,
    #[serde(rename = "activeClients24h")]
    pub active_clients: i64,
    #[serde(rename = "cacheHitRate")]
    pub cache_hit_rate: i64,
    #[serde(rename = "blocklistEntries")]
    pub blocklist_entries: usize,
    pub uptime: u64,
}

#[derive(Serialize, JsonSchema)]
pub struct TopClient {
    pub ip: String,
    pub count: i64,
    pub alias: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QueryLogPage {
    pub items: Vec<QueryLog>,
    pub total: i64,
    pub page: i64,
    pub limit: i64,
    pub total_pages: u64,
}

#[derive(Serialize, JsonSchema)]
pub struct Deleted {
    pub deleted: u64,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub version: &'static str,
    pub uptime: u64,
    pub memory_usage: MemoryUsage,
    pub cache: CacheInfo,
    pub blocklist: BlocklistInfo,
    pub dns: DnsInfo,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MemoryUsage {
    pub rss: usize,
    pub heap_used: usize,
    pub heap_total: usize,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CacheInfo {
    pub size: usize,
    pub max_entries: i64,
    pub hits: u64,
    pub misses: u64,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BlocklistInfo {
    pub entries: usize,
    pub last_sync: Option<Timestamp>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DnsInfo {
    pub port: u16,
    pub queries_total: u64,
    pub queries_blocked: u64,
}
