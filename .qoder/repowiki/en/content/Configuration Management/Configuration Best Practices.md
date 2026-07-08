# Configuration Best Practices

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [Cargo.toml](file://Cargo.toml)
</cite>

## Table of Contents
1. Introduction
2. Project Structure
3. Core Components
4. Architecture Overview
5. Detailed Component Analysis
6. Dependency Analysis
7. Performance Considerations
8. Troubleshooting Guide
9. Conclusion
10. Appendices

## Introduction
This guide provides best practices for configuring and operating a distributed rate limiter that supports per-client policies, multiple algorithms (Token Bucket and Sliding Window), and operational features such as configuration persistence, evaluation, health checks, and lightweight monitoring. It focuses on practical patterns for common scenarios (per-user limits, API tiers, geographic restrictions, time-based policies), algorithm selection guidance, performance optimization (memory usage and Redis key naming), security considerations for configuration management, monitoring and alerting strategies, scalability patterns for large deployments, and migration strategies with backward compatibility.

## Project Structure
The application is an Axum service backed by Redis for stateful rate limiting and statistics. Key modules:
- main.rs: Application bootstrap, routing, and dependency wiring
- config.rs: Environment-driven configuration and error mapping
- models.rs: Data structures for client configuration, evaluation parameters, results, and stats
- handlers.rs: HTTP endpoints for configuration, evaluation, health, stats, and dashboard
- rate_limit.rs: RateLimiter abstraction over Redis Lua scripts and configuration storage
- stats.rs: Fire-and-forget metrics recording and retrieval via SCAN
- scripts/*.lua: Atomic Redis Lua implementations for Token Bucket and Sliding Window
- Cargo.toml: Dependencies including Redis client, connection pooling, and tracing

```mermaid
graph TB
subgraph "Service"
A["main.rs"] --> B["handlers.rs"]
A --> C["rate_limit.rs"]
A --> D["stats.rs"]
A --> E["config.rs"]
A --> F["models.rs"]
end
subgraph "Redis"
R1["ratelimit:* keys"]
R2["config:* keys"]
R3["stats:* keys"]
end
C --> R1
C --> R2
D --> R3
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [models.rs:1-39](file://src/models.rs#L1-L39)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- RateLimiter: Encapsulates Redis pool access, loads Lua scripts, persists/retrieves client configs, and evaluates requests using the configured algorithm.
- ClientConfig: Defines per-client policy fields including algorithm choice, limit, window_seconds (for sliding window), and refill_rate (for token bucket).
- Handlers: Provide endpoints to configure clients, evaluate requests, retrieve stats, and serve a dashboard.
- StatsCollector: Records request/denied counts per client in Redis with TTL and exposes aggregated stats via SCAN.
- Lua Scripts: Implement atomic rate limiting logic directly in Redis for correctness and performance.

Key responsibilities:
- Configuration validation at ingestion time
- Deterministic key naming for isolation and TTL control
- Algorithm-specific evaluation returning allowed/remaining/reset
- Non-blocking stats collection

**Section sources**
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Architecture Overview
The service exposes REST endpoints to manage client configurations and evaluate rate limits. Evaluation uses Redis-backed Lua scripts to ensure atomicity. Stats are recorded asynchronously and can be queried via SCAN.

```mermaid
sequenceDiagram
participant Client as "Client App"
participant API as "Axum Router"
participant Handler as "handlers.rs"
participant RL as "RateLimiter"
participant Redis as "Redis"
participant Stats as "StatsCollector"
Client->>API : POST /admin/config {client_key, algorithm, limit, ...}
API->>Handler : configure_client(config)
Handler->>RL : save_config(config)
RL->>Redis : SET config : {client_key} JSON
Handler-->>Client : 200 OK
Client->>API : GET /evaluate?client_key=...
API->>Handler : evaluate(params)
Handler->>RL : get_config(client_key)
RL->>Redis : GET config : {client_key}
Redis-->>RL : JSON
Handler->>RL : evaluate(config)
alt TokenBucket
RL->>Redis : EVAL token_bucket.lua KEYS[1] ARGV[...]
else SlidingWindow
RL->>Redis : EVAL sliding_window.lua KEYS[1] ARGV[...]
end
RL-->>Handler : {allowed, remaining, reset}
Handler->>Stats : record(client_key, allowed)
Stats->>Redis : HINCRBY stats : {client_key} ...
Handler-->>Client : 200 or 429 + headers
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-69](file://src/handlers.rs#L13-L69)
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Configuration Model and Validation
- ClientConfig includes:
  - client_key: unique identifier used for key scoping
  - algorithm: TokenBucket or SlidingWindow
  - limit: maximum burst/window capacity
  - window_seconds: required for SlidingWindow
  - refill_rate: required for TokenBucket
- Validation rules enforced in handler:
  - limit must be greater than zero
  - For TokenBucket, refill_rate must be present and greater than zero
  - For SlidingWindow, window_seconds must be present and greater than zero

Best practice recommendations:
- Always validate before persisting configuration to avoid invalid states
- Use snake_case serialization for consistent key names across services
- Enforce minimums and maximums for limit, window_seconds, and refill_rate based on expected traffic profiles

**Section sources**
- [models.rs:10-19](file://src/models.rs#L10-L19)
- [handlers.rs:17-36](file://src/handlers.rs#L17-L36)

### Rate Limiting Algorithms and Selection Guidelines
- Token Bucket:
  - Suitable for bursty traffic with smooth long-term throughput
  - Controlled by limit (burst capacity) and refill_rate (tokens per second)
  - Uses a hash with tokens and last_refill_ts; capped at limit; fixed idle TTL
- Sliding Window:
  - Suitable for strict windowed quotas (e.g., N requests per W seconds)
  - Uses a sorted set with timestamps as scores; TTL equals window duration
  - Provides precise window enforcement without overshoot

Algorithm selection guidelines:
- Choose Token Bucket when you need to allow short bursts while maintaining average throughput constraints
- Choose Sliding Window when you need hard caps within fixed windows (e.g., billing windows, compliance quotas)
- Prefer Sliding Window for predictable per-window accounting; prefer Token Bucket for smoother throttling under variable load

**Section sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Key Naming Conventions and Memory Management
Observed conventions:
- Config keys: config:{client_key}
- Rate limit keys:
  - Token Bucket: ratelimit:{client_key}
  - Sliding Window: ratelimit:{client_key}:window
- Stats keys: stats:{client_key}

Recommendations:
- Prefix namespaces clearly to separate concerns (config, rate limit, stats)
- Include environment or region suffixes for multi-region deployments (e.g., ratelimit:us-east:{client_key})
- Use hierarchical separators consistently to enable efficient scanning and TTL management
- Set appropriate TTLs:
  - Token Bucket: fixed idle TTL to reclaim memory for inactive clients
  - Sliding Window: TTL equal to window size to auto-expire entries
  - Stats: short TTL (e.g., one hour) to bound memory growth

Memory considerations:
- Token Bucket stores two fields per client; low overhead
- Sliding Window stores one entry per request; monitor cardinality and window size
- Avoid overly small windows with high limits as they increase sorted set cardinality
- Periodically review and prune stale keys if needed

**Section sources**
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [token_bucket.lua:41-42](file://src/scripts/token_bucket.lua#L41-L42)
- [sliding_window.lua:32-33](file://src/scripts/sliding_window.lua#L32-L33)

### Per-User Rate Limits
- Use client_key to scope all keys per user or API consumer
- Persist per-user policies via admin endpoint and read during evaluation
- Ensure uniqueness and immutability of client_key; rotate only through migration procedures

Operational tips:
- Maintain a canonical source of truth for client_key assignment
- Group users into logical segments (tiers, regions) by appending tags to client_key for analytics

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)

### API Tier Management
- Define tier templates (e.g., free, pro, enterprise) with distinct limits and algorithms
- Map each client_key to a template and store resolved ClientConfig
- Allow overrides at the client level while preserving defaults

Implementation pattern:
- Store base tier config and per-client overrides
- On evaluation, merge defaults with overrides to produce final ClientConfig

**Section sources**
- [models.rs:10-19](file://src/models.rs#L10-L19)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)

### Geographic-Based Restrictions
- Extend client_key to include region codes (e.g., client_key:region)
- Configure different limits or algorithms per region
- Use SCAN patterns scoped to region prefixes for regional dashboards

**Section sources**
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)

### Time-Based Policies
- Use Sliding Window for strict time windows (e.g., daily quotas)
- Use Token Bucket for sustained throughput with burst allowances
- Adjust window_seconds and refill_rate to match business SLAs

**Section sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)

### Security Considerations for Configuration Management
- Access control:
  - Restrict /admin/config to authenticated and authorized callers
  - Validate inputs strictly; reject invalid combinations
- Input validation:
  - Enforce positive integers for limit, window_seconds, refill_rate
  - Reject unknown fields or unsupported algorithms
- Secrets and credentials:
  - Load Redis URL from environment variables
  - Avoid logging sensitive values
- Error handling:
  - Return generic messages to clients; log detailed errors internally

**Section sources**
- [handlers.rs:17-36](file://src/handlers.rs#L17-L36)
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [config.rs:26-56](file://src/config.rs#L26-L56)

### Monitoring and Alerting Strategies
- Metrics collected:
  - Per-client requests and denied counts stored in stats:{client_key}
- Exposure:
  - /stats endpoint returns aggregated stats
- Alerting ideas:
  - High denial ratio per client or globally
  - Sudden spikes in requests or denials
  - Health check failures indicating Redis connectivity issues
- Dashboard:
  - Serve a simple dashboard page for quick inspection

Operational tips:
- Use SCAN-based retrieval to avoid blocking on large datasets
- Set reasonable TTLs on stats to prevent unbounded growth
- Integrate with external observability systems (tracing enabled)

**Section sources**
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [handlers.rs:82-91](file://src/handlers.rs#L82-L91)
- [main.rs:22-29](file://src/main.rs#L22-L29)

### Scalability Patterns for Large-Scale Deployments
- Horizontal scaling:
  - Multiple instances share the same Redis backend; no local state
- Connection pooling:
  - Use deadpool-redis for efficient connection reuse
- Script execution:
  - Keep logic in Redis Lua scripts to minimize network round-trips and ensure atomicity
- Key design:
  - Partition by client_key and region to distribute load
- Backpressure:
  - Tune Redis pool size and timeouts according to instance count and latency targets

**Section sources**
- [main.rs:31-39](file://src/main.rs#L31-L39)
- [rate_limit.rs:1-25](file://src/rate_limit.rs#L1-L25)
- [Cargo.toml:9-10](file://Cargo.toml#L9-L10)

### Migration Strategies and Backward Compatibility
- Versioned configuration:
  - Add a version field to ClientConfig and support multiple versions during transition
- Defaulting:
  - Provide sensible defaults for optional fields (window_seconds, refill_rate)
- Rollout:
  - Gradually migrate clients to new algorithms or limits
  - Keep old keys active until migration completes
- Deprecation:
  - Log warnings for deprecated fields; enforce removal after grace period

**Section sources**
- [models.rs:10-19](file://src/models.rs#L10-L19)
- [handlers.rs:17-36](file://src/handlers.rs#L17-L36)

## Dependency Analysis
External dependencies and their roles:
- axum: HTTP server and routing
- tokio: async runtime
- redis and deadpool-redis: Redis client and connection pool
- serde/serde_json: serialization for configuration and responses
- chrono: timestamp utilities
- dotenvy: environment loading
- tracing/tracing-subscriber: structured logging
- thiserror: error types

```mermaid
graph LR
Main["main.rs"] --> Axum["axum"]
Main --> Tokio["tokio"]
Main --> RedisPool["deadpool-redis"]
Main --> Redis["redis"]
Main --> Serde["serde/serde_json"]
Main --> Chrono["chrono"]
Main --> Dotenv["dotenvy"]
Main --> Tracing["tracing"]
Main --> ThisError["thiserror"]
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [main.rs:1-67](file://src/main.rs#L1-L67)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Performance Considerations
- Prefer Lua scripts for atomic operations to reduce contention and network overhead
- Use appropriate TTLs:
  - Token Bucket: fixed idle TTL to reclaim memory
  - Sliding Window: TTL equals window size
- Avoid excessive cardinality:
  - For Sliding Window, keep window durations reasonable and limits aligned with expected traffic
- Tune Redis pool size and timeouts based on concurrency and latency requirements
- Monitor memory usage and eviction policies; consider maxmemory and eviction strategies on Redis

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and resolutions:
- Redis connectivity errors:
  - Check REDIS_URL and network reachability
  - Inspect health endpoint and logs
- Invalid configuration:
  - Ensure limit > 0 and algorithm-specific fields are provided and > 0
- High memory usage:
  - Review key TTLs and cardinality; adjust window sizes or limits
- Slow evaluation:
  - Verify Lua script execution times; ensure Redis is not overloaded
- Missing stats:
  - Confirm fire-and-forget recording does not block critical paths; inspect SCAN queries

Operational checks:
- Use /health to verify Redis connectivity
- Use /stats to confirm metrics collection
- Enable tracing for detailed request flows

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)

## Conclusion
By following these best practices—clear key naming, robust validation, appropriate algorithm selection, secure configuration management, comprehensive monitoring, and scalable design—you can operate a reliable and performant rate limiting system. The provided patterns support per-user limits, API tiers, geographic restrictions, and time-based policies, while ensuring maintainability and forward compatibility.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### API Endpoints Summary
- POST /admin/config: Create or update client configuration
- GET /evaluate?client_key=...: Evaluate rate limit and receive headers
- GET /health: Service health and instance info
- GET /stats: Aggregated per-client stats
- GET /dashboard: Simple dashboard page

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-91](file://src/handlers.rs#L13-L91)

### Example Configuration Scenarios
- Per-user limits:
  - Set client_key per user; choose algorithm based on use case
- API tiers:
  - Define tier templates and map clients to tiers; override as needed
- Geographic restrictions:
  - Include region in client_key; configure per-region policies
- Time-based policies:
  - Use Sliding Window for strict windows; Token Bucket for smoothed throughput

**Section sources**
- [models.rs:10-19](file://src/models.rs#L10-L19)
- [handlers.rs:17-36](file://src/handlers.rs#L17-L36)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)