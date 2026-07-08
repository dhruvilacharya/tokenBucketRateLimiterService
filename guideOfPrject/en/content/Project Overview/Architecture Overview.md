# Architecture Overview

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [handlers.rs](file://src/handlers.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
- [models.rs](file://src/models.rs)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [dashboard.html](file://src/dashboard.html)
- [Cargo.toml](file://Cargo.toml)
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

## Introduction
This document describes the architecture of a distributed rate limiting service implemented as a modular monolith in Rust using Axum and Tokio. The system exposes HTTP endpoints to configure per-client policies, evaluate requests against those policies, and collect usage statistics. Rate limiting logic is executed atomically inside Redis via Lua scripts, enabling horizontal scaling with a shared stateless backend.

Key design goals:
- Clear separation of concerns across HTTP handlers, rate limiter engine, statistics collector, and configuration.
- Stateless application nodes that share state exclusively through Redis.
- Asynchronous I/O for high throughput and low latency.
- Deterministic, atomic rate limit evaluation using Redis Lua scripting.

## Project Structure
The project follows a feature-based layout within src/:
- Entry point and server setup: main.rs
- Configuration and error handling: config.rs
- HTTP routes and request/response mapping: handlers.rs
- Core rate limiting logic and Redis integration: rate_limit.rs
- Statistics collection and reporting: stats.rs
- Shared data models: models.rs
- Atomic algorithms implemented as Redis Lua scripts: scripts/token_bucket.lua, scripts/sliding_window.lua
- Embedded dashboard UI: dashboard.html
- Dependencies and build settings: Cargo.toml

```mermaid
graph TB
subgraph "Application (Rust)"
A_main["main.rs"]
A_handlers["handlers.rs"]
A_rate["rate_limit.rs"]
A_stats["stats.rs"]
A_models["models.rs"]
A_config["config.rs"]
A_dashboard["dashboard.html"]
end
subgraph "Redis"
R_scripts["Lua Scripts<br/>token_bucket.lua<br/>sliding_window.lua"]
R_state["State Keys<br/>config:*<br/>ratelimit:*<br/>stats:*"]
end
A_main --> A_handlers
A_main --> A_rate
A_main --> A_stats
A_main --> A_config
A_handlers --> A_rate
A_handlers --> A_stats
A_rate --> R_scripts
A_rate --> R_state
A_stats --> R_state
A_main --> A_dashboard
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- Application State and Server Bootstrap
  - Initializes tracing, loads configuration from environment variables, creates a Redis connection pool, constructs shared components (RateLimiter, StatsCollector), and wires them into an Axum Router with graceful shutdown.
- HTTP Handlers
  - Expose endpoints for client configuration, evaluation, health checks, statistics retrieval, and a dashboard page.
- Rate Limiter Engine
  - Loads embedded Lua scripts, persists and retrieves per-client configuration, and evaluates requests atomically in Redis using either Token Bucket or Sliding Window algorithms.
- Statistics Collector
  - Records request counts asynchronously and provides a non-blocking scan-based readout of all clients’ stats.
- Data Models
  - Defines algorithm types, client configuration, evaluation parameters, results, and stats structures.

**Section sources**
- [main.rs:14-58](file://src/main.rs#L14-L58)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [rate_limit.rs:6-96](file://src/rate_limit.rs#L6-L96)
- [stats.rs:6-109](file://src/stats.rs#L6-L109)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:6-24](file://src/config.rs#L6-L24)

## Architecture Overview
High-level component interactions:
- Clients send HTTP requests to the service.
- Handlers validate inputs, fetch client configuration, and delegate evaluation to the RateLimiter.
- RateLimiter executes Lua scripts on Redis to perform deterministic, atomic rate limit decisions.
- StatsCollector records metrics asynchronously without blocking request paths.
- Health and dashboard endpoints provide operational visibility.

```mermaid
sequenceDiagram
participant Client as "Client"
participant Axum as "Axum Router"
participant Handler as "HTTP Handlers"
participant RL as "RateLimiter"
participant Redis as "Redis Cluster"
participant Lua as "Lua Scripts"
participant Stats as "StatsCollector"
Client->>Axum : GET /evaluate?client_key=...
Axum->>Handler : evaluate(params)
Handler->>RL : get_config(client_key)
RL->>Redis : GET config : {client_key}
Redis-->>RL : JSON config
Handler->>RL : evaluate(config)
RL->>Lua : invoke token_bucket.lua or sliding_window.lua
Lua->>Redis : HGET/HSET/ZADD/PEXPIRE etc.
Redis-->>Lua : result
Lua-->>RL : {allowed, remaining, reset}
RL-->>Handler : RateLimitResult
Handler->>Stats : record(client_key, allowed)
Stats->>Redis : HINCRBY stats : {client_key} ...
Handler-->>Client : Response + headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

## Detailed Component Analysis

### Application Bootstrap and State Management
- Creates a Redis connection pool configured from environment variables.
- Builds AppState containing Arc-wrapped RateLimiter and StatsCollector plus instance identification.
- Registers routes and starts the Axum server with graceful shutdown on SIGINT.

```mermaid
classDiagram
class AppState {
+limiter : RateLimiter
+stats : StatsCollector
+instance_id : String
}
class AppConfig {
+redis_url : String
+server_addr : String
+instance_id : String
+from_env() AppConfig
}
class AppError {
+into_response() Response
}
AppState --> AppConfig : "uses"
AppState --> AppError : "returns"
```

**Diagram sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [config.rs:26-56](file://src/config.rs#L26-L56)

**Section sources**
- [main.rs:20-58](file://src/main.rs#L20-L58)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [config.rs:26-56](file://src/config.rs#L26-L56)

### HTTP Handlers
- POST /admin/config: Validates and persists client policy to Redis.
- GET /evaluate: Retrieves client policy, evaluates rate limit, records stats, sets response headers, and returns status code based on decision.
- GET /health: Pings Redis and returns instance info.
- GET /stats: Returns aggregated stats for all clients.
- GET /dashboard: Serves an embedded HTML dashboard that polls /stats.

```mermaid
flowchart TD
Start([Request Received]) --> Validate["Validate Input Parameters"]
Validate --> Valid{"Valid?"}
Valid --> |No| ErrResp["Return Validation Error"]
Valid --> |Yes| FetchCfg["Fetch Client Config from Redis"]
FetchCfg --> CfgFound{"Config Found?"}
CfgFound --> |No| NotFound["Return Not Found"]
CfgFound --> |Yes| Evaluate["Evaluate via Lua Script"]
Evaluate --> Record["Record Stats (async)"]
Record --> BuildHeaders["Build X-RateLimit-* Headers"]
BuildHeaders --> Decide["Set Status OK or TOO_MANY_REQUESTS"]
Decide --> End([Response Sent])
ErrResp --> End
NotFound --> End
```

**Diagram sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [handlers.rs:71-87](file://src/handlers.rs#L71-L87)
- [handlers.rs:89-92](file://src/handlers.rs#L89-L92)

**Section sources**
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)

### Rate Limiter Engine
- Stores and retrieves client configuration as JSON under keys like config:{client_key}.
- Evaluates requests by invoking Lua scripts:
  - Token Bucket: maintains tokens and last refill timestamp; refills proportionally to elapsed time; caps at limit.
  - Sliding Window: uses a sorted set of timestamps; removes expired entries; allows if count < limit.
- Returns allowed flag, remaining capacity, and reset time.

```mermaid
classDiagram
class RateLimiter {
-pool : Pool
-token_bucket_script : Script
-sliding_window_script : Script
+new(pool)
+save_config(config) Result
+get_config(client_key) Result
+evaluate(config) Result
+pool() &Pool
}
class ClientConfig {
+client_key : String
+algorithm : AlgorithmType
+limit : u32
+window_seconds : Option<u32>
+refill_rate : Option<u32>
}
class RateLimitResult {
+allowed : bool
+remaining : u64
+reset : i64
}
class AlgorithmType {
<<enum>>
TokenBucket
SlidingWindow
}
RateLimiter --> ClientConfig : "reads/writes"
RateLimiter --> RateLimitResult : "produces"
RateLimiter --> AlgorithmType : "dispatches"
```

**Diagram sources**
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [models.rs:3-31](file://src/models.rs#L3-L31)

**Section sources**
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [models.rs:1-39](file://src/models.rs#L1-L39)

### Statistics Collector
- Fire-and-forget recording: increments counters in Redis hashes under stats:{client_key}, with expiration to bound memory.
- Non-blocking aggregation: scans for all stats:* keys and reads their fields to produce a list of per-client stats.

```mermaid
classDiagram
class StatsCollector {
-pool : Pool
+new(pool)
+record(client_key, allowed) void
+get_all_stats() Result<Vec<ClientStats>>
}
class ClientStats {
+client_key : String
+requests : u64
+denied : u64
}
StatsCollector --> ClientStats : "produces"
```

**Diagram sources**
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [stats.rs:61-107](file://src/stats.rs#L61-L107)
- [models.rs:33-39](file://src/models.rs#L33-L39)

**Section sources**
- [stats.rs:1-109](file://src/stats.rs#L1-L109)

### Redis Lua Algorithms
- Token Bucket
  - Maintains tokens and last_refill_ts in a hash.
  - Refills tokens based on elapsed milliseconds and refill_rate.
  - Caps tokens at limit; decrements on allow; sets TTL for idle eviction.
- Sliding Window
  - Uses a sorted set keyed by timestamp scores.
  - Removes entries outside the window; counts members; adds new entry if under limit; sets TTL equal to window duration.

```mermaid
flowchart TD
TB_Start(["Token Bucket Entry"]) --> ReadState["Read tokens and last_refill_ts"]
ReadState --> InitCheck{"Initialized?"}
InitCheck --> |No| Init["Initialize tokens=limit,<br/>last_refill=current_ms"]
InitCheck --> |Yes| CalcElapsed["Compute elapsed_ms"]
CalcElapsed --> Refill["Refill tokens = tokens + elapsed*rate/1000"]
Refill --> Cap["Cap at limit"]
Cap --> AllowCheck{"tokens >= 1?"}
AllowCheck --> |Yes| Consume["Decrement tokens,<br/>persist state,<br/>EXPIRE key"]
AllowCheck --> |No| Deny["Deny"]
Consume --> TB_End(["Return {allowed, remaining}"])
Deny --> TB_End
```

**Diagram sources**
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)

```mermaid
flowchart TD
SW_Start(["Sliding Window Entry"]) --> ComputeStart["window_start = now - window_ms"]
ComputeStart --> Trim["Remove entries older than window_start"]
Trim --> Count["Count current members"]
Count --> Under{"count < limit?"}
Under --> |Yes| AddEntry["Add member with score=now,<br/>PEXPIRE key=window_ms"]
Under --> |No| Deny["Deny"]
AddEntry --> SW_End(["Return {allowed, remaining}"])
Deny --> SW_End
```

**Diagram sources**
- [sliding_window.lua:10-38](file://src/scripts/sliding_window.lua#L10-L38)

**Section sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Dashboard and Observability
- The dashboard serves a static HTML page that periodically polls /stats and renders per-client totals, allowed/denied counts, and deny percentage.
- Health endpoint verifies Redis connectivity and includes instance identity for multi-instance deployments.

**Section sources**
- [handlers.rs:82-92](file://src/handlers.rs#L82-L92)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

## Dependency Analysis
External dependencies and runtime characteristics:
- Axum 0.8 for HTTP routing and middleware.
- Tokio 1 with full features for async runtime.
- redis 0.27 with tokio-comp and connection-manager for async Redis access.
- deadpool-redis 0.18 for pooled connections.
- serde/serde_json for serialization.
- chrono for time operations.
- dotenvy for environment loading.
- tracing/tracing-subscriber for structured logging.
- thiserror for ergonomic error types.

```mermaid
graph LR
App["rate-limiter app"] --> Axum["axum 0.8"]
App --> Tokio["tokio 1 (full)"]
App --> RedisLib["redis 0.27 (tokio-comp, connection-manager)"]
App --> DPool["deadpool-redis 0.18"]
App --> Serde["serde + serde_json"]
App --> Chrono["chrono 0.4"]
App --> Dotenvy["dotenvy 0.15"]
App --> Tracing["tracing + tracing-subscriber 0.3"]
App --> ThisError["thiserror 2"]
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Performance Considerations
- Stateless design: Each application node holds no persistent state; all critical state resides in Redis, enabling horizontal scaling behind a load balancer.
- Atomic evaluation: Lua scripts execute atomically in Redis, avoiding race conditions and reducing round-trips.
- Connection pooling: deadpool-redis minimizes connection overhead and improves throughput under load.
- Async I/O: Tokio-based stack ensures efficient concurrency and resource utilization.
- Fire-and-forget stats: Recording metrics does not block request processing; errors are logged but do not impact latency.
- Key TTLs: Both algorithms set appropriate TTLs to prevent unbounded growth of keys.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and diagnostics:
- Redis connectivity failures
  - Health endpoint performs a PING; failures indicate pool or network issues.
  - Errors surface as SERVICE_UNAVAILABLE for pool errors and INTERNAL_SERVER_ERROR for Redis errors.
- Missing client configuration
  - Evaluation returns NOT_FOUND when a client’s config is absent; ensure configuration is persisted before evaluation.
- Validation errors
  - Invalid or missing required fields return BAD_REQUEST with descriptive messages.
- High deny rates
  - Use /stats and the dashboard to monitor per-client denied counts and adjust limits or windows accordingly.
- Graceful shutdown
  - The server installs a CTRL+C handler to drain in-flight requests during shutdown.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [main.rs:61-66](file://src/main.rs#L61-L66)

## Conclusion
The service implements a clean, modular monolith with clear boundaries between HTTP handling, rate limiting logic, statistics collection, and configuration management. By delegating core algorithms to Redis Lua scripts, it achieves strong consistency and determinism while remaining horizontally scalable. The asynchronous Rust stack delivers high performance and responsiveness, and the built-in observability endpoints support operational monitoring and rapid troubleshooting.