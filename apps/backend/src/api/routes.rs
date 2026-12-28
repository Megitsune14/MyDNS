use std::{collections::HashMap, fmt::Write, ops::Range};

use axum::{
    Json,
    extract::{Path, State},
};
use tracing::warn;

use super::{
    ApiError, ApiState,
    auth::CurrentUser,
    input::{
        Body, ById, Credentials, FilterParams, PageParams, Params, PasswordChange, PeriodParams,
        RuleParams, SortParams, TopParams,
    },
    output::{
        ApiResult, BlocklistInfo, CacheInfo, Created, Csv, DONE, Deleted, DnsInfo, Done,
        MemoryUsage, QueryLogPage, Session, StatsOverview, SystemInfo, TopClient,
    },
    validate::FieldErrors,
};
use crate::{
    blocklists::{BlocklistStatus, SyncError},
    filter::{RuleSet, compile_regex},
    live::LiveEvent,
    model::{
        BlocklistSource, BlocklistSourcePatch, Device, DevicePatch, DomainCount, LogFilter,
        LogOrder, NewBlocklistSource, NewRule, PatternType, QueryAction, QueryLog, Rule, RulePatch,
        RuleType, Settings, SettingsPatch, StatsPeriod, TimelinePoint, Timestamp, User,
    },
    password,
};

const DEFAULT_TOP: i64 = 20;
const DEFAULT_PAGE_SIZE: i64 = 50;
const MAX_PAGE_SIZE: i64 = 500;
const EXPORT_LIMIT: i64 = 10_000;

fn last_day() -> Range<Timestamp> {
    Timestamp::now().minus_millis(Timestamp::DAY_MS).onwards()
}

fn period(params: &PeriodParams) -> Range<Timestamp> {
    let period = params.period.as_ref().and_then(|it| it.parse().ok());
    let days = match period.unwrap_or(StatsPeriod::Day) {
        StatsPeriod::Day => 1,
        StatsPeriod::Week => 7,
        StatsPeriod::Month => 30,
        StatsPeriod::Quarter => 90,
    };
    let since = Timestamp::now().minus_millis(days * Timestamp::DAY_MS);
    let onwards = params.from.unwrap_or(since).onwards();
    onwards.start..params.to.unwrap_or(onwards.end)
}

fn percentage(part: f64, total: f64) -> i64 {
    if total == 0.0 {
        0
    } else {
        (part / total * 100.0).round() as i64
    }
}

pub async fn login(
    State(state): State<ApiState>,
    Body(given): Body<Credentials>,
) -> ApiResult<Session> {
    let denied = ApiError::Unauthorized("Identifiants incorrects");
    let Some(user) = state.storage.user(&given.username).await? else {
        return Err(denied);
    };
    if !password::verify(given.password, user.password_hash.clone()).await? {
        return Err(denied);
    }
    let token = state.tokens.issue(&user.username)?;
    Ok(Json(Session { token, user }))
}

pub async fn me(
    CurrentUser(username): CurrentUser,
    State(state): State<ApiState>,
) -> ApiResult<User> {
    let user = state.storage.user(&username).await?;
    let user = user.ok_or(ApiError::NotFound("Utilisateur introuvable"))?;
    Ok(Json(user))
}

pub async fn change_password(
    CurrentUser(username): CurrentUser,
    State(state): State<ApiState>,
    Body(passwords): Body<PasswordChange>,
) -> ApiResult<Done> {
    let wrong = ApiError::BadRequest("Mot de passe actuel incorrect");
    let Some(user) = state.storage.user(&username).await? else {
        return Err(wrong);
    };
    if !password::verify(passwords.current, user.password_hash).await? {
        return Err(wrong);
    }
    let hash = password::hash(passwords.new).await?;
    state.storage.update_user_password(&username, &hash).await?;
    Ok(Json(DONE))
}

pub async fn overview(_: CurrentUser, State(state): State<ApiState>) -> ApiResult<StatsOverview> {
    let totals = state.storage.log_totals(last_day()).await?;
    let hits = state.engine.cache_hits() as f64;
    let lookups = hits + state.engine.cache_misses() as f64;
    Ok(Json(StatsOverview {
        total_queries: totals.total,
        blocked_queries: totals.blocked,
        blocked_percent: percentage(totals.blocked as f64, totals.total as f64),
        active_clients: totals.clients,
        cache_hit_rate: percentage(hits, lookups),
        blocklist_entries: state.filter.blocklist_len(),
        uptime: state.started.elapsed().as_secs(),
    }))
}

