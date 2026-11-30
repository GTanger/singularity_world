//! 啟動 Axum HTTP／WebSocket（對齊既有 `main` + `http_routes`）。

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::header;
use axum::response::{Html, IntoResponse};
use axum::routing::{delete, get, post, put};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tower_http::services::ServeDir;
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

    let app = Router::new()
        // WebSocket
        .route("/ws", get(ws_upgrade))
        // 設計常數
        .route("/api/design-constants", get(http_api::design_constants))
        // 管理：清除所有實體
        .route("/api/admin/wipe-entities", post(http_api::wipe_entities))
        // 玩家當前房間
        .route("/api/player-room", get(http_api::player_room))
        // 地圖檢視器資料
        .route("/data/rooms.json", get(http_api::rooms_data))
        // 星盤拓撲
        .route("/api/topology", get(http_api::topology))
        // v5 時辰、氣候（explore 已統一走 WS 路徑）
        .route("/api/time", get(http_api::game_time))
        .route("/api/climate", get(http_api::climate))
        // 房間管理 CRUD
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
        // 房間心智圖編輯器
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
        // HTML 頁面路由
        .route("/map_viewer", get(serve_map_viewer))
        .route("/eco_viewer", get(serve_eco_viewer))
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
        .route("/rim", get(serve_rim_world))
        .route("/star_chart", get(serve_star_chart))
        .route("/dashboard", get(serve_dashboard))
        .route("/admin", get(serve_admin))
        .route("/behavior_mindmap", get(serve_behavior_mindmap))
        .route("/behavior_mindmap.html", get(serve_behavior_mindmap))
        // 生態 API
        .route("/api/eco/map", get(http_api::eco_map))
        .route("/api/eco/entities", get(http_api::eco_entities))
        .route(
            "/api/eco/npc-thoughts",
            get(http_api::handle_eco_npc_thoughts),
        )
        .route("/api/eco/pulse", get(http_api::eco_pulse))
        // 微步 2：全地圖底板唯讀端點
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
        // 輕量版 RimWorld 無縫雙尺度 2D 平面大地圖與 HTTP 認證端點
        .route("/api/rim/auth", post(http_api::rim_auth_post))
        .route("/api/rim/me", get(http_api::rim_auth_me))
        .route("/api/rim/logout", post(http_api::rim_auth_logout))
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
        // 東南外海大島（Feature 6）奇幻百戶大世界 API
        .route("/api/island/state", get(http_api::island_state_get))
        .route("/api/island/pulse", get(http_api::island_pulse_get))
        .route("/api/island/leave", post(http_api::island_leave_post))
        .route("/api/island/map", get(http_api::island_map_get))
        .route("/api/island/tread_traces", get(http_api::island_tread_traces_get))
        .route("/api/island/setup", post(http_api::island_setup_post))
        .route("/api/island/move", post(http_api::island_move_post))
        .route("/api/island/act", post(http_api::island_act_post))
        .route("/api/island/talk", post(http_api::island_talk_post))
        .route("/api/island/scroll", get(http_api::island_scroll_get))
        .route(
            "/api/island/qa_cleanup",
            post(http_api::island_qa_cleanup_post),
        )
        // 靜態設定 JSON（terrain_ambience 等）
        .nest_service("/data/config", ServeDir::new("data/config"))
        .with_state(state.clone())
        // 靜態檔案服務 — web/ 目錄（fallback，對齊既有 `http.FileServer`）
        .fallback_service(ServeDir::new("web").precompressed_gzip())
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("no-cache, max-age=0, must-revalidate"),
        ));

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
