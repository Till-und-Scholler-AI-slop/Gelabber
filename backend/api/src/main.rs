use std::process::ExitCode;

use tokio::net::TcpListener;
use tracing::{error, info};

use gelabber_api::{AppState, Config, app, without_delay};
use gelabber_shared::telemetry;

#[tokio::main]
async fn main() -> ExitCode {
    // `gelabber-api vapid-keys`: a key pair for Web Push (deploy/README.md).
    if std::env::args().nth(1).as_deref() == Some("vapid-keys") {
        let (private, public) = gelabber_api::push::webpush::Vapid::generate();
        println!("VAPID_PRIVATE_KEY={private}");
        println!("# public key, served at /api/push/key: {public}");
        return ExitCode::SUCCESS;
    }
    if let Err(err) = telemetry::init() {
        error!(error = %err, "gelabber-api failed to start");
        return ExitCode::FAILURE;
    }
    // Give memory freed after a load peak back to the OS (#614).
    if let Err(err) =
        gelabber_shared::memory::release_after_peaks(gelabber_shared::memory::TRIM_INTERVAL)
    {
        tracing::warn!(error = %err, "could not start returning freed memory");
    }
    // Every client and store connection is an open file (GEL-1034).
    if let Err(err) = gelabber_shared::files::raise_limit() {
        tracing::warn!(error = %err, "could not raise the limit of open files");
    }

    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            error!(error = %err, "gelabber-api failed to start");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;
    if config
        .minio
        .as_ref()
        .is_some_and(|minio| minio.delivery == gelabber_api::config::AttachmentDelivery::Proxy)
    {
        info!("attachments go through the API (ATTACHMENT_DELIVERY=proxy)");
    }
    let state = AppState::from_config(&config)?;
    // The operators' console shows the same lines (`GET /api/operator`).
    for warning in state.startup_warnings.iter() {
        tracing::warn!("{}", warning.text);
    }

    // Schema first, traffic second. Compose only starts the API once
    // Postgres is healthy, so a failure here is a real misconfiguration.
    state
        .migrate()
        .await
        .map_err(|err| format!("database migration failed: {err}"))?;
    info!("database migrations applied");

    // Lowered session settings apply to sessions that already exist too.
    let capped = gelabber_api::auth::session::cap_to_settings(
        &state.db,
        state.session_idle,
        state.session_ttl,
    )
    .await
    .map_err(|err| {
        error!(error = ?err, "capping sessions failed");
        format!("capping sessions failed: {}", err.code())
    })?;
    info!(
        sessions = capped,
        "sessions capped to the configured lifetime"
    );

    match state.store.ensure_ready().await {
        Ok(()) => info!("object store ready"),
        Err(err) => tracing::warn!(error = %err, "object store not ready; uploads will retry"),
    }

    gelabber_api::password::warm_up()
        .await
        .map_err(|err| format!("password hasher warm-up failed: {}", err.code()))?;
    gelabber_api::password::spawn_idle_release();
    if gelabber_api::password::FAST_TEST_HASHING {
        tracing::warn!("passwords are hashed at Argon2's minimum cost; a test build only");
    }

    let listener = TcpListener::bind(config.api_addr)
        .await
        .map_err(|err| format!("failed to bind {}: {err}", config.api_addr))?;
    let local_addr = listener.local_addr()?;

    info!(
        addr = %local_addr,
        ready_timeout_ms = config.ready_timeout.as_millis() as u64,
        db_max_connections = config.db_max_connections,
        db_gateway_connections = config.db_gateway_connections,
        "gelabber-api listening"
    );

    // The peer address is the rate-limit key when no proxy wrote
    // `X-Forwarded-For` (`limits::client_ip`).
    let leaving = state.clone();
    axum::serve(
        without_delay(listener),
        app(state).into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown_signal().await;
        // Upgraded sockets are not HTTP connections the server waits for.
        leaving
            .gateway
            .drain(std::time::Duration::from_secs(5))
            .await;
        if let Err(err) = gelabber_api::servers::stats::write_voice_time(&leaving).await {
            tracing::warn!(
                error = err.code(),
                "voice time of the last calls not counted"
            );
        }
    })
    .await?;

    info!("gelabber-api stopped");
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
