//! What requests carry: JSON bodies, query parameters and path parameters.
//!
//! Each type is read and documented from the same definition.

use std::borrow::Cow;

use aide::{
    OperationInput,
    generate::GenContext,
    openapi::{MediaType, Operation, RequestBody, SchemaObject},
    operation::{ParamLocation, add_parameters, parameters_from_schema, set_body},
};
use axum::{
    body::Bytes,
    extract::{FromRequest, FromRequestParts, Query, Request},
    http::request::Parts,
    response::{IntoResponse, Response},
};
use schemars::{JsonSchema, Schema, SchemaGenerator, generate::SchemaSettings};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

use super::{
    ApiError, ApiState,
    validate::{FieldErrors, Fields, boolean, integer, one_of, text, texts, url},
};
use crate::model::{
    BlockResponse, BlocklistFormat, BlocklistSourcePatch, DevicePatch, LogSort, NewBlocklistSource,
    NewRule, PatternType, QueryAction, RulePatch, RuleType, SettingsPatch, SortDirection,
    StatsPeriod, SyncSchedule, Timestamp,
};

const ANY: i64 = i64::MAX;
const MAX_URL: usize = 2048;

pub trait Input: Sized {
    const NAME: &'static str;

    /// Asks for every field before it returns: the schema lists the fields
    /// asked for.
    fn read(fields: &mut Fields) -> Option<Self>;

    fn refused(errors: FieldErrors) -> ApiError {
        ApiError::Invalid(errors)
    }
}

pub struct Body<T>(pub T);

impl<T: Input> Body<T> {
    fn parse(bytes: &[u8]) -> Result<T, ApiError> {
        let body: Value =
            serde_json::from_slice(bytes).map_err(|_| ApiError::BadRequest("JSON invalide"))?;
        let mut fields = Fields::new(&body).map_err(T::refused)?;
        let value = T::read(&mut fields);
        fields.finish(value).map_err(T::refused)
    }
}

impl<T: Input, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = Response;

    async fn from_request(request: Request, state: &S) -> Result<Self, Response> {
        let bytes = Bytes::from_request(request, state)
            .await
            .map_err(IntoResponse::into_response)?;
        Self::parse(&bytes)
            .map(Self)
            .map_err(IntoResponse::into_response)
    }
}

impl<T: Input> JsonSchema for Body<T> {
    fn schema_name() -> Cow<'static, str> {
        T::NAME.into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        Fields::schema(T::read)
            .try_into()
            .expect("the schema of a body is an object")
    }
}

impl<T: Input> OperationInput for Body<T> {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        let schema = SchemaObject {
            json_schema: ctx.schema.subschema_for::<Self>(),
            external_docs: None,
            example: None,
        };
        let media = MediaType {
            schema: Some(schema),
            ..MediaType::default()
        };
        let body = RequestBody {
            content: [("application/json".into(), media)].into_iter().collect(),
            required: true,
            ..RequestBody::default()
        };
        set_body(ctx, operation, body);
    }
}

pub struct Credentials {
    pub username: String,
    pub password: String,
}

impl Input for Credentials {
    const NAME: &'static str = "Credentials";

    fn read(fields: &mut Fields) -> Option<Self> {
        let username = fields.required("username", text(1, usize::MAX));
        let password = fields.required("password", text(1, usize::MAX));
        Some(Self {
            username: username?,
            password: password?,
        })
    }

    fn refused(_: FieldErrors) -> ApiError {
        ApiError::BadRequest("Données invalides")
    }
}

pub struct PasswordChange {
    pub current: String,
    pub new: String,
}

impl Input for PasswordChange {
    const NAME: &'static str = "PasswordChange";

    fn read(fields: &mut Fields) -> Option<Self> {
        let current = fields.required("currentPassword", text(1, usize::MAX));
        let new = fields.required("newPassword", text(8, usize::MAX));
        Some(Self {
            current: current?,
            new: new?,
        })
    }
}

impl Input for NewBlocklistSource {
    const NAME: &'static str = "NewBlocklistSource";

    fn read(fields: &mut Fields) -> Option<Self> {
        let name = fields.required("name", text(1, 100));
        let url = fields.required("url", url(MAX_URL));
        let enabled = fields.optional("enabled", boolean());
        let format = fields.optional("format", one_of(BlocklistFormat::VALUES));
        let schedule = fields.optional("schedule", one_of(SyncSchedule::VALUES));
        Some(Self {
            name: name?,
            url: url?,
            enabled: enabled.unwrap_or(true),
            format: format.unwrap_or(BlocklistFormat::Domains),
            schedule: schedule.unwrap_or(SyncSchedule::Daily),
        })
    }
}

impl Input for BlocklistSourcePatch {
    const NAME: &'static str = "BlocklistSourcePatch";

    fn read(fields: &mut Fields) -> Option<Self> {
        Some(Self {
            name: fields.optional("name", text(1, 100)),
            url: fields.optional("url", url(MAX_URL)),
            enabled: fields.optional("enabled", boolean()),
            format: fields.optional("format", one_of(BlocklistFormat::VALUES)),
            schedule: fields.optional("schedule", one_of(SyncSchedule::VALUES)),
            ..Self::default()
        })
    }
}

impl Input for NewRule {
    const NAME: &'static str = "NewRule";

