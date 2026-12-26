use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context, Result};
use hhzx_blog_api::{
    config::Config,
    controller::{article_controller, settings_controller},
    database,
    router::build_router,
    services::{inbound_mail, index_check, jobs, mail, offsite_backup, outbound_mail},
    state::AppState,
};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("hhzx_blog_api=info,tower_http=info")),
        )
        .try_init();

    let config = Config::from_env()?;
    let bind_addr = config.bind_addr()?;
    let database_url = config.database_url.clone();
    let db = database::connect(&database_url).await?;
    database::bootstrap(&db, &database_url).await?;
    settings_controller::ensure_default_settings(&db).await?;
    tokio::fs::create_dir_all(&config.upload_dir)
        .await
        .with_context(|| format!("无法创建上传目录 {}", config.upload_dir.display()))?;

    let tls_cert_path = config.tls_cert_path.clone();
    let tls_key_path = config.tls_key_path.clone();
    let state = AppState::new(db, config);
    let inbound_state = state.clone();
    tokio::spawn(async move {
        inbound_mail::run_supervised(inbound_state).await;
    });
    let jobs_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(15));
        loop {
            interval.tick().await;
            if let Err(error) = jobs::process_due_jobs(&jobs_state, 20).await {
                tracing::warn!(error = ?error, "notification job worker sweep failed");
            }
        }
    });
    // Keep slow SMTP delivery on its own task so it cannot head-of-line block notifications or
    // content-sync jobs.
    let mail_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(15));
        loop {
            interval.tick().await;
            if let Err(error) = mail::retry_due_emails(&mail_state, 20).await {
                tracing::warn!(error = ?error, "outbox e-mail worker sweep failed");
            }
            if let Err(error) = outbound_mail::retry_due_sent(&mail_state, 20).await {
                tracing::warn!(error = ?error, "user mail delivery worker sweep failed");
            }
        }
    });
    let index_state = state.clone();
    tokio::spawn(async move {
        if index_state.config.index_check_interval_hours == 0 {
            return;
        }
        let mut interval = tokio::time::interval(Duration::from_secs(3600));
        loop {
            interval.tick().await;
            match index_check::batch_check_published(
                &index_state,
                index_state.config.index_check_interval_hours as i64,
                index_state.config.index_check_batch_size as usize,
            )
            .await
            {
                Ok(count) if count > 0 => {
                    tracing::info!(count, "batch index status re-check completed")
                }
                Ok(_) => {}
                Err(error) => tracing::warn!(error = ?error, "batch index status re-check failed"),
            }
        }
    });
    let backup_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(300));
        loop {
            interval.tick().await;
            match offsite_backup::run_if_due(&backup_state).await {
                Ok(Some(result)) => {
                    tracing::info!(url = %result.url, bytes = result.bytes, "offsite backup uploaded")
                }
                Ok(None) => {}
                Err(error) => tracing::warn!(error = ?error, "offsite backup failed"),
            }
        }
    });
    let scheduler_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(30));
        loop {
            interval.tick().await;
            match article_controller::publish_due_articles(&scheduler_state).await {
                Ok(count) if count > 0 => tracing::info!(count, "published scheduled articles"),
                Ok(_) => {}
                Err(error) => tracing::warn!(error = ?error, "scheduled publish sweep failed"),
            }
        }
    });
    let app = build_router(state);

    match (tls_cert_path, tls_key_path) {
        (Some(cert_path), Some(key_path)) => {
            let tls_config =
                axum_server::tls_rustls::RustlsConfig::from_pem_file(&cert_path, &key_path)
                    .await
                    .with_context(|| "读取 TLS 证书或私钥失败")?;
            tracing::info!("HTTPS server listening on https://{bind_addr}");
            axum_server::bind_rustls(bind_addr, tls_config)
                .serve(app.into_make_service_with_connect_info::<SocketAddr>())
                .await?;
        }
        _ => {
            let listener = TcpListener::bind(bind_addr)
                .await
                .with_context(|| format!("无法监听 {bind_addr}"))?;
            tracing::info!("HTTP server listening on http://{bind_addr}");
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(shutdown_signal())
            .await?;
        }
    }
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutdown signal received");
}
