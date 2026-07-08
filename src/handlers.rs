use axum::{
    extract::{Query, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{Html, IntoResponse},
    Json,
};
use std::sync::Arc;

use crate::config::AppError;
use crate::models::{ClientConfig, ClientStats, EvaluateParams};
use crate::AppState;

pub async fn configure_client(
    State(state): State<Arc<AppState>>,
    Json(config): Json<ClientConfig>,
) -> Result<impl IntoResponse, AppError> {
    // Validate
    if config.limit == 0 {
        return Err(AppError::Validation("limit must be > 0".to_string()));
    }
    match config.algorithm {
        crate::models::AlgorithmType::TokenBucket => {
            if config.refill_rate.is_none() || config.refill_rate == Some(0) {
                return Err(AppError::Validation(
                    "refill_rate is required and must be > 0 for token_bucket".to_string(),
                ));
            }
        }
        crate::models::AlgorithmType::SlidingWindow => {
            if config.window_seconds.is_none() || config.window_seconds == Some(0) {
                return Err(AppError::Validation(
                    "window_seconds is required and must be > 0 for sliding_window".to_string(),
                ));
            }
        }
    }

    state.limiter.save_config(&config).await?;
    Ok((StatusCode::OK, Json(serde_json::json!({"status": "ok"}))))
}

pub async fn evaluate(
    State(state): State<Arc<AppState>>,
    Query(params): Query<EvaluateParams>,
) -> Result<impl IntoResponse, AppError> {
    let config = state.limiter.get_config(&params.client_key).await?;
    let result = state.limiter.evaluate(&config).await?;

    state.stats.record(&params.client_key, result.allowed);

    let mut headers = HeaderMap::new();
    headers.insert("X-RateLimit-Limit", HeaderValue::from(config.limit));
    headers.insert(
        "X-RateLimit-Remaining",
        HeaderValue::from(result.remaining as u32),
    );
    headers.insert(
        "X-RateLimit-Reset",
        HeaderValue::from_str(&result.reset.to_string()).unwrap(),
    );

    let status = if result.allowed {
        StatusCode::OK
    } else {
        StatusCode::TOO_MANY_REQUESTS
    };

    Ok((status, headers))
}

pub async fn health_check(
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, AppError> {
    let mut conn = state.limiter.pool().get().await?;
    let _: String = redis::cmd("PING").query_async(&mut *conn).await?;
    Ok(Json(serde_json::json!({
        "status": "ok",
        "instance_id": state.instance_id,
    })))
}

pub async fn get_stats(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<ClientStats>>, AppError> {
    let stats = state.stats.get_all_stats().await?;
    Ok(Json(stats))
}

pub async fn dashboard() -> impl IntoResponse {
    Html(include_str!("dashboard.html"))
}
