//! OpenSandbox — Rust reimplementation of Alibaba OpenSandbox.
//!
//! A secure, fast sandbox runtime for AI agents. Provides REST API
//! for sandbox lifecycle management, command execution, file operations,
//! and code interpretation.

mod api;
mod config;
mod error;
mod interpreter;
mod metrics;
mod sandbox;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tracing_subscriber::EnvFilter;

use crate::config::Config;
use crate::sandbox::manager::SandboxManager;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Load configuration
    let config = Config::load_from_env()?;

    // Initialize logging
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(&config.server.log_level));

    match config.server.log_format.as_str() {
        "json" => {
            tracing_subscriber::fmt()
                .with_env_filter(env_filter)
                .json()
                .init();
        }
        _ => {
            tracing_subscriber::fmt()
                .with_env_filter(env_filter)
                .init();
        }
    }

    tracing::info!(
        "OpenSandbox v{} starting",
        env!("CARGO_PKG_VERSION")
    );

    // Create sandbox manager
    let manager = Arc::new(SandboxManager::new(config.clone())?);

    // Start the expiration cleanup task
    let cleanup_manager = manager.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(30));
        loop {
            interval.tick().await;
            let expired = cleanup_manager.cleanup_expired().await;
            if !expired.is_empty() {
                tracing::info!("Cleaned up {} expired sandboxes", expired.len());
            }
        }
    });

    // Build the router
    let app = api::build_router(manager);

    // Start the server
    let addr = SocketAddr::new(
        config.server.host.parse().unwrap_or([0, 0, 0, 0].into()),
        config.server.port,
    );

    tracing::info!("Listening on {}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