pub async fn timeline(
    _: CurrentUser,
    State(state): State<ApiState>,
    Params(params): Params<PeriodParams>,
) -> ApiResult<Vec<TimelinePoint>> {
    Ok(Json(state.storage.timeline(period(&params)).await?))
}

fn top_limit(params: &TopParams) -> i64 {
    params
        .limit
        .as_ref()
        .and_then(|limit| limit.parse().ok())
        .unwrap_or(DEFAULT_TOP)
        .clamp(1, MAX_PAGE_SIZE)
}

pub async fn top_domains(
    _: CurrentUser,
    State(state): State<ApiState>,
    Params(range): Params<PeriodParams>,
    Params(params): Params<TopParams>,
) -> ApiResult<Vec<DomainCount>> {
    let limit = top_limit(&params);
    let domains = state
        .storage
        .top_domains(period(&range), None, limit)
        .await?;
    Ok(Json(domains))
}

pub async fn top_blocked(
    _: CurrentUser,
    State(state): State<ApiState>,
    Params(range): Params<PeriodParams>,
    Params(params): Params<TopParams>,
) -> ApiResult<Vec<DomainCount>> {
    let action = Some(QueryAction::Blocked);
    let limit = top_limit(&params);
    let domains = state
        .storage
        .top_domains(period(&range), action, limit)
        .await?;
    Ok(Json(domains))
}

pub async fn top_clients(
    _: CurrentUser,
    State(state): State<ApiState>,
    Params(range): Params<PeriodParams>,
    Params(params): Params<TopParams>,
) -> ApiResult<Vec<TopClient>> {
    let limit = top_limit(&params);
    let clients = state.storage.top_clients(period(&range), limit).await?;
    let mut aliases: HashMap<_, _> = state
        .storage
        .devices()
        .await?
        .into_iter()
        .map(|device| (device.ip, device.alias))
        .collect();
    let clients = clients
        .into_iter()
        .map(|client| TopClient {
            alias: aliases.remove(&client.ip).flatten(),
            ip: client.ip,
            count: client.count,
        })
        .collect();
    Ok(Json(clients))
}

struct Page {
    page: i64,
    limit: i64,
}

fn page(params: &PageParams) -> Result<Page, ApiError> {
    let page = params.page.unwrap_or(1);
    let limit = params.limit.unwrap_or(DEFAULT_PAGE_SIZE);
    if page < 1 || !(1..=MAX_PAGE_SIZE).contains(&limit) {
        return Err(ApiError::INVALID_FILTERS);
    }
    Ok(Page { page, limit })
}

fn log_filter(params: FilterParams) -> Result<LogFilter, ApiError> {
    let given = |value: Option<String>| value.filter(|value| !value.is_empty());
    let domain = given(params.domain);
    if let Some(domain) = &domain {
        regex::Regex::new(domain).map_err(|_| ApiError::INVALID_FILTERS)?;
    }
    Ok(LogFilter {
        action: params.action,
        domain,
        client_ip: given(params.client_ip),
        from: params.from,
        to: params.to,
    })
}

async fn log_page(
    state: &ApiState,
    filter: &LogFilter,
    order: LogOrder,
    Page { page, limit }: Page,
) -> ApiResult<QueryLogPage> {
    let logs = state.storage.query_logs(filter, order, page, limit).await?;
    Ok(Json(QueryLogPage {
        items: logs.items,
        total: logs.total,
        page,
        limit,
        total_pages: logs.total.unsigned_abs().div_ceil(limit.unsigned_abs()),
    }))
}

pub async fn queries(
    _: CurrentUser,
    State(state): State<ApiState>,
    Params(filter): Params<FilterParams>,
    Params(order): Params<SortParams>,
    Params(params): Params<PageParams>,
) -> ApiResult<QueryLogPage> {
    let order = LogOrder {
        sort: order.sort.unwrap_or(LogOrder::NEWEST_FIRST.sort),
        direction: order.direction.unwrap_or(LogOrder::NEWEST_FIRST.direction),
    };
    log_page(&state, &log_filter(filter)?, order, page(&params)?).await
}

pub async fn delete_queries(_: CurrentUser, State(state): State<ApiState>) -> ApiResult<Deleted> {
    let deleted = state.storage.delete_query_logs().await?;
    Ok(Json(Deleted { deleted }))
}

pub async fn export_queries(
    _: CurrentUser,
    State(state): State<ApiState>,
    Params(filter): Params<FilterParams>,
) -> Result<Csv, ApiError> {
    let filter = log_filter(filter)?;
    let logs = state
        .storage
        .export_query_logs(&filter, EXPORT_LIMIT)
        .await?;
    Ok(Csv(csv(&logs)))
}

