use std::process::ExitCode;

use tokio::net::TcpListener;
use tracing::{error, info};

use gelabber_media::{AppState, Config, app, without_delay};
use gelabber_shared::telemetry;

#[tokio::main]
async fn main() -> ExitCode {
    if let Err(err) = telemetry::init() {
        error!(error = %err, "gelabber-media failed to start");
        return ExitCode::FAILURE;
    }
    // Give memory freed after a load peak back to the OS (#614).
    if let Err(err) =
        gelabber_shared::memory::release_after_peaks(gelabber_shared::memory::TRIM_INTERVAL)
    {
        tracing::warn!(error = %err, "could not start returning freed memory");
    }

    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            error!(error = %err, "gelabber-media failed to start");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let config = Config::from_env()?;
    let state = AppState::from_config(&config).await?;

    let listener = TcpListener::bind(config.media_addr)
        .await
        .map_err(|err| format!("failed to bind {}: {err}", config.media_addr))?;
    let local_addr = listener.local_addr()?;

    // A partly forwarded range fails ICE only for the channels on the
    // unforwarded workers, so the expected range is stated at startup.
    let udp_ports = match config.ice_ports() {
        Some(ports) if ports.start() == ports.end() => ports.start().to_string(),
        Some(ports) => format!("{}-{}", ports.start(), ports.end()),
        None => "ephemeral 20000-30000".to_owned(),
    };
    info!(
        addr = %local_addr,
        ice_bind = %config.ice_bind,
        workers = config.workers,
        udp_ports = %udp_ports,
        "gelabber-media listening; publish and forward every UDP port listed"
    );

    let engine = state.sfu.clone();
    // The peer address keys the pending-socket cap when no proxy wrote
    // `X-Forwarded-For` (`ws::client_key`).
    axum::serve(
        without_delay(listener),
        app(state.clone()).into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown_signal().await;
        // Stop native forwarding and close signaling before Axum waits for
        // WebSocket connections, otherwise active calls prevent shutdown.
        engine.shutdown().await;
    })
    .await?;

    state.sfu.shutdown().await;
    info!("gelabber-media stopped");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            error!(error = %err, "failed to install Ctrl+C handler");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sigterm) => {
                sigterm.recv().await;
            }
            Err(err) => {
                error!(error = %err, "failed to install SIGTERM handler");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }

    info!("shutdown signal received, draining connections");
}
