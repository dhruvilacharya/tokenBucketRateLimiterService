use deadpool_redis::Pool;
use redis::Script;
use crate::config::AppError;
use crate::models::{AlgorithmType, ClientConfig, RateLimitResult};

pub struct RateLimiter {
    pool: Pool,
    token_bucket_script: Script,
    sliding_window_script: Script,
}

impl RateLimiter {
    pub fn pool(&self) -> &Pool {
        &self.pool
    }

    pub fn new(pool: Pool) -> Self {
        let token_bucket_script = Script::new(include_str!("scripts/token_bucket.lua"));
        let sliding_window_script = Script::new(include_str!("scripts/sliding_window.lua"));
        Self {
            pool,
            token_bucket_script,
            sliding_window_script,
        }
    }

    pub async fn save_config(&self, config: &ClientConfig) -> Result<(), AppError> {
        let mut conn = self.pool.get().await?;
        let key = format!("config:{}", config.client_key);
        let data = serde_json::to_string(config)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        redis::cmd("SET")
            .arg(&key)
            .arg(&data)
            .exec_async(&mut *conn)
            .await?;
        Ok(())
    }

    pub async fn get_config(&self, client_key: &str) -> Result<ClientConfig, AppError> {
        let mut conn = self.pool.get().await?;
        let key = format!("config:{}", client_key);
        let data: Option<String> = redis::cmd("GET")
            .arg(&key)
            .query_async(&mut *conn)
            .await?;
        match data {
            Some(json_str) => serde_json::from_str(&json_str)
                .map_err(|e| AppError::Internal(e.to_string())),
            None => Err(AppError::NotFound(format!("Client '{}' not found", client_key))),
        }
    }

    pub async fn evaluate(&self, config: &ClientConfig) -> Result<RateLimitResult, AppError> {
        let mut conn = self.pool.get().await?;
        let now_ms = chrono::Utc::now().timestamp_millis();

        match config.algorithm {
            AlgorithmType::TokenBucket => {
                let key = format!("ratelimit:{}", config.client_key);
                let refill_rate = config.refill_rate.unwrap_or(1);
                let result: Vec<i64> = self.token_bucket_script
                    .key(&key)
                    .arg(config.limit as i64)
                    .arg(refill_rate as i64)
                    .arg(now_ms)
                    .invoke_async(&mut *conn)
                    .await?;

                let allowed = result.first().copied().unwrap_or(0) == 1;
                let remaining = result.get(1).copied().unwrap_or(0) as u64;
                let reset = now_ms / 1000 + (config.limit as i64 / refill_rate as i64);

                Ok(RateLimitResult { allowed, remaining, reset })
            }
            AlgorithmType::SlidingWindow => {
                let key = format!("ratelimit:{}:window", config.client_key);
                let window_ms = config.window_seconds.unwrap_or(60) as i64 * 1000;
                let result: Vec<i64> = self.sliding_window_script
                    .key(&key)
                    .arg(config.limit as i64)
                    .arg(window_ms)
                    .arg(now_ms)
                    .invoke_async(&mut *conn)
                    .await?;

                let allowed = result.first().copied().unwrap_or(0) == 1;
                let remaining = result.get(1).copied().unwrap_or(0) as u64;
                let reset = now_ms / 1000 + config.window_seconds.unwrap_or(60) as i64;

                Ok(RateLimitResult { allowed, remaining, reset })
            }
        }
    }
}
