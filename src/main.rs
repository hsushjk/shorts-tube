//! shorts-tube — a short-video streaming server for LAN and constrained environments.
//!
//! Startup sequence (no scanning; ready almost immediately):
//!   1. Load config.toml
//!   2. Open the SQLite index (reuse of previous scan results)
//!   3. Start the HTTP server; missing thumbnails are generated in the background
//!
//! Scans must be triggered manually by an administrator from the admin page.

mod auth;
mod config;
mod db;
mod routes;
mod scan;
mod state;
mod subs;
mod thumbs;
mod transcode;

use anyhow::Result;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "shortstube=info,tower_http=warn".into()),
        )
        .with(tracing_subscriber::fmt::layer().without_time())
        .init();

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));

    let cfg_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let cwd = PathBuf::from("config.toml");
            if cwd.exists() {
                cwd
            } else {
                exe_dir.join("config.toml")
            }
        });

    if !cfg_path.exists() {
        if let Some(parent) = cfg_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&cfg_path, "# shorts-tube configuration. See config.example.toml.\n# Changes made from the admin page are merged into this file.\n")?;
        tracing::info!("已生成默认配置: {}", cfg_path.display());
    }
    let cfg = config::Config::load(&cfg_path)?;
    let data_dir = cfg.data_dir();
    std::fs::create_dir_all(data_dir.join("thumbs"))?;

    let db_path = data_dir.join("shorts-tube.db");
    let db = db::Db::open(&db_path)?;
    match db.cleanup_expired_sessions() {
        Ok(n) if n > 0 => tracing::info!("清理过期会话: {n} 条"),
        _ => {}
    }
    tracing::info!("索引库: {}", db_path.display());

    for lib in &cfg.libraries {
        let n = db.media_count(&lib.id).unwrap_or(0);
        let exists = std::path::Path::new(&lib.path).exists();
        tracing::info!("媒体库 {:<10} {:<28} {:>7} 条{}", lib.id, lib.path, n,
            if exists { "" } else { "  [路径不存在]" });
    }

    let web_dir = exe_dir.join("web");
    let web_dir = if web_dir.exists() { web_dir } else { PathBuf::from("web") };

    let state = Arc::new(state::AppState {
        cfg_path: cfg_path.clone(),
        cfg: Arc::new(RwLock::new(Arc::new(cfg.clone()))),
        db: db.clone(),
        scan: Arc::new(scan::ScanState::default()),
        data_dir: data_dir.clone(),
        web_dir,
        presence: std::sync::Mutex::new(std::collections::HashMap::new()),
        rate: std::sync::Mutex::new(std::collections::HashMap::new()),
        transcode_child: std::sync::Mutex::new(None),
        transcode_paused: std::sync::atomic::AtomicBool::new(false),
        thumb_inflight: std::sync::Mutex::new(std::collections::HashSet::new()),
    });

    // Background thumbnail generation (does not block startup).
    thumbs::spawn_thumb_workers(Arc::clone(&state));

    // Background pre-transcoding of files the browser cannot play.
    transcode::spawn_worker(Arc::clone(&state));

    // Remove expired sessions hourly.
    {
        let db_task = db.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(3600));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                match db_task.cleanup_expired_sessions() {
                    Ok(n) if n > 0 => tracing::info!("清理过期会话: {n} 条"),
                    _ => {}
                }
            }
        });
    }

    let addr = format!("{}:{}", cfg.server.host, cfg.server.port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("shorts-tube 已启动 http://{addr}  (配置: {})", cfg_path.display());

    axum::serve(
        listener,
        routes::app(state).into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await?;
    Ok(())
}
