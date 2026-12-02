//! 管理授權 + wipe-entities + 設計常數。

use axum::extract::{Json, Query};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use serde::Deserialize;

use crate::{config, gametext, store};

// ── 授權共用（嚴格 Fail-Closed + 常數時間比對） ──

#[derive(Deserialize)]
pub struct AdminQuery {
    pub mg_key: Option<String>,
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub(crate) fn is_admin_key_valid(cfg: &config::Server, provided: Option<&str>) -> bool {
    let expected = cfg.management_key.trim();
    if expected.is_empty() {
        return false;
    }
    provided
        .map(str::trim)
        .is_some_and(|cand| ct_eq(cand.as_bytes(), expected.as_bytes()))
}

pub(crate) fn is_admin_authorized(cfg: &config::Server, query: &AdminQuery) -> bool {
    is_admin_key_valid(cfg, query.mg_key.as_deref())
}

pub(crate) fn is_admin_headers_or_query_authorized(
    cfg: &config::Server,
    headers: &HeaderMap,
    query: &AdminQuery,
) -> bool {
    is_admin_request_authorized(cfg, headers, None) || is_admin_authorized(cfg, query)
}

pub(crate) fn is_admin_request_authorized(
    cfg: &config::Server,
    headers: &HeaderMap,
    raw_query: Option<&str>,
) -> bool {
    if let Some(hdr) = headers.get("x-admin-key").and_then(|v| v.to_str().ok())
        && is_admin_key_valid(cfg, Some(hdr))
    {
        return true;
    }
    if let Some(qs) = raw_query {
        for pair in qs.split('&') {
            if let Some((k, v)) = pair.split_once('=')
                && k == "mg_key"
                && is_admin_key_valid(cfg, Some(v))
            {
                return true;
            }
        }
    }
    false
}

// ── /api/design-constants ──

pub async fn design_constants() -> impl IntoResponse {
    Json(config::design_constants())
}

// ── /api/admin/wipe-entities ──

pub async fn wipe_entities(
    axum::extract::State(state): axum::extract::State<crate::server::run::AppState>,
    headers: HeaderMap,
    Query(q): Query<AdminQuery>,
) -> impl IntoResponse {
    if !is_admin_headers_or_query_authorized(&state.cfg, &headers, &q) {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({"error":"未經授權的管理操作"})),
        )
            .into_response();
    }
    let Some(st) = store::get_store() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({"error":"store not initialized"})),
        )
            .into_response();
    };
    let mut s = st.write();
    if let Err(e) = s.clear_all_entities() {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": e.to_string()})),
        )
            .into_response();
    }
    let body = gametext::admin_wipe_response();
    (
        StatusCode::OK,
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        body,
    )
        .into_response()
}
