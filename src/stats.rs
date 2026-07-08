use deadpool_redis::Pool;
use tracing::warn;
use crate::config::AppError;
use crate::models::ClientStats;

pub struct StatsCollector {
    pool: Pool,
}

impl StatsCollector {
    pub fn new(pool: Pool) -> Self {
        Self { pool }
    }

    /// Fire-and-forget: records request/deny counts in Redis without blocking the caller.
    pub fn record(&self, client_key: &str, allowed: bool) {
        let pool = self.pool.clone();
        let key = format!("stats:{}", client_key);
        let denied = !allowed;

        tokio::spawn(async move {
            match pool.get().await {
                Ok(mut conn) => {
                    let conn_ref = &mut *conn;
                    let result: Result<(), redis::RedisError> = async {
                        redis::cmd("HINCRBY")
                            .arg(&key)
                            .arg("requests")
                            .arg(1)
                            .exec_async(conn_ref)
                            .await?;
                        if denied {
                            redis::cmd("HINCRBY")
                                .arg(&key)
                                .arg("denied")
                                .arg(1)
                                .exec_async(conn_ref)
                                .await?;
                        }
                        redis::cmd("EXPIRE")
                            .arg(&key)
                            .arg(3600)
                            .exec_async(conn_ref)
                            .await?;
                        Ok(())
                    }
                    .await;

                    if let Err(e) = result {
                        warn!("Stats: failed to record for {}: {}", key, e);
                    }
                }
                Err(e) => {
                    warn!("Stats: failed to get Redis connection: {}", e);
                }
            }
        });
    }

    /// Reads all stats:{client_key} hashes from Redis using SCAN (non-blocking).
    pub async fn get_all_stats(&self) -> Result<Vec<ClientStats>, AppError> {
        let mut conn = self.pool.get().await?;

        let mut stats: Vec<ClientStats> = Vec::new();
        let mut cursor: u64 = 0;

        loop {
            let (next_cursor, keys): (u64, Vec<String>) = redis::cmd("SCAN")
                .arg(cursor)
                .arg("MATCH")
                .arg("stats:*")
                .arg("COUNT")
                .arg(100)
                .query_async(&mut *conn)
                .await?;

            for key in &keys {
                let result: std::collections::HashMap<String, String> = redis::cmd("HGETALL")
                    .arg(key)
                    .query_async(&mut *conn)
                    .await?;

                let client_key = key.strip_prefix("stats:").unwrap_or(key).to_string();
                let requests: u64 = result
                    .get("requests")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let denied: u64 = result
                    .get("denied")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);

                stats.push(ClientStats {
                    client_key,
                    requests,
                    denied,
                });
            }

            cursor = next_cursor;
            if cursor == 0 {
                break;
            }
        }

        Ok(stats)
    }
}
