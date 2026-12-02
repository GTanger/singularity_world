//! 啟動 Axum HTTP／WebSocket（對齊既有 `main` + `http_routes`）。

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use axum::Router;
use axum::extract::{Request, State};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Json, Redirect, Response};
use axum::routing::{delete, get, post, put};
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::sync::mpsc;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;
use uuid::Uuid;

use crate::config::Server;

use super::grid_manager;
use super::handler::{WsConnection, handle_message};
use super::http_api;
use super::hub::{Hub, SEND_BUFFER_SIZE};
use super::room_editor;
use super::session::SessionStore;
use super::simulation_loop::spawn_simulation_main_loop;

#[derive(Clone)]
pub struct AppState {
    pub hub: Arc<Hub>,
    pub sessions: Arc<SessionStore>,
    pub cfg: Server,
}

/// 綁定 `cfg.port` 並服務 `/ws` 與所有 HTTP API。
pub async fn run(cfg: Server) -> anyhow::Result<()> {
    let max = cfg.max_websocket_conn.max(1) as usize;
    let hub = Arc::new(Hub::new(max));
    let sessions = Arc::new(SessionStore::new());
    let state = AppState { hub, sessions, cfg };
    grid_manager::init();
    crate::grid::substrate::runtime::init_global();
    let _ = crate::grid::outer_island::global_island();
    crate::grid::outer_island::living_chronicler_worker::spawn_living_chronicler_worker();
    http_api::spawn_rim_tick_loop();
    if grid_manager::get_runtime_square_grid().is_some_and(|g| g.has_peninsula_wilderness()) {
        crate::game::object_ecology::ensure_ecology_items_in_store();
    }
    spawn_simulation_main_loop(
        Arc::clone(&state.sessions),
        Arc::clone(&state.hub),
        state.cfg.clone(),
    );
    let port = state.cfg.port.clone();
    let app = build_app_router(state);

    let addr: SocketAddr = format!("0.0.0.0:{port}")
        .parse()
        .map_err(|e| anyhow::anyhow!("bad port: {e}"))?;
    tracing::info!("Rust server listening on http://{addr} (WebSocket /ws)");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}

