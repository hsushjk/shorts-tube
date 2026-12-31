//! shorts-tube: a short-video streaming server for LAN and constrained environments.
//!
//! Startup sequence (no scanning; ready almost immediately):
//!   1. Load config.toml
//!   2. Open the SQLite index (reuse of previous scan results)
//!   3. Start the HTTP server; missing thumbnails are generated in the background
//!
//! Scanning runs through the mandatory pipeline (`/api/admin/scan`) or, when enabled, during the
//! configured idle window while no client is online.

mod auth;
mod config;
mod db;
mod logs;
mod pipeline;
mod presence;
mod rate_limit;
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
        .with(tracing_subscriber::fmt::layer())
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
    if let Err(msg) = cfg.validate() {
        anyhow::bail!("配置校验失败（{}）：{msg}", cfg_path.display());
    }
    let data_dir = cfg.data_dir();
    std::fs::create_dir_all(data_dir.join("thumbs"))?;
    // The data dir holds the DB (password hashes, sessions) and media derivatives: owner-only.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&data_dir, std::fs::Permissions::from_mode(0o700));
    }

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

    // Remove temp files left behind by a crash or SIGKILL: transcode outputs (.tmp-*.mp4 next
    // to the source) and thumbnail temp files (tmp-*.jpg under data/thumbs). Scans skip dotfiles,
    // so these files would not be cleaned up by a later scan.
    {
        let libs_sweep = cfg.libraries.clone();
        let data_dir_sweep = data_dir.clone();
        let cleaned = tokio::task::spawn_blocking(move || -> usize {
            let mut n = 0usize;
            for lib in &libs_sweep {
                let Ok(entries) = std::fs::read_dir(&lib.path) else { continue };
                for e in entries.flatten() {
                    let name = e.file_name();
                    let name = name.to_string_lossy();
                    if name.starts_with(".tmp-") && name.ends_with(".mp4") && std::fs::remove_file(e.path()).is_ok() {
                        n += 1;
                    }
                }
            }
            let thumbs = data_dir_sweep.join("thumbs");
            if let Ok(entries) = std::fs::read_dir(&thumbs) {
                for e in entries.flatten() {
                    let name = e.file_name();
                    let name = name.to_string_lossy();
                    if name.starts_with("tmp-")
                        && (name.ends_with(".jpg") || name.ends_with(".tmp"))
                        && std::fs::remove_file(e.path()).is_ok()
                    {
                        n += 1;
                    }
                }
            }
            n
        })
        .await
        .unwrap_or(0);
        if cleaned > 0 {
            tracing::info!("清理上次运行遗留的临时文件: {cleaned} 个");
        }
    }

    // Optional log files (off by default): a dedicated writer thread appends JSON lines.
    let log_opts = cfg.logging.file_options();
    let file_log = logs::FileLog::start(data_dir.clone(), log_opts.clone());
    let pipeline_logs = logs::PipelineLogs::new(logs::DEFAULT_LOG_LIMIT);
    let activity_log = logs::ActivityLog::new(logs::DEFAULT_LOG_LIMIT);
    if log_opts.enabled {
        // Show recent history again after a restart.
        pipeline_logs.restore(logs::load_recent(&data_dir, &log_opts.dir, "pipeline", logs::DEFAULT_LOG_LIMIT));
        activity_log.restore(logs::load_recent(&data_dir, &log_opts.dir, "activity", logs::DEFAULT_LOG_LIMIT));
    }
    pipeline_logs.attach_file(Arc::clone(&file_log));
    activity_log.attach_file(Arc::clone(&file_log));
    tracing::info!("日志落盘: {}", if log_opts.enabled { "已开启" } else { "关闭（仅内存）" });

    let state = Arc::new(state::AppState {
        cfg_path: cfg_path.clone(),
        cfg: Arc::new(RwLock::new(Arc::new(cfg.clone()))),
        db: db.clone(),
        pipeline: Arc::new(pipeline::PipelineState::default()),
        logs: Arc::new(pipeline_logs),
        activity: Arc::new(activity_log),
        file_log,
        data_dir: data_dir.clone(),
        web_dir,
        presence: std::sync::Mutex::new(std::collections::HashMap::new()),
        rate: Default::default(),
        thumb_inflight: std::sync::Mutex::new(std::collections::HashSet::new()),
        thumb_gate: Arc::new(tokio::sync::Semaphore::new(
            cfg.media.thumb_workers.clamp(1, 8) as usize,
        )),
    });

    // Idle auto-scan: runs the same pipeline as the manual trigger, inside the configured idle
    // window and only while no client (signed-in or anonymous) is online.
    {
        let st_tick = Arc::clone(&state);
        tokio::spawn(async move {
            let mut last_auto: i64 = 0;
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(30));
            loop {
                ticker.tick().await;
                pipeline::auto_tick(&st_tick, &mut last_auto);
            }
        });
    }

    // Periodically drops stale presence entries (heartbeat updates are O(1)).
    {
        let st_prune = Arc::clone(&state);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(60));
            loop {
                ticker.tick().await;
                presence::prune(&st_prune);
            }
        });
    }

    // Remove expired sessions hourly (run once at startup, then every hour).
    {
        let db_task = db.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(3600));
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

    let app = routes::app(Arc::clone(&state));
    // The graceful-shutdown future resolves only after every connection has finished. A client
    // streaming a long video can hold a connection open for hours, and supervisord sends SIGKILL
    // after stopwaitsecs (10 s by default), which would skip the pipeline stop and WAL checkpoint
    // below. Bound the drain from the moment the signal arrives (not from startup), then proceed
    // with the cleanup regardless.
    let (shutdown_tx, mut shutdown_rx) = tokio::sync::watch::channel(false);
    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown({
        let shutdown_tx = shutdown_tx.clone();
        async move {
            shutdown_signal().await;
            let _ = shutdown_tx.send(true);
        }
    });
    let server = std::future::IntoFuture::into_future(server);
    tokio::pin!(server);
    let drain_grace = async {
        let _ = shutdown_rx.wait_for(|v| *v).await;
        tokio::time::sleep(std::time::Duration::from_secs(SHUTDOWN_GRACE_SECS)).await;
    };
    tokio::select! {
        res = &mut server => res?,
        _ = drain_grace => {
            tracing::warn!("停机宽限期（{SHUTDOWN_GRACE_SECS} 秒）结束，仍有连接未结束，强制退出");
        }
    }
    tracing::info!("HTTP 服务已停止，正在停止后台任务…");
    routes::stop_pipeline_for_shutdown(&state).await;
    state.file_log.flush();
    state.db.checkpoint();
    tracing::info!("已退出");
    Ok(())
}

/// Maximum time to wait for in-flight HTTP connections to finish after SIGTERM/SIGINT.
/// Must stay below supervisord's default stopwaitsecs (10 s) plus the cleanup time.
const SHUTDOWN_GRACE_SECS: u64 = 5;

/// Resolves on Ctrl+C or SIGTERM (what supervisord/systemd send).
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    let terminate = async {
        #[cfg(unix)]
        {
            match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
                Ok(mut sig) => {
                    sig.recv().await;
                }
                Err(_) => std::future::pending::<()>().await,
            }
        }
        #[cfg(not(unix))]
        std::future::pending::<()>().await
    };
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("收到退出信号，开始优雅停机");
}
