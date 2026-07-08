# Key Features

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [stats.rs](file://src/stats.rs)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [dashboard.html](file://src/dashboard.html)
- [Cargo.toml](file://Cargo.toml)
- [load_test.js](file://load_test.js)
</cite>

## Table of Contents
1. [Introduction](#introduction)
2. [Project Structure](#project-structure)
3. [Core Components](#core-components)
4. [Architecture Overview](#architecture-overview)
5. [Detailed Component Analysis](#detailed-component-analysis)
6. [Dependency Analysis](#dependency-analysis)
7. [Performance Considerations](#performance-considerations)
8. [Troubleshooting Guide](#troubleshooting-guide)
9. [Conclusion](#conclusion)
10. [Appendices](#appendices)

## Introduction
This document highlights the key features of a distributed rate limiting service built with Rust and Axum, backed by Redis for shared state. It explains dual algorithm support (Token Bucket and Sliding Window), dynamic client configuration without restarts, real-time monitoring dashboard, and distributed state management through Redis. It also documents the RESTful API design with standard rate limit headers, health check endpoints for service discovery, and statistics collection for performance analysis. Practical examples demonstrate configuring different strategies per client, monitoring system performance, and integrating with microservices.

## Project Structure
The project is organized into modules that separate concerns: application bootstrap, configuration, HTTP handlers, models, rate limiting logic, statistics collection, and embedded Lua scripts for atomic operations in Redis. A static HTML dashboard provides a live view of collected statistics.

```mermaid
graph TB
subgraph "Service"
M["main.rs"]
H["handlers.rs"]
R["rate_limit.rs"]
S["stats.rs"]
C["config.rs"]
D["dashboard.html"]
end
subgraph "Redis Scripts"
TBL["scripts/token_bucket.lua"]
SWL["scripts/sliding_window.lua"]
end
subgraph "Runtime"
AX["Axum Router"]
REDIS["Redis Cluster/Instance"]
end
M --> AX
AX --> H
H --> R
H --> S
R --> TBL
R --> SWL
R --> REDIS
S --> REDIS
AX --> D
C --> M
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- Application bootstrap and routing: Initializes tracing, loads configuration, creates a Redis connection pool, constructs shared state, and registers routes.
- Configuration: Reads environment variables for Redis URL, server address, and instance ID; defines typed errors mapped to HTTP responses.
- Rate limiter: Encapsulates Redis-backed algorithms via Lua scripts and provides methods to save/get client configs and evaluate requests.
- Handlers: Expose REST endpoints for configuration, evaluation, health checks, stats, and dashboard.
- Statistics collector: Records request/deny counts asynchronously and exposes aggregated stats via SCAN.
- Models: Define data structures for algorithms, client configuration, evaluation parameters, results, and stats.
- Dashboard: Static HTML page polling /stats to visualize per-client metrics.

Key feature highlights:
- Dual algorithm support: Token Bucket and Sliding Window implemented as atomic Redis Lua scripts.
- Dynamic client configuration: POST to admin endpoint updates rules at runtime without restarts.
- Standard rate limit headers: Responses include X-RateLimit-Limit, X-RateLimit-Remaining, and X-RateLimit-Reset.
- Health check: GET /health returns status and instance_id for service discovery.
- Real-time dashboard: GET /dashboard serves an HTML UI that polls /stats every few seconds.
- Distributed state: All state lives in Redis, enabling horizontal scaling across multiple instances.

**Section sources**
- [main.rs:14-58](file://src/main.rs#L14-L58)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [handlers.rs:82-91](file://src/handlers.rs#L82-L91)
- [models.rs:3-31](file://src/models.rs#L3-L31)
- [stats.rs:6-58](file://src/stats.rs#L6-L58)
- [stats.rs:60-108](file://src/stats.rs#L60-L108)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

## Architecture Overview
The service uses Axum for HTTP handling and shares all state in Redis. Each instance connects to the same Redis backend, ensuring consistent enforcement across nodes. Client configurations are persisted under dedicated keys, while rate limit counters and windows are stored atomically using Lua scripts.

```mermaid
sequenceDiagram
participant Client as "Client Service"
participant Axum as "Axum Router"
participant Handler as "evaluate handler"
participant Limiter as "RateLimiter"
participant Script as "Lua Script"
participant Redis as "Redis"
participant Stats as "StatsCollector"
Client->>Axum : GET /evaluate?client_key=...
Axum->>Handler : route("evaluate")
Handler->>Limiter : get_config(client_key)
Limiter->>Redis : GET config : {client_key}
Redis-->>Limiter : JSON config
Limiter-->>Handler : ClientConfig
Handler->>Limiter : evaluate(ClientConfig)
Limiter->>Script : invoke token_bucket or sliding_window
Script->>Redis : atomic read/write
Redis-->>Script : {allowed, remaining}
Script-->>Limiter : result
Limiter-->>Handler : RateLimitResult
Handler->>Stats : record(client_key, allowed)
Stats->>Redis : HINCRBY stats : {client_key} ...
Handler-->>Client : 200/429 + X-RateLimit-* headers
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:40-94](file://src/rate_limit.rs#L40-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Dual Algorithm Support: Token Bucket and Sliding Window
- Token Bucket: Maintains tokens per client with refill based on elapsed time. Atomic Lua script ensures thread-safe consumption and refills. Returns allowed flag and remaining tokens.
- Sliding Window: Uses a sorted set to track request timestamps within a window. Removes expired entries, counts current usage, and allows if under limit. Returns allowed flag and remaining capacity.

```mermaid
flowchart TD
Start(["Evaluate Request"]) --> LoadCfg["Load Client Config from Redis"]
LoadCfg --> Algo{"Algorithm?"}
Algo --> |Token Bucket| TB["Run token_bucket.lua<br/>Compute refill and consume token"]
Algo --> |Sliding Window| SW["Run sliding_window.lua<br/>Prune old entries and count"]
TB --> Result["Build RateLimitResult"]
SW --> Result
Result --> Record["Record stats asynchronously"]
Record --> Respond["Return 200/429 with headers"]
```

**Diagram sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

**Section sources**
- [rate_limit.rs:17-25](file://src/rate_limit.rs#L17-L25)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)
- [sliding_window.lua:10-38](file://src/scripts/sliding_window.lua#L10-L38)

### Dynamic Client Configuration Without Restarts
- Admin endpoint accepts a JSON payload describing the client’s strategy and constraints.
- Validation enforces required fields depending on the chosen algorithm.
- Configuration is saved to Redis under a namespaced key and immediately available to all instances.

```mermaid
sequenceDiagram
participant Admin as "Admin Client"
participant Axum as "Axum Router"
participant Handler as "configure_client handler"
participant Limiter as "RateLimiter"
participant Redis as "Redis"
Admin->>Axum : POST /admin/config {client_key, algorithm, limits}
Axum->>Handler : validate and persist
Handler->>Limiter : save_config(config)
Limiter->>Redis : SET config : {client_key} JSON
Redis-->>Limiter : OK
Limiter-->>Handler : Ok
Handler-->>Admin : 200 OK
```

**Diagram sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [models.rs:10-19](file://src/models.rs#L10-L19)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)

### Real-Time Monitoring Dashboard
- The dashboard is served statically and polls /stats every two seconds.
- /stats scans Redis for all stats hashes and returns per-client totals and denials.
- The UI renders total requests, allowed, denied, and deny percentage.

```mermaid
sequenceDiagram
participant Browser as "Dashboard UI"
participant Axum as "Axum Router"
participant Handler as "get_stats handler"
participant Stats as "StatsCollector"
participant Redis as "Redis"
Browser->>Axum : GET /dashboard
Axum-->>Browser : HTML page
Browser->>Axum : GET /stats (every 2s)
Axum->>Handler : route("/stats")
Handler->>Stats : get_all_stats()
Stats->>Redis : SCAN stats : *
Redis-->>Stats : keys
Stats->>Redis : HGETALL for each key
Redis-->>Stats : field-value pairs
Stats-->>Handler : Vec<ClientStats>
Handler-->>Browser : JSON array
Browser-->>Browser : Render table
```

**Diagram sources**
- [handlers.rs:82-91](file://src/handlers.rs#L82-L91)
- [stats.rs:60-108](file://src/stats.rs#L60-L108)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

**Section sources**
- [handlers.rs:89-91](file://src/handlers.rs#L89-L91)
- [stats.rs:60-108](file://src/stats.rs#L60-L108)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

### Distributed State Management Through Redis
- Shared persistence layer:
  - Client configs: config:{client_key}
  - Token bucket state: ratelimit:{client_key}
  - Sliding window state: ratelimit:{client_key}:window
  - Aggregated stats: stats:{client_key}
- Atomicity: Critical sections run inside Redis Lua scripts to avoid race conditions across instances.
- TTLs: Keys expire after idle periods or window durations to prevent unbounded growth.

```mermaid
classDiagram
class RateLimiter {
+pool
+token_bucket_script
+sliding_window_script
+save_config(config)
+get_config(client_key)
+evaluate(config)
}
class StatsCollector {
+pool
+record(client_key, allowed)
+get_all_stats()
}
class AppState {
+limiter
+stats
+instance_id
}
RateLimiter --> "uses" Redis : "Lua scripts"
StatsCollector --> "uses" Redis : "HINCRBY/HGETALL/SCAN"
AppState --> RateLimiter : "holds"
AppState --> StatsCollector : "holds"
```

**Diagram sources**
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [main.rs:14-18](file://src/main.rs#L14-L18)

**Section sources**
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [stats.rs:15-108](file://src/stats.rs#L15-L108)
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)
- [sliding_window.lua:10-38](file://src/scripts/sliding_window.lua#L10-L38)

### RESTful API Design and Headers
Endpoints:
- POST /admin/config: Configure a client’s rate limiting strategy dynamically.
- GET /evaluate?client_key=: Evaluate whether a request should be allowed.
- GET /health: Health check returning status and instance_id.
- GET /stats: Return aggregated statistics for all clients.
- GET /dashboard: Serve the monitoring dashboard.

Standard rate limit response headers:
- X-RateLimit-Limit: Maximum allowed requests for the configured window/bucket.
- X-RateLimit-Remaining: Remaining capacity in the current window/bucket.
- X-RateLimit-Reset: Unix timestamp when the window resets or bucket refills.

Status codes:
- 200 OK when allowed.
- 429 Too Many Requests when denied.

Error responses:
- Validation errors return 400 Bad Request.
- Not found returns 404 Not Found.
- Redis/pool errors map to 500 Internal Server Error or 503 Service Unavailable.

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [handlers.rs:82-91](file://src/handlers.rs#L82-L91)
- [config.rs:26-56](file://src/config.rs#L26-L56)

### Health Check Endpoints for Service Discovery
- GET /health performs a PING against Redis and returns a JSON body including status and instance_id.
- Useful for load balancers and orchestrators to determine liveness and identify specific instances.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [main.rs:24-29](file://src/main.rs#L24-L29)

### Statistics Collection for Performance Analysis
- Asynchronous recording: Each evaluation triggers a fire-and-forget background task to increment counters in Redis.
- Aggregation: /stats scans all stats hashes and returns per-client totals and denial counts.
- Dashboard integration: The dashboard visualizes these metrics in near real-time.

**Section sources**
- [handlers.rs:49-49](file://src/handlers.rs#L49-L49)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [stats.rs:60-108](file://src/stats.rs#L60-L108)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

## Dependency Analysis
External dependencies and their roles:
- axum: HTTP framework and routing.
- tokio: Async runtime.
- redis and deadpool-redis: Redis client and connection pooling.
- serde/serde_json: Serialization/deserialization.
- chrono: Time utilities.
- dotenvy: Environment variable loading.
- tracing/tracing-subscriber: Structured logging.
- thiserror: Error types.

```mermaid
graph LR
Cargo["Cargo.toml"] --> Axum["axum"]
Cargo --> Tokio["tokio"]
Cargo --> Redis["redis"]
Cargo --> Pool["deadpool-redis"]
Cargo --> Serde["serde/serde_json"]
Cargo --> Chrono["chrono"]
Cargo --> Dotenvy["dotenvy"]
Cargo --> Tracing["tracing/tracing-subscriber"]
Cargo --> ThisError["thiserror"]
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Performance Considerations
- Atomic operations: Using Redis Lua scripts avoids race conditions and reduces round-trips.
- Connection pooling: deadpool-redis minimizes overhead by reusing connections.
- Fire-and-forget stats: Recording stats asynchronously prevents latency spikes on hot paths.
- TTL management: Proper expiration prevents memory growth for inactive clients and windows.
- Release profile optimizations: LTO and single codegen unit improve binary performance.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and resolutions:
- Redis connectivity failures:
  - Symptoms: 503 Service Unavailable or internal errors during evaluation.
  - Actions: Verify REDIS_URL, ensure Redis is reachable, and check pool creation logs.
- Missing client configuration:
  - Symptoms: 404 Not Found when evaluating unknown client_key.
  - Actions: Ensure POST /admin/config was called successfully before evaluation.
- Validation errors:
  - Symptoms: 400 Bad Request due to missing or invalid fields.
  - Actions: For token_bucket, provide refill_rate > 0; for sliding_window, provide window_seconds > 0.
- High deny rates:
  - Symptoms: Elevated 429 responses.
  - Actions: Review client limits and refill/window settings; monitor /stats and dashboard.
- Dashboard not updating:
  - Symptoms: No data or stale numbers.
  - Actions: Confirm /stats returns JSON and network access to the service is working.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

## Conclusion
The service delivers a robust, horizontally scalable rate limiting solution with dual algorithms, dynamic configuration, standardized headers, health checks, and a live dashboard. Its Redis-backed design ensures consistency across instances, while Lua scripts guarantee atomic enforcement. The provided endpoints and examples facilitate quick integration into existing microservices architectures.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Practical Examples

- Configure different strategies per client:
  - Token Bucket example:
    - POST /admin/config with algorithm token_bucket, limit, and refill_rate.
    - Evaluate with GET /evaluate?client_key=<your_token_bucket_client>.
  - Sliding Window example:
    - POST /admin/config with algorithm sliding_window, limit, and window_seconds.
    - Evaluate with GET /evaluate?client_key=<your_sliding_window_client>.
- Monitor system performance:
  - Use GET /stats to retrieve per-client metrics.
  - Open GET /dashboard to see a live table with total requests, allowed, denied, and deny percentage.
- Integrate with microservices:
  - Add middleware in your services to call GET /evaluate before business logic.
  - Respect X-RateLimit-* headers to inform clients about limits and reset times.
  - Use GET /health for service discovery and readiness checks.

Example references:
- Load test demonstrates multi-instance usage, configuration, evaluation, header checks, and stats verification.

**Section sources**
- [load_test.js:34-87](file://load_test.js#L34-L87)
- [load_test.js:89-107](file://load_test.js#L89-L107)
- [load_test.js:122-135](file://load_test.js#L122-L135)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [handlers.rs:82-91](file://src/handlers.rs#L82-L91)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)