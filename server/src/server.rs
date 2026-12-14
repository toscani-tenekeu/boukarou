//! The start of `server/index.ts`: the administrator on first start, LXD and the firewall, interrupted work,
//! the metrics collector, then the HTTP server (with the browser console's websocket).

use std::net::SocketAddr;
use std::time::Duration;

use anyhow::Context as _;
use axum::Router;

use crate::config::{VERSION, config};
use crate::{auth, bootstrap, db, http, instances, lxd, metrics};

/// The panel's router: every request goes through [`http::entry`].
pub fn app() -> Router {
    Router::new().fallback(http::entry)
}

pub async fn run() -> anyhow::Result<()> {
    let c = config();
    db::init();
    bootstrap::ensure_admin(true);

    let ready = async {
        lxd::ensure_runtime().await?;
        lxd::ensure_firewall().await
    };
    if let Err(e) = ready.await {
        eprintln!("LXD is not ready: {e}. Containers will be unavailable until it is.");
    }
    instances::recover_interrupted();
    metrics::start_collector();

    // Expired and idle sessions are cleared every hour.
    tokio::spawn(async {
        let mut every = tokio::time::interval_at(tokio::time::Instant::now() + Duration::from_secs(3600), Duration::from_secs(3600));
        loop {
            every.tick().await;
            auth::cleanup_sessions();
        }
    });

    let listener = tokio::net::TcpListener::bind((c.host.as_str(), c.port))
        .await
        .with_context(|| format!("cannot listen on {}:{}", c.host, c.port))?;
    let port = listener.local_addr().map_or(c.port, |a| a.port());
    println!("Boukarou {VERSION} listening on http://{}:{port} (project {})", c.host, c.project);

    let server = axum::serve(listener, app().into_make_service_with_connect_info::<SocketAddr>());
    tokio::select! {
        r = server => r.context("server stopped")?,
        () = shutdown_signal() => {}
    }
    // As the TypeScript did: stop at once, open consoles included.
    std::process::exit(0)
}

async fn shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut int), Ok(mut term)) = (signal(SignalKind::interrupt()), signal(SignalKind::terminate())) else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = int.recv() => {}
        _ = term.recv() => {}
    }
}
