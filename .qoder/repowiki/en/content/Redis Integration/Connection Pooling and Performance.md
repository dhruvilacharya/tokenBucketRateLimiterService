# Connection Pooling and Performance

<cite>
**Referenced Files in This Document**
- [Cargo.toml](file://Cargo.toml)
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [handlers.rs](file://src/handlers.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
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
This document explains how Redis connection pooling is implemented using Deadpool-Redis in this project, focusing on pool configuration options, connection lifecycle management, resource optimization strategies, performance tuning parameters (max pool size, timeouts, retries), best practices for connection reuse, error handling for connection failures, monitoring pool utilization, scalability considerations for high-throughput scenarios, memory optimization techniques, and troubleshooting guidance for common issues and bottlenecks.

## Project Structure
The application is an Axum-based HTTP service that uses a shared Deadpool-Redis pool to perform rate limiting and statistics collection against Redis. The pool is created once at startup and injected into the request handlers via Axum’s state mechanism. Lua scripts are executed atomically on Redis to implement token bucket and sliding window algorithms.

```mermaid
graph TB
A["Axum Router<br/>HTTP Endpoints"] --> B["RateLimiter<br/>Uses Pool.get()"]
A --> C["StatsCollector<br/>Uses Pool.get()"]
B --> D["Deadpool-Redis Pool"]
C --> D
D --> E["Redis Server"]
subgraph "Lua Scripts"
L1["token_bucket.lua"]
L2["sliding_window.lua"]
end
B --- L1
B --- L2
```

**Diagram sources**
- [main.rs:31-37](file://src/main.rs#L31-L37)
- [rate_limit.rs:1-25](file://src/rate_limit.rs#L1-L25)
- [stats.rs:1-13](file://src/stats.rs#L1-L13)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [Cargo.toml:6-11](file://Cargo.toml#L6-L11)
- [main.rs:20-47](file://src/main.rs#L20-L47)

## Core Components
- Application entrypoint initializes tracing, loads configuration, creates a Deadpool-Redis pool, and wires it into Axum state.
- RateLimiter encapsulates Redis operations for saving/reading client configurations and evaluating rate limits using Lua scripts.
- StatsCollector records request/deny counts asynchronously and exposes a scan-based read endpoint.
- Handlers expose HTTP endpoints that use the shared pool through the above components.

Key responsibilities:
- Pool creation and runtime selection
- Connection acquisition and release via RAII-style guards
- Atomic rate-limit logic execution with Lua
- Non-blocking stats recording and retrieval

**Section sources**
- [main.rs:31-37](file://src/main.rs#L31-L37)
- [rate_limit.rs:12-25](file://src/rate_limit.rs#L12-L25)
- [stats.rs:10-13](file://src/stats.rs#L10-L13)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)

## Architecture Overview
At runtime, each HTTP request acquires a connection from the Deadpool-Redis pool, performs one or more Redis commands (often inside Lua scripts), and returns the connection to the pool automatically when the guard goes out of scope. The pool manages connection lifecycle, including idle eviction and reconnection as needed.

```mermaid
sequenceDiagram
participant Client as "HTTP Client"
participant Axum as "Axum Handler"
participant RL as "RateLimiter"
participant Pool as "Deadpool-Redis Pool"
participant Redis as "Redis Server"
Client->>Axum : GET /evaluate?client_key=...
Axum->>RL : evaluate(config)
RL->>Pool : get()
Pool-->>RL : ConnectionGuard
RL->>Redis : invoke_async(token_bucket.lua)
Redis-->>RL : {allowed, remaining}
RL-->>Axum : RateLimitResult
Axum-->>Client : Response + Headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)

## Detailed Component Analysis

### Pool Initialization and Configuration
- The pool is constructed from a URL and configured to use the Tokio 1 runtime.
- No explicit max pool size or timeout overrides are set in the current code; defaults apply.
- The pool instance is cloned and shared across components via Arc<AppState>.

Operational notes:
- Pool creation happens once during process startup.
- Connections are acquired per operation and released automatically by the guard.
- Health checks exercise the pool to validate connectivity.

Best practices:
- Configure max pool size based on expected concurrency and Redis capacity.
- Tune timeouts to match SLAs and network conditions.
- Use environment-driven configuration for portability.

**Section sources**
- [main.rs:31-37](file://src/main.rs#L31-L37)
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

### Connection Lifecycle Management
- Each call path obtains a connection via pool.get(), which returns a future resolving to a connection guard.
- The guard implements Drop to return the connection to the pool after use.
- All Redis calls are performed on the borrowed connection reference within the guard’s scope.

Implications:
- Short-lived connections minimize hold times and reduce contention.
- Errors during acquisition propagate up to handlers, where they map to appropriate HTTP status codes.

**Section sources**
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)
- [rate_limit.rs:40-52](file://src/rate_limit.rs#L40-L52)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:61-107](file://src/stats.rs#L61-L107)

### Resource Optimization Strategies
- Lua scripts execute atomic read-modify-write sequences on Redis, reducing round-trips and race conditions.
- Stats recording is fire-and-forget to avoid blocking request paths.
- SCAN-based enumeration avoids O(N) key scans and large payloads.

Optimization tips:
- Keep Lua scripts small and focused.
- Prefer HINCRBY and PEXPIRE for counters and TTLs.
- Batch operations when possible.

**Section sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [stats.rs:61-107](file://src/stats.rs#L61-L107)

### Error Handling for Connection Failures
- AppError maps Redis and pool errors to HTTP responses.
- Health check explicitly exercises the pool and Redis to detect failures early.
- StatsCollector logs warnings on failures without failing the caller.

Recommendations:
- Surface pool errors as service-unavailable to signal transient issues.
- Implement retry/backoff for non-idempotent operations if needed.
- Add metrics for pool acquisition latency and failure rates.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [stats.rs:49-57](file://src/stats.rs#L49-L57)

### Monitoring Pool Utilization
- Expose health and stats endpoints to monitor system state.
- Track pool-level metrics such as active/idle connections, wait time, and acquire failures.
- Integrate with observability backends (e.g., Prometheus) for alerting.

Current hooks:
- Health endpoint validates connectivity.
- Stats endpoint aggregates per-client counters.

**Section sources**
- [handlers.rs:71-87](file://src/handlers.rs#L71-L87)

### Scalability Considerations for High Throughput
- Increase max pool size proportionally to CPU cores and Redis capacity.
- Ensure Lua scripts remain efficient and keys have appropriate TTLs to prevent unbounded growth.
- Use separate pools or logical partitions if multiple tenants require isolation.

**Section sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:39-47](file://src/scripts/token_bucket.lua#L39-L47)
- [sliding_window.lua:30-38](file://src/scripts/sliding_window.lua#L30-L38)

### Memory Optimization Techniques
- Set reasonable TTLs on rate limit and stats keys to free memory under load.
- Avoid storing large payloads in Redis; prefer compact representations.
- Limit scan batch sizes to control memory usage during enumeration.

**Section sources**
- [token_bucket.lua:41-42](file://src/scripts/token_bucket.lua#L41-L42)
- [sliding_window.lua:32-33](file://src/scripts/sliding_window.lua#L32-L33)
- [stats.rs:68-75](file://src/stats.rs#L68-L75)

## Dependency Analysis
The following diagram shows the primary dependencies between modules and external crates relevant to Redis pooling.

```mermaid
graph LR
Cargo["Cargo.toml<br/>Dependencies"] --> DR["deadpool-redis"]
Cargo --> R["redis (tokio-comp, connection-manager)"]
Main["main.rs"] --> DR
Main --> RL["rate_limit.rs"]
Main --> ST["stats.rs"]
RL --> DR
RL --> R
ST --> DR
ST --> R
```

**Diagram sources**
- [Cargo.toml:6-11](file://Cargo.toml#L6-L11)
- [main.rs:31-37](file://src/main.rs#L31-L37)
- [rate_limit.rs:1-4](file://src/rate_limit.rs#L1-L4)
- [stats.rs:1-4](file://src/stats.rs#L1-L4)

**Section sources**
- [Cargo.toml:6-11](file://Cargo.toml#L6-L11)

## Performance Considerations
- Max pool size: Choose based on concurrent requests and Redis throughput. Too small causes queuing; too large increases context switching and memory pressure.
- Timeouts: Set connect and command timeouts to fail fast under degraded conditions and protect resources.
- Retries: For idempotent reads, consider bounded retries with exponential backoff; avoid retry storms.
- Script efficiency: Keep Lua scripts minimal and deterministic; leverage Redis-native commands.
- Key design: Use short-lived keys with TTLs to bound memory usage.
- I/O patterns: Prefer pipelining and batching where safe; avoid long-held connections.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common symptoms and actions:
- Service Unavailable on health checks: Indicates pool cannot acquire connections or Redis is unreachable. Verify REDIS_URL, network reachability, and Redis availability.
- Elevated latency spikes: Check pool saturation (wait time), Redis latency, and Lua script complexity. Consider increasing pool size or optimizing scripts.
- Memory growth on Redis: Inspect TTLs and key expiration behavior; ensure all keys expire appropriately.
- Frequent connection errors: Validate timeouts and retry policies; add circuit-breaking or fallbacks if necessary.

Diagnostic steps:
- Use health endpoint to confirm connectivity.
- Review stats endpoint for anomalies in request/denied ratios.
- Enable tracing and collect pool metrics for correlation.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [stats.rs:61-107](file://src/stats.rs#L61-L107)

## Conclusion
This project demonstrates a clean integration of Deadpool-Redis with an Axum service, leveraging shared pooled connections, atomic Lua scripts, and asynchronous stats collection. By carefully tuning pool size, timeouts, and key TTLs—and by monitoring pool utilization—you can achieve robust, scalable, and memory-efficient rate limiting under high throughput.

[No sources needed since this section summarizes without analyzing specific files]