/// 三區預設拒絕安全路由架構（禁止以零散 handler 補丁代替統一邊界）：
/// 1. Zone 1 `public_router`：極小顯式白名單，僅開放 `/` 登入頁、登入必需靜態檔、`/api/rim/{auth,me,logout}` 與 `/ws` 升級。
/// 2. Zone 3 `admin_router`：管理／編輯／診斷／舊觀測路由，統一經 `require_admin_gate`（Fail-Closed，空金鑰一律 403）。
/// 3. Zone 2 `authed_router`：全部遊戲 API、星盤／列傳與 `web/` 遊戲資產，統一經 `require_player_session` 預設拒絕（未登入網頁導回 `/`、API 回 401，並封鎖非正式 `.html` 開發頁）。
pub(crate) fn build_app_router(state: AppState) -> Router {
    let public_router = Router::new()
        .route("/", get(serve_index_html))
        .route("/index.html", get(serve_index_html))
        .route_service("/island-ui.css", ServeFile::new("web/island-ui.css"))
        .route_service("/island-ui.js", ServeFile::new("web/island-ui.js"))
        .route_service("/sw.js", ServeFile::new("web/sw.js"))
        .route_service(
            "/manifest.webmanifest",
            ServeFile::new("web/manifest.webmanifest"),
        )
        .route_service("/icon.svg", ServeFile::new("web/icon.svg"))
        .route_service("/favicon.ico", ServeFile::new("web/icon.svg"))
        .route("/api/rim/auth", post(http_api::rim_auth_post))
        .route("/api/rim/me", get(http_api::rim_auth_me))
        .route("/api/rim/logout", post(http_api::rim_auth_logout))
        .route("/ws", get(ws_upgrade))
        .with_state(state.clone());

    let admin_router = Router::new()
        .route("/api/design-constants", get(http_api::design_constants))
        .route("/api/admin/wipe-entities", post(http_api::wipe_entities))
        .route("/api/player-room", get(http_api::player_room))
        .route("/data/rooms.json", get(http_api::rooms_data))
        .route("/api/topology", get(http_api::topology))
        .route("/api/time", get(http_api::game_time))
        .route("/api/climate", get(http_api::climate))
        .route(
            "/api/rooms",
            get(http_api::list_rooms).post(http_api::create_room),
        )
        .route(
            "/api/rooms/{id}",
            get(http_api::get_room_admin)
                .put(http_api::update_room)
                .delete(http_api::delete_room),
        )
        .route("/api/rooms/{id}/rename", post(http_api::rename_room))
        .route("/api/rooms/{id}/exits", post(http_api::add_exit))
        .route(
            "/api/rooms/{from_id}/exits/{direction}",
            delete(http_api::remove_exit),
        )
        .route("/api/room-editor/graph", get(room_editor::graph))
        .route("/api/room-editor/room", post(room_editor::create))
        .route(
            "/api/room-editor/room/{id}",
            put(room_editor::update).delete(room_editor::delete),
        )
        .route(
            "/api/room-editor/link",
            post(room_editor::link_create).delete(room_editor::link_delete),
        )
        .route("/api/room-editor/layout", put(room_editor::layout))
        .route("/api/room-editor/reload", post(room_editor::reload))
        .route(
            "/api/room-editor/groups",
            get(room_editor::groups_get).post(room_editor::groups_post),
        )
        .route("/map_viewer", get(serve_map_viewer))
        .route("/eco_viewer", get(serve_eco_viewer))
        .route("/rim", get(serve_rim_world))
        .route("/star_chart", get(serve_star_chart))
        .route("/dashboard", get(serve_dashboard))
        .route("/admin", get(serve_admin))
        .route("/behavior_mindmap", get(serve_behavior_mindmap))
        .route("/behavior_mindmap.html", get(serve_behavior_mindmap))
        .route("/api/eco/map", get(http_api::eco_map))
        .route("/api/eco/entities", get(http_api::eco_entities))
        .route(
            "/api/eco/npc-thoughts",
            get(http_api::handle_eco_npc_thoughts),
        )
        .route("/api/eco/pulse", get(http_api::eco_pulse))
        .route("/api/substrate/meta", get(http_api::substrate_meta))
        .route(
            "/api/substrate/basemap.png",
            get(http_api::substrate_basemap),
        )
        .route("/api/substrate/window", get(http_api::substrate_window))
        .route("/api/substrate/cell", get(http_api::substrate_cell))
        .route(
            "/api/substrate/social_summary",
            get(http_api::substrate_social_summary),
        )
        .nest_service("/data/config", ServeDir::new("data/config"))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            require_admin_gate,
        ))
        .with_state(state.clone());

    let authed_router = Router::new()
        .route("/world_atlas", get(http_api::world_atlas_page_get))
        .route(
            "/api/world_atlas/snapshot",
            get(http_api::world_atlas_snapshot_get),
        )
        .route("/api/world_atlas/node", get(http_api::world_atlas_node_get))
        .route("/chronicle", get(http_api::chronicle_page_get))
        .route("/api/chronicle/index", get(http_api::chronicle_index_get))
        .route("/api/chronicle/actor", get(http_api::chronicle_actor_get))
        .route(
            "/api/chronicle/article",
            get(http_api::chronicle_article_get),
        )
        .route(
            "/api/chronicle/export-md",
            post(http_api::chronicle_export_md_post),
        )
        .route("/api/rim/state", get(http_api::rim_state))
        .route("/api/rim/cmd", post(http_api::rim_cmd))
        .route("/api/rim/talk", post(http_api::rim_talk_post))
        .route("/api/rim/trade", post(http_api::rim_trade_post))
        .route("/api/rim/portrait/image", get(http_api::rim_portrait_image))
        .route(
            "/api/rim/portrait/regen",
            post(http_api::rim_portrait_regen),
        )
        .route(
            "/api/rim/byok",
            get(http_api::rim_byok_get).post(http_api::rim_byok_post),
        )
        .route("/api/island/state", get(http_api::island_state_get))
        .route("/api/island/ws", get(http_api::island_ws_get))
        .route("/api/island/pulse", get(http_api::island_pulse_get))
        .route("/api/island/leave", post(http_api::island_leave_post))
        .route("/api/island/map", get(http_api::island_map_get))
        .route(
            "/api/island/tread_traces",
            get(http_api::island_tread_traces_get),
        )
        .route(
            "/api/island/town_blueprints",
            get(http_api::island_town_blueprints_get),
        )
        .route("/api/island/setup", post(http_api::island_setup_post))
        .route("/api/island/move", post(http_api::island_move_post))
        .route("/api/island/act", post(http_api::island_act_post))
        .route("/api/island/talk", post(http_api::island_talk_post))
        .route("/api/island/scroll", get(http_api::island_scroll_get))
        .route(
            "/api/island/qa_cleanup",
            post(http_api::island_qa_cleanup_post),
        )
        .fallback_service(ServeDir::new("web").precompressed_gzip())
        .layer(middleware::from_fn_with_state(
            state.clone(),
            require_player_session,
        ))
        .with_state(state);

    public_router
        .merge(admin_router)
        .merge(authed_router)
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("no-cache, max-age=0, must-revalidate"),
        ))
}