    fn read(fields: &mut Fields) -> Option<Self> {
        let kind = fields.required("type", one_of(RuleType::VALUES));
        let pattern = fields.required("pattern", text(1, 253));
        let pattern_type = fields.optional("patternType", one_of(PatternType::VALUES));
        let comment = fields.nullable("comment", text(0, 500));
        let enabled = fields.optional("enabled", boolean());
        let priority = fields.optional("priority", integer(-ANY, ANY));
        Some(Self {
            kind: kind?,
            pattern: pattern?,
            pattern_type: pattern_type.unwrap_or(PatternType::Exact),
            comment: comment.flatten(),
            enabled: enabled.unwrap_or(true),
            priority: priority.unwrap_or(0),
        })
    }
}

impl Input for RulePatch {
    const NAME: &'static str = "RulePatch";

    fn read(fields: &mut Fields) -> Option<Self> {
        Some(Self {
            kind: fields.optional("type", one_of(RuleType::VALUES)),
            pattern: fields.optional("pattern", text(1, 253)),
            pattern_type: fields.optional("patternType", one_of(PatternType::VALUES)),
            comment: fields.nullable("comment", text(0, 500)),
            enabled: fields.optional("enabled", boolean()),
            priority: fields.optional("priority", integer(-ANY, ANY)),
        })
    }
}

impl Input for DevicePatch {
    const NAME: &'static str = "DevicePatch";

    fn read(fields: &mut Fields) -> Option<Self> {
        Some(Self {
            alias: fields.nullable("alias", text(0, 100)),
            tags: fields.optional("tags", texts(0, 50)),
        })
    }
}

impl Input for SettingsPatch {
    const NAME: &'static str = "SettingsPatch";

    fn read(fields: &mut Fields) -> Option<Self> {
        Some(Self {
            upstreams: fields.optional("upstreams", texts(1, usize::MAX)),
            block_response: fields.optional("blockResponse", one_of(BlockResponse::VALUES)),
            cache_max_entries: fields.optional("cacheMaxEntries", integer(100, 100_000)),
            cache_min_ttl: fields.optional("cacheMinTtl", integer(0, ANY)),
            cache_max_ttl: fields.optional("cacheMaxTtl", integer(60, ANY)),
            log_retention_days: fields.optional("logRetentionDays", integer(1, 365)),
            log_blocked_only: fields.optional("logBlockedOnly", boolean()),
            rate_limit_per_ip: fields.optional("rateLimitPerIp", integer(10, 1000)),
        })
    }
}

/// Query parameters. The ones that are not refused when invalid are read as
/// text, and documented with the type they should have.
pub struct Params<T>(pub T);

impl<T: DeserializeOwned> FromRequestParts<ApiState> for Params<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &ApiState) -> Result<Self, ApiError> {
        Query::from_request_parts(parts, state)
            .await
            .map(|Query(params)| Self(params))
            .map_err(|_| ApiError::INVALID_FILTERS)
    }
}

impl<T: JsonSchema> OperationInput for Params<T> {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        let settings = SchemaSettings::draft2020_12().with(|settings| {
            settings.inline_subschemas = true;
            settings.meta_schema = None;
        });
        let mut schema = settings.into_generator().into_root_schema_for::<T>();
        let properties = schema
            .as_object_mut()
            .and_then(|it| it.get_mut("properties"));
        if let Some(Value::Object(properties)) = properties {
            properties.values_mut().for_each(without_null);
        }
        let params = parameters_from_schema(ctx, schema, ParamLocation::Query);
        add_parameters(ctx, operation, params);
    }
}

/// `Option` allows `null`, which a query string cannot hold.
fn without_null(schema: &mut Value) {
    if let Some(Value::Array(values)) = schema.get_mut("enum") {
        values.retain(|value| !value.is_null());
    }
    if let Some(Value::Array(any)) = schema.get("anyOf") {
        let mut others = any.iter().filter(|option| option["type"] != "null");
        if let (Some(only), None) = (others.next(), others.next()) {
            *schema = only.clone();
        }
    } else if let Some(Value::Array(types)) = schema.get("type")
        && let Some(only) = types.iter().find(|kind| *kind != "null")
    {
        schema["type"] = only.clone();
    }
}

#[derive(Deserialize, JsonSchema)]
#[schemars(inline)]
pub struct ById {
    pub id: String,
}

#[derive(Deserialize, JsonSchema)]
pub struct PeriodParams {
    #[schemars(with = "Option<StatsPeriod>")]
    pub period: Option<String>,
    /// Replaces the start given by `period`.
    pub from: Option<Timestamp>,
    /// Not included. Without it, the period goes on until now.
    pub to: Option<Timestamp>,
}

#[derive(Deserialize, JsonSchema)]
pub struct TopParams {
    #[schemars(with = "Option<i64>")]
    pub limit: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct RuleParams {
    #[serde(rename = "type")]
    #[schemars(with = "Option<RuleType>")]
    pub kind: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct PageParams {
    pub page: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
pub struct SortParams {
    pub sort: Option<LogSort>,
    pub direction: Option<SortDirection>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FilterParams {
    pub action: Option<QueryAction>,
    pub domain: Option<String>,
    pub client_ip: Option<String>,
    pub from: Option<Timestamp>,
    pub to: Option<Timestamp>,
}
