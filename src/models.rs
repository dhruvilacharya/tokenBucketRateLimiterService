use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlgorithmType {
    TokenBucket,
    SlidingWindow,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientConfig {
    pub client_key: String,
    pub algorithm: AlgorithmType,
    pub limit: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_seconds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refill_rate: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EvaluateParams {
    pub client_key: String,
}

#[derive(Debug, Clone)]
pub struct RateLimitResult {
    pub allowed: bool,
    pub remaining: u64,
    pub reset: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientStats {
    pub client_key: String,
    pub requests: u64,
    pub denied: u64,
}