fn is_browser_navigation(req: &Request) -> bool {
    let path = req.uri().path();
    if path.starts_with("/api/") {
        return false;
    }
    if req
        .headers()
        .get("sec-fetch-mode")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|m| m.eq_ignore_ascii_case("navigate"))
    {
        return true;
    }
    if req
        .headers()
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|a| a.contains("text/html"))
    {
        return true;
    }
    path.to_ascii_lowercase().ends_with(".html")
}

fn is_allowed_player_html(path: &str) -> bool {
    matches!(
        path.to_ascii_lowercase().as_str(),
        "/index.html" | "/island-5m.html"
    )
}

async fn require_player_session(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let is_admin =
        http_api::is_admin_request_authorized(&state.cfg, req.headers(), req.uri().query());
    let is_creator = http_api::is_creator_token_authorized(req.headers(), req.uri().query());
    let has_session = is_admin
        || is_creator
        || http_api::resolve_viewer_pid_async(req.headers())
            .await
            .is_some();
    if !has_session {
        if is_browser_navigation(&req) {
            return Redirect::to("/").into_response();
        }
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "ok": false, "msg": "請先登入旅人帳號" })),
        )
            .into_response();
    }

    let path = req.uri().path();
    if path.to_ascii_lowercase().ends_with(".html") && !is_allowed_player_html(path) && !is_admin {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    }

    next.run(req).await
}

async fn require_admin_gate(State(state): State<AppState>, req: Request, next: Next) -> Response {
    if !http_api::is_admin_request_authorized(&state.cfg, req.headers(), req.uri().query()) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "error": "未經授權的管理存取" })),
        )
            .into_response();
    }
    next.run(req).await
}

async fn serve_index_html() -> impl IntoResponse {
    serve_html_page("index.html").await
}

async fn ws_upgrade(ws: WebSocketUpgrade, State(st): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, st))
}

/// HTML 頁面：讀取 web/ 下的 .html 檔並回傳（對齊既有 的 http.ServeFile）。
async fn serve_html_page(filename: &str) -> impl IntoResponse {
    let path = PathBuf::from("web").join(filename);
    match tokio::fs::read_to_string(&path).await {
        Ok(content) => (
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (
                    header::CACHE_CONTROL,
                    "no-cache, max-age=0, must-revalidate",
                ),
            ],
            Html(content),
        )
            .into_response(),
        Err(_) => (axum::http::StatusCode::NOT_FOUND, "Not Found").into_response(),
    }
}

