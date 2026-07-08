mod config;
mod handlers;
mod models;
mod rate_limit;
mod stats;

use std::sync::Arc;
use axum::{routing::{get, post}, Router};

use crate::config::AppConfig;
use crate::rate_limit::RateLimiter;
use crate::stats::StatsCollector;

pub struct AppState {
    pub limiter: Arc<RateLimiter>,
    pub stats: Arc<StatsCollector>,
    pub instance_id: String,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let config = AppConfig::from_env();
    tracing::info!(
        "Starting rate limiter on {} (instance: {})",
        config.server_addr,
        config.instance_id
    );

    let redis_cfg = deadpool_redis::Config::from_url(&config.redis_url);
    let pool = redis_cfg
        .create_pool(Some(deadpool_redis::Runtime::Tokio1))
        .expect("Failed to create Redis pool");

    let limiter = Arc::new(RateLimiter::new(pool.clone()));
    let stats = Arc::new(StatsCollector::new(pool));
    let instance_id = config.instance_id.clone();
    let app_state = Arc::new(AppState { limiter, stats, instance_id });

    let app = Router::new()
        .route("/admin/config", post(handlers::configure_client))
        .route("/evaluate", get(handlers::evaluate))
        .route("/health", get(handlers::health_check))
        .route("/stats", get(handlers::get_stats))
        .route("/dashboard", get(handlers::dashboard))
        .with_state(app_state);

    let listener = tokio::net::TcpListener::bind(&config.server_addr)
        .await
        .expect("Failed to bind address");

    tracing::info!("Listening on {}", config.server_addr);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("Server error");
}

async fn shutdown_signal() {
    tokio::signal::ctrl_c()
        .await
        .expect("Failed to install CTRL+C handler");
    tracing::info!("Shutting down gracefully...");
}