fn csv(logs: &[QueryLog]) -> String {
    let mut csv =
        String::from("timestamp,clientIp,domain,action,blockReason,responseTimeMs,upstream");
    for log in logs {
        let _ = write!(
            csv,
            "\n{},{},{},{},{},{},{}",
            log.timestamp,
            log.client_ip,
            csv_field(&log.domain),
            log.action.as_str(),
            csv_field(log.block_reason.as_deref().unwrap_or_default()),
            log.response_time_ms,
            csv_field(log.upstream.as_deref().unwrap_or_default()),
        );
    }
    csv
}

fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.into()
    }
}

pub async fn sources(
    _: CurrentUser,
    State(state): State<ApiState>,
) -> ApiResult<Vec<BlocklistSource>> {
    Ok(Json(state.storage.blocklist_sources().await?))
}

pub async fn create_source(
    _: CurrentUser,
    State(state): State<ApiState>,
    Body(source): Body<NewBlocklistSource>,
) -> Result<Created<BlocklistSource>, ApiError> {
    let source = state.storage.create_blocklist_source(source).await?;
    Ok(Created(source))
}

pub async fn update_source(
    _: CurrentUser,
    State(state): State<ApiState>,
    Path(ById { id }): Path<ById>,
    Body(patch): Body<BlocklistSourcePatch>,
) -> ApiResult<BlocklistSource> {
    let toggled = patch.enabled.is_some();
    let source = state.storage.update_blocklist_source(&id, patch).await?;
    let source = source.ok_or(ApiError::NotFound("Source introuvable"))?;
    if toggled {
        state.blocklists.rebuild().await?;
    }
    Ok(Json(source))
}

pub async fn delete_source(
    _: CurrentUser,
    State(state): State<ApiState>,
    Path(ById { id }): Path<ById>,
) -> ApiResult<Done> {
    if !state.storage.delete_blocklist_source(&id).await? {
        return Err(ApiError::NotFound("Source introuvable"));
    }
    state.blocklists.remove(&id).await?;
    Ok(Json(DONE))
}

async fn detached(
    sync: impl Future<Output = Result<usize, SyncError>> + Send + 'static,
) -> Result<usize, ApiError> {
    let result = tokio::spawn(sync).await.map_err(ApiError::internal)?;
    Ok(result?)
}

pub async fn sync_source(
    _: CurrentUser,
    State(state): State<ApiState>,
    Path(ById { id }): Path<ById>,
) -> ApiResult<BlocklistStatus> {
    let blocklists = state.blocklists.clone();
    detached(async move { blocklists.sync_one(&id).await }).await?;
    Ok(Json(state.blocklists.status()))
}

pub async fn sync_all(_: CurrentUser, State(state): State<ApiState>) -> ApiResult<BlocklistStatus> {
    let blocklists = state.blocklists.clone();
    detached(async move { blocklists.sync_all().await }).await?;
    Ok(Json(state.blocklists.status()))
}

pub async fn blocklist_status(
    _: CurrentUser,
    State(state): State<ApiState>,
) -> ApiResult<BlocklistStatus> {
    Ok(Json(state.blocklists.status()))
}

pub async fn rules(
    _: CurrentUser,
    State(state): State<ApiState>,
    Params(params): Params<RuleParams>,
) -> ApiResult<Vec<Rule>> {
    let kind = params
        .kind
        .filter(|kind| !kind.is_empty())
        .map(|kind| kind.parse::<RuleType>())
        .transpose();
    let rules = match kind {
        Ok(kind) => state.storage.rules(kind).await?,
        Err(_) => Vec::new(),
    };
    Ok(Json(rules))
}

async fn reload_rules(state: &ApiState) -> Result<(), ApiError> {
    let rules = state.storage.rules(None).await?;
    state.filter.set_rules(RuleSet::new(&rules));
    state.live.publish(&LiveEvent::RulesUpdated);
    Ok(())
}

fn check_pattern(pattern: &str, pattern_type: PatternType) -> Result<(), ApiError> {
    if pattern_type == PatternType::Regex && compile_regex(pattern).is_err() {
        return Err(ApiError::Invalid(FieldErrors::of(
            "pattern",
            "Invalid regex",
        )));
    }
    Ok(())
}

pub async fn create_rule(
    _: CurrentUser,
    State(state): State<ApiState>,
    Body(rule): Body<NewRule>,
) -> Result<Created<Rule>, ApiError> {
    check_pattern(&rule.pattern, rule.pattern_type)?;
    let rule = state.storage.create_rule(rule).await?;
    reload_rules(&state).await?;
    Ok(Created(rule))
}