async fn serve_map_viewer() -> impl IntoResponse {
    serve_html_page("map_viewer.html").await
}
async fn serve_eco_viewer() -> impl IntoResponse {
    serve_html_page("eco_viewer.html").await
}
async fn serve_rim_world() -> impl IntoResponse {
    serve_html_page("rim.html").await
}
async fn serve_star_chart() -> impl IntoResponse {
    serve_html_page("star_chart.html").await
}
async fn serve_dashboard() -> impl IntoResponse {
    serve_html_page("dashboard.html").await
}
async fn serve_admin() -> impl IntoResponse {
    serve_html_page("admin.html").await
}
async fn serve_behavior_mindmap() -> impl IntoResponse {
    serve_html_page("behavior_mindmap.html").await
}

async fn handle_socket(mut socket: WebSocket, st: AppState) {
    let conn_id = Uuid::new_v4();
    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(SEND_BUFFER_SIZE);
    if !st.hub.register(conn_id, tx.clone()) {
        let _ = socket.close().await;
        return;
    }
    let (mut sink, mut stream) = socket.split();
    // close_tx：read loop 正常結束時通知 write_task 主動 close sink，避免 CLOSE_WAIT 累積
    let (close_tx, mut close_rx) = mpsc::channel::<()>(1);
    let write_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                // 優先處理 close 信號
                biased;
                _ = close_rx.recv() => {
                    // 主動 close sink——讓 TCP FIN 正常交握，不留 CLOSE_WAIT
                    let _ = sink.close().await;
                    break;
                }
                msg = rx.recv() => {
                    let Some(msg) = msg else { break };
                    let text = String::from_utf8_lossy(&msg).into_owned();
                    // 10 秒 send timeout——client TCP 半關時防止 write_task 無限卡
                    // 卡住會使 mpsc channel 256 buffer 滿，blocking_send 全卡 → spawn_blocking thread 耗盡 → server 死鎖
                    match tokio::time::timeout(
                        std::time::Duration::from_secs(10),
                        sink.send(Message::Text(text.into())),
                    ).await {
                        Ok(Ok(())) => {}
                        _ => break,  // timeout / error 都中止 write side
                    }
                }
            }
        }
    });
    let conn = Arc::new(WsConnection {
        conn_id,
        tx: tx.clone(),
        player_id: RwLock::new(None),
        sessions: st.sessions.clone(),
        hub: st.hub.clone(),
        cfg: st.cfg.clone(),
    });
    // 120 秒沒任何訊息視為殭屍連線（手機/瀏覽器半關連線不會主動送 close frame），主動砍
    // 前端 heartbeat 每 30 秒一次 ping，正常應有 pong 往返不會 timeout
    loop {
        let next = tokio::time::timeout(std::time::Duration::from_secs(120), stream.next()).await;
        let msg = match next {
            Err(_) => {
                tracing::info!("ws idle timeout, closing conn_id={conn_id}");
                break;
            }
            Ok(None) => break,
            Ok(Some(Err(_))) => break,
            Ok(Some(Ok(m))) => m,
        };
        match msg {
            Message::Text(t) => {
                let c = conn.clone();
                let is_async_task =
                    t.contains("\"talk\"") || t.contains("\"Talk\"") || t.contains("\"do_action\"");
                let bytes = t.as_bytes().to_vec();
                let jh = tokio::task::spawn_blocking(move || {
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        handle_message(&c, &bytes);
                    }));
                    if let Err(e) = r {
                        let pmsg = if let Some(s) = e.downcast_ref::<&str>() {
                            s.to_string()
                        } else if let Some(s) = e.downcast_ref::<String>() {
                            s.clone()
                        } else {
                            "unknown panic".to_string()
                        };
                        tracing::error!("[handle_message PANIC] {pmsg}");
                    }
                });
                if is_async_task {
                    tokio::spawn(async move {
                        if let Err(e) = jh.await {
                            tracing::error!("[handle_message JOIN ERR] {e}");
                        }
                    });
                } else if let Err(e) = jh.await {
                    tracing::error!("[handle_message JOIN ERR] {e}");
                }
            }
            Message::Binary(b) => {
                let c = conn.clone();
                let jh = tokio::task::spawn_blocking(move || {
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        handle_message(&c, &b);
                    }));
                    if let Err(e) = r {
                        let pmsg = if let Some(s) = e.downcast_ref::<&str>() {
                            s.to_string()
                        } else if let Some(s) = e.downcast_ref::<String>() {
                            s.clone()
                        } else {
                            "unknown panic".to_string()
                        };
                        tracing::error!("[handle_message PANIC] {pmsg}");
                    }
                })
                .await;
                if let Err(e) = jh {
                    tracing::error!("[handle_message JOIN ERR] {e}");
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }
    if let Ok(g) = conn.player_id.read()
        && let Some(ref pid) = *g
    {
        conn.sessions.remove_if_connection(pid, conn_id);
    }
    st.hub.unregister(conn_id);
    // 通知 write_task 主動 close sink（正常 TCP FIN 交握，避免 CLOSE_WAIT 堆積）
    // close_tx send 失敗（channel 已關）就直接 abort 作 fallback
    if close_tx.send(()).await.is_err() {
        write_task.abort();
    }
}

