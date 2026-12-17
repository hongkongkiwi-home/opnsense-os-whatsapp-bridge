//! Entry point: config, bot lifecycle, HTTP API server, graceful shutdown.

mod api;
mod config;
mod events;
mod fsutil;
mod httpclient;
mod mcp;
mod mcp_auth;
#[cfg(test)]
mod router_tests;
mod state;
mod webhook;
mod webui;

use state::AppState;
use std::sync::Arc;

fn main() {
    let cfg = match config::Config::from_env() {
        Ok(cfg) => cfg,
        Err(e) => {
            eprintln!("FATAL: {e}");
            std::process::exit(2);
        }
    };
    let level = cfg.log_level.parse().unwrap_or(log::LevelFilter::Info);
    env_logger::Builder::new()
        .filter_level(level)
        .filter_module("hyper", log::LevelFilter::Warn)
        .filter_module("reqwest", log::LevelFilter::Warn)
        .format_timestamp_secs()
        .init();
    // ring TLS provider for both the transport and our reqwest-based HttpClient.
    // Intentional (AGENTS.md): the transport crate installs ring itself.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    log::info!("whatsappbridge-daemon {} starting", state::DAEMON_VERSION);

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    if let Err(e) = runtime.block_on(run(cfg)) {
        log::error!("fatal: {e}");
        std::process::exit(1);
    }
    log::info!("whatsappbridge-daemon stopped");
}

async fn run(cfg: config::Config) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(&cfg.data_dir)?;
    // The data dir holds the session store and token; keep it owner-only even
    // when the daemon is started outside rc.d (which already sets umask 077).
    fsutil::harden_dir(&cfg.data_dir);
    let token = cfg.resolve_token()?;
    let state = Arc::new(AppState::new(cfg.clone(), token));
    if cfg.mcp_enabled {
        let store = state.mcp_store();
        log::info!(
            "mcp endpoint enabled at POST /mcp (agent tokens: {}, oauth authorize: {}/oauth/authorize)",
            store.agents_path().display(),
            cfg.mcp_base_url
                .clone()
                .unwrap_or_else(|| "http://<listen host>:9510".into())
        );
    }
    webhook::init(state.clone());

    if let Err(e) = start_bot(state.clone(), false).await {
        log::error!("initial bot start failed: {e} (use POST /api/v1/pair/restart to retry)");
        state.set_pair_error(format!("startup: {e}"));
    }

    let app = api::router(state.clone());
    let listener = tokio::net::TcpListener::bind(cfg.listen).await?;
    log::info!("http api listening on {}", cfg.listen);

    // Shutdown signalling: a watch channel latches the request so neither the
    // signal task nor the two waiters below can miss the notification.
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    {
        let st = state.clone();
        let tx = shutdown_tx.clone();
        tokio::spawn(async move {
            wait_for_stop_signal().await;
            log::info!("shutdown signal received");
            // Latch first so the HTTP server starts draining immediately,
            // then take the bot down (bounded) while clients finish.
            let _ = tx.send(true);
            stop_current_bot(&st).await;
        });
    }
    let wait_for_shutdown = |mut rx: tokio::sync::watch::Receiver<bool>| async move {
        while !*rx.borrow_and_update() {
            if rx.changed().await.is_err() {
                break;
            }
        }
    };

    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(wait_for_shutdown(shutdown_rx.clone()));

    // Run for the lifetime of the daemon. Only after a shutdown request does
    // the drain get bounded: open SSE connections never finish on their own.
    let drain_rx = shutdown_rx.clone();
    tokio::select! {
        result = server => {
            match result {
                Ok(()) => log::info!("http api stopped"),
                Err(e) => log::error!("http api failed: {e}"),
            }
        }
        _ = async {
            wait_for_shutdown(drain_rx).await;
            tokio::time::sleep(std::time::Duration::from_secs(8)).await;
        } => {
            log::info!("graceful window elapsed; exiting for open SSE clients");
        }
    }
    // Whatever ended the server, do not leave a live WhatsApp session behind.
    let _ = shutdown_tx.send(true);
    stop_current_bot(&state).await;
    Ok(())
}

/// Builds and spawns the WhatsApp bot, replacing any running instance.
/// When `wipe_session` is set, the local session store is deleted first
/// (used by logout so the next pairing starts clean).
async fn start_bot(state: Arc<AppState>, wipe_session: bool) -> Result<(), String> {
    let _guard = state.restart_lock.lock().await;
    stop_current_bot(&state).await;
    if wipe_session {
        for suffix in ["", "-wal", "-shm"] {
            let mut p = state.cfg.db_path().as_os_str().to_owned();
            p.push(suffix);
            let _ = std::fs::remove_file(std::path::PathBuf::from(p));
        }
        log::info!("session store wiped");
    }
    state.clear_pairing();
    state.set_connected(false);
    state.note_restart();
    state.note_bot_generation();

    let db_path = state.cfg.db_path().display().to_string();
    let backend = whatsapp_rust::store::SqliteStore::open(&db_path)
        .await
        .map_err(|e| format!("open session store: {e}"))?;
    // sqlite creates the store (and its -wal/-shm siblings) with the process
    // umask; the session credentials must not be world-readable.
    for suffix in ["", "-wal", "-shm"] {
        let mut p = state.cfg.db_path().as_os_str().to_owned();
        p.push(suffix);
        fsutil::harden(std::path::Path::new(&p));
    }
    let handler_state = state.clone();
    let mut builder = whatsapp_rust::bot::Bot::builder()
        .with_backend(backend)
        .with_transport_factory(whatsapp_rust::transport::TokioWebSocketTransportFactory::new())
        .with_http_client(
            httpclient::ReqwestHttpClient::new().map_err(|e| format!("http client: {e}"))?,
        )
        .with_runtime(whatsapp_rust::TokioRuntime)
        .with_push_name(state.cfg.device_name.clone())
        .on_event(move |event, client| {
            let st = handler_state.clone();
            async move { events::handle_event(&st, &client, &event).await }
        });
    if state.cfg.skip_history_sync {
        builder = builder.skip_history_sync();
    }
    let bot = builder
        .build()
        .await
        .map_err(|e| format!("build bot: {e}"))?;
    let client = bot.client();
    let logged_in = client.is_logged_in();
    if let Some(pn) = client.pn() {
        state.set_phone(Some(pn.to_string()));
    }
    let handle = bot.spawn();
    *state.bot_handle.lock().await = Some(handle);
    log::info!("bot spawned (logged_in={logged_in}, store={db_path})");
    Ok(())
}

async fn stop_current_bot(state: &Arc<AppState>) {
    let handle = state.bot_handle.lock().await.take();
    if let Some(handle) = handle {
        let client = handle.client();
        if client.is_logged_in() {
            // Best-effort presence cleanup so the phone does not show this
            // device as online while the daemon is stopped or restarting.
            if tokio::time::timeout(
                std::time::Duration::from_secs(5),
                client.presence().set_unavailable(),
            )
            .await
            .is_err()
            {
                log::debug!("presence set_unavailable timed out");
            }
        }
        log::info!("stopping previous bot instance");
        // Bound the shutdown: a wedged socket must not stall service stop
        // (rc.d waits on the child pid before respawning).
        if tokio::time::timeout(std::time::Duration::from_secs(10), handle.shutdown())
            .await
            .is_err()
        {
            log::warn!("bot shutdown timed out; abandoning instance");
        }
    }
}

async fn wait_for_stop_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