pub async fn update_rule(
    _: CurrentUser,
    State(state): State<ApiState>,
    Path(ById { id }): Path<ById>,
    Body(patch): Body<RulePatch>,
) -> ApiResult<Rule> {
    if patch.pattern.is_some() || patch.pattern_type.is_some() {
        let rules = state.storage.rules(None).await?;
        if let Some(current) = rules.iter().find(|rule| rule.id == id) {
            let pattern = patch.pattern.as_ref().unwrap_or(&current.pattern);
            check_pattern(pattern, patch.pattern_type.unwrap_or(current.pattern_type))?;
        }
    }
    let rule = state.storage.update_rule(&id, patch).await?;
    let rule = rule.ok_or(ApiError::NotFound("Règle introuvable"))?;
    reload_rules(&state).await?;
    Ok(Json(rule))
}

pub async fn delete_rule(
    _: CurrentUser,
    State(state): State<ApiState>,
    Path(ById { id }): Path<ById>,
) -> ApiResult<Done> {
    if !state.storage.delete_rule(&id).await? {
        return Err(ApiError::NotFound("Règle introuvable"));
    }
    reload_rules(&state).await?;
    Ok(Json(DONE))
}

const UNKNOWN_DEVICE: ApiError = ApiError::NotFound("Appareil introuvable");

pub async fn devices(_: CurrentUser, State(state): State<ApiState>) -> ApiResult<Vec<Device>> {
    Ok(Json(state.storage.devices().await?))
}

pub async fn device(
    _: CurrentUser,
    State(state): State<ApiState>,
    Path(ById { id }): Path<ById>,
) -> ApiResult<Device> {
    let device = state.storage.device(&id).await?;
    Ok(Json(device.ok_or(UNKNOWN_DEVICE)?))
}

pub async fn update_device(
    _: CurrentUser,
    State(state): State<ApiState>,
    Path(ById { id }): Path<ById>,
    Body(patch): Body<DevicePatch>,
) -> ApiResult<Device> {
    let device = state.storage.update_device(&id, patch).await?;
    Ok(Json(device.ok_or(UNKNOWN_DEVICE)?))
}

pub async fn device_queries(
    _: CurrentUser,
    State(state): State<ApiState>,
    Path(ById { id }): Path<ById>,
    Params(params): Params<PageParams>,
) -> ApiResult<QueryLogPage> {
    let device = state.storage.device(&id).await?.ok_or(UNKNOWN_DEVICE)?;
    let filter = LogFilter {
        client_ip: Some(device.ip),
        ..LogFilter::default()
    };
    log_page(&state, &filter, LogOrder::NEWEST_FIRST, page(&params)?).await
}

pub async fn settings(_: CurrentUser, State(state): State<ApiState>) -> ApiResult<Settings> {
    Ok(Json(state.storage.settings().await?))
}

pub async fn update_settings(
    _: CurrentUser,
    State(state): State<ApiState>,
    Body(patch): Body<SettingsPatch>,
) -> ApiResult<Settings> {
    let retention = patch.log_retention_days;
    let settings = state.storage.update_settings(patch).await?;
    state.engine.apply_settings(settings.clone());
    if let Some(days) = retention {
        let storage = state.storage.clone();
        tokio::spawn(async move {
            if let Err(err) = storage.prune_query_logs(days).await {
                warn!(%err, "cannot apply the new log retention");
            }
        });
    }
    Ok(Json(settings))
}

pub async fn system_info(_: CurrentUser, State(state): State<ApiState>) -> ApiResult<SystemInfo> {
    let memory = memory_stats::memory_stats().map_or(0, |stats| stats.physical_mem);
    let engine = &state.engine;
    Ok(Json(SystemInfo {
        version: env!("CARGO_PKG_VERSION"),
        uptime: state.started.elapsed().as_secs(),
        memory_usage: MemoryUsage {
            rss: memory,
            heap_used: memory,
            heap_total: memory,
        },
        cache: CacheInfo {
            size: engine.cache_len(),
            max_entries: engine.settings().cache_max_entries,
            hits: engine.cache_hits(),
            misses: engine.cache_misses(),
        },
        blocklist: BlocklistInfo {
            entries: state.filter.blocklist_len(),
            last_sync: state.blocklists.status().last_sync_at,
        },
        dns: DnsInfo {
            port: state.dns_port,
            queries_total: engine.queries(),
            queries_blocked: engine.blocked(),
        },
    }))
}

pub async fn flush_cache(_: CurrentUser, State(state): State<ApiState>) -> ApiResult<Done> {
    state.engine.flush_cache();
    Ok(Json(DONE))
}