#[cfg(test)]
mod security_router_tests {
    use super::*;

    async fn spawn_test_server(management_key: &str) -> (String, tokio::task::JoinHandle<()>) {
        let mut cfg = Server::load_default();
        cfg.management_key = management_key.to_string();
        let state = AppState {
            hub: Arc::new(Hub::new(8)),
            sessions: Arc::new(SessionStore::new()),
            cfg,
        };
        let app = build_app_router(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().expect("local addr");
        let handle = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });
        (format!("http://{addr}"), handle)
    }

    fn no_redirect_client() -> reqwest::Client {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("reqwest client")
    }

    #[tokio::test]
    async fn three_zone_default_deny_enforces_public_authed_and_admin_boundaries() {
        // 1. 空 management_key 必須 Fail-Closed（所有管理端點一律 403）
        let (base, handle) = spawn_test_server("").await;
        let client = no_redirect_client();

        // Zone 1: 公開登入外殼可匿名存取
        let r = client.get(format!("{base}/")).send().await.expect("GET /");
        assert_eq!(r.status(), reqwest::StatusCode::OK);
        let r = client
            .get(format!("{base}/island-ui.js"))
            .send()
            .await
            .expect("GET /island-ui.js");
        assert_eq!(r.status(), reqwest::StatusCode::OK);
        let r = client
            .get(format!("{base}/api/rim/me"))
            .send()
            .await
            .expect("GET /api/rim/me");
        assert_eq!(r.status(), reqwest::StatusCode::UNAUTHORIZED);
        let me_body: serde_json::Value = r.json().await.expect("rim/me json");
        assert_eq!(me_body.get("ok").and_then(|v| v.as_bool()), Some(false));
        assert!(
            me_body.get("sky_time").is_some(),
            "/api/rim/me must reach Zone 1 handler directly"
        );

        // Zone 2: 未登入瀏覽器直連遊戲頁／星盤／列傳／開發頁一律 303 導回 `/`
        for path in [
            "/island-5m.html",
            "/world_atlas",
            "/chronicle",
            "/admin.html",
            "/seam-lab.html",
        ] {
            let r = client
                .get(format!("{base}{path}"))
                .header("Accept", "text/html")
                .send()
                .await
                .unwrap_or_else(|e| panic!("GET {path}: {e}"));
            assert_eq!(
                r.status(),
                reqwest::StatusCode::SEE_OTHER,
                "unauth browser GET {path} must redirect 303 to /"
            );
            assert_eq!(
                r.headers().get("location").and_then(|v| v.to_str().ok()),
                Some("/"),
                "unauth browser GET {path} location must be /"
            );
        }

        // Zone 2: 未登入 API 與靜態遊戲資料一律 401
        for path in [
            "/data/island-5m-world.json",
            "/island-5m-engine.js",
            "/api/rim/state",
            "/api/island/ws",
            "/api/island/tread_traces",
            "/api/island/town_blueprints",
            "/api/world_atlas/snapshot",
            "/api/chronicle/index",
        ] {
            let r = client
                .get(format!("{base}{path}"))
                .send()
                .await
                .unwrap_or_else(|e| panic!("GET {path}: {e}"));
            assert_eq!(
                r.status(),
                reqwest::StatusCode::UNAUTHORIZED,
                "unauth fetch {path} must return 401"
            );
        }

        // Zone 3: 管理與編輯路由在空金鑰時 Fail-Closed 一律 403
        for path in [
            "/admin",
            "/api/rooms",
            "/api/room-editor/graph",
            "/api/eco/entities",
            "/api/substrate/meta",
            "/data/config/server_defaults.json",
        ] {
            let r = client
                .get(format!("{base}{path}"))
                .send()
                .await
                .unwrap_or_else(|e| panic!("GET {path}: {e}"));
            assert_eq!(
                r.status(),
                reqwest::StatusCode::FORBIDDEN,
                "admin GET {path} must fail-closed 403"
            );
        }
        let r = client
            .post(format!("{base}/api/admin/wipe-entities"))
            .send()
            .await
            .expect("POST wipe-entities");
        assert_eq!(r.status(), reqwest::StatusCode::FORBIDDEN);

        // 已登入一般玩家：可取遊戲靜態檔，但不得存取非正式開發 HTML（404）與管理路由（403）
        let test_sid = "router_sec_test_sid_01";
        http_api::insert_test_session_for_router(test_sid, "sec_test_player");
        let cookie_hdr = format!("sw_rim_sid={test_sid}");

        let r = client
            .get(format!("{base}/island-5m-engine.js"))
            .header("Cookie", &cookie_hdr)
            .send()
            .await
            .expect("authed GET /island-5m-engine.js");
        assert_eq!(r.status(), reqwest::StatusCode::OK);

        let r_bp = client
            .get(format!("{base}/api/island/town_blueprints"))
            .header("Cookie", &cookie_hdr)
            .send()
            .await
            .expect("authed GET /api/island/town_blueprints");
        assert_eq!(r_bp.status(), reqwest::StatusCode::OK);
        let bp_body = r_bp.text().await.expect("read town_blueprints body");
        let bp_json: serde_json::Value =
            serde_json::from_str(&bp_body).expect("parse town_blueprints json");
        assert_eq!(bp_json["ok"], true);
        assert_eq!(bp_json["town_count"], 34);
        assert_eq!(bp_json["version"], "93088cd75fe771c1");

        let r = client
            .get(format!("{base}/admin.html"))
            .header("Cookie", &cookie_hdr)
            .header("Accept", "text/html")
            .send()
            .await
            .expect("authed non-admin GET /admin.html");
        assert_eq!(r.status(), reqwest::StatusCode::NOT_FOUND);

        let r = client
            .get(format!("{base}/seam-lab.html"))
            .header("Cookie", &cookie_hdr)
            .header("Accept", "text/html")
            .send()
            .await
            .expect("authed non-admin GET /seam-lab.html");
        assert_eq!(r.status(), reqwest::StatusCode::NOT_FOUND);

        let r = client
            .get(format!("{base}/api/room-editor/graph"))
            .header("Cookie", &cookie_hdr)
            .send()
            .await
            .expect("authed non-admin GET /api/room-editor/graph");
        assert_eq!(r.status(), reqwest::StatusCode::FORBIDDEN);

        handle.abort();

        // 2. 設定管理金鑰時：錯金鑰 403，對金鑰可進入 Zone 3
        let (base2, handle2) = spawn_test_server("super-secret-admin-key").await;
        let r = client
            .get(format!("{base2}/admin"))
            .header("X-Admin-Key", "wrong-key")
            .send()
            .await
            .expect("wrong key GET /admin");
        assert_eq!(r.status(), reqwest::StatusCode::FORBIDDEN);

        let r = client
            .get(format!("{base2}/admin"))
            .header("X-Admin-Key", "super-secret-admin-key")
            .send()
            .await
            .expect("valid key GET /admin");
        assert_eq!(r.status(), reqwest::StatusCode::OK);

        handle2.abort();
    }
}
