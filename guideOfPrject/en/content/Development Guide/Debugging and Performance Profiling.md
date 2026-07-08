# Debugging and Performance Profiling

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [handlers.rs](file://src/handlers.rs)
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
10. [Appendices](#appendices)

## Introduction
This guide provides a comprehensive approach to debugging and performance profiling the rate limiting service. It focuses on:
- Structured logging with tracing for application monitoring
- Redis query analysis, connection pool monitoring, and async task inspection
- Performance profiling using Rust tooling (cargo flamegraph, perf, memory profilers)
- Common debugging scenarios such as misconfiguration, Redis connectivity issues, and bottlenecks
- Analyzing statistics collection patterns, monitoring memory usage, and identifying slow requests
- Troubleshooting workflows for production and development environments

## Project Structure
The service is an Axum-based HTTP server that evaluates rate limits against Redis using Lua scripts. It exposes endpoints for configuration, evaluation, health checks, stats, and a dashboard.

```mermaid
graph TB
subgraph "Process"
A["main.rs<br/>App bootstrap"] --> B["handlers.rs<br/>HTTP routes"]
A --> C["rate_limit.rs<br/>RateLimiter"]
A --> D["stats.rs<br/>StatsCollector"]
C --> E["scripts/token_bucket.lua"]
C --> F["scripts/sliding_window.lua"]
D --> G["Redis via deadpool-redis"]
C --> G
B --> H["dashboard.html"]
end
G["Redis Server"]
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- Application state and routing:
  - AppState holds shared RateLimiter, StatsCollector, and instance_id.
  - Routes include /admin/config, /evaluate, /health, /stats, /dashboard.
- Configuration:
  - AppConfig reads environment variables for Redis URL, server address, and instance ID.
  - AppError maps errors to HTTP responses with structured JSON bodies.
- Rate limiter:
  - Uses Redis Lua scripts for atomic token bucket and sliding window algorithms.
  - Stores client configs under config:{client_key} and evaluates under ratelimit:* keys.
- Statistics collector:
  - Records request/denied counts asynchronously in Redis hashes stats:{client_key}.
  - Exposes GET /stats to aggregate per-client metrics.
- Dashboard:
  - Serves a static HTML page polling /stats every 2 seconds.

Key implementation references:
- [AppState and routes:14-47](file://src/main.rs#L14-L47)
- [Config loading and error mapping:6-56](file://src/config.rs#L6-L56)
- [RateLimiter evaluate flow:54-94](file://src/rate_limit.rs#L54-L94)
- [StatsCollector record and get_all_stats:15-107](file://src/stats.rs#L15-L107)
- [Models and enums:1-39](file://src/models.rs#L1-L39)

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [config.rs:6-56](file://src/config.rs#L6-L56)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:15-107](file://src/stats.rs#L15-L107)
- [models.rs:1-39](file://src/models.rs#L1-L39)

## Architecture Overview
The request lifecycle:
- Client calls /evaluate with a client_key.
- Handler loads client config from Redis and invokes RateLimiter.evaluate.
- RateLimiter runs the appropriate Lua script atomically in Redis.
- StatsCollector records metrics asynchronously.
- Response includes standard rate limit headers and status code.

```mermaid
sequenceDiagram
participant Client as "Client"
participant Axum as "Axum Router"
participant Handler as "handlers : : evaluate"
participant Limiter as "RateLimiter"
participant Redis as "Redis"
participant Stats as "StatsCollector"
Client->>Axum : GET /evaluate?client_key=...
Axum->>Handler : invoke evaluate()
Handler->>Limiter : get_config(client_key)
Limiter->>Redis : GET config : {client_key}
Redis-->>Limiter : ClientConfig JSON
Limiter-->>Handler : ClientConfig
Handler->>Limiter : evaluate(ClientConfig)
Limiter->>Redis : Invoke Lua (TokenBucket or SlidingWindow)
Redis-->>Limiter : {allowed, remaining, reset}
Limiter-->>Handler : RateLimitResult
Handler->>Stats : record(client_key, allowed)
Stats->>Redis : HINCRBY stats : {client_key} ...
Handler-->>Client : 200/429 + X-RateLimit-* headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

## Detailed Component Analysis

### Structured Logging and Tracing
- The application initializes tracing at startup and logs key lifecycle events (startup, shutdown).
- Use tracing spans and fields around hot paths to correlate requests and operations.
- Recommended additions:
  - Wrap handler execution in spans with request metadata (client_key, path, method).
  - Log Redis command invocations and results with durations.
  - Add structured fields for algorithm type, window size, refill rate, and result flags.

References:
- [Tracing initialization and startup/shutdown logs:22-30](file://src/main.rs#L22-L30)
- [Shutdown signal logging:61-66](file://src/main.rs#L61-L66)

**Section sources**
- [main.rs:22-30](file://src/main.rs#L22-L30)
- [main.rs:61-66](file://src/main.rs#L61-L66)

### Redis Query Analysis
- Key namespaces:
  - Config: config:{client_key}
  - Token Bucket: ratelimit:{client_key}
  - Sliding Window: ratelimit:{client_key}:window
  - Stats: stats:{client_key}
- Commands used:
  - SET/GET for client config
  - Lua EVAL/EVALSHA for atomic logic
  - HINCRBY/EXPIRE for stats
  - SCAN/HGETALL for stats retrieval
- Debugging tips:
  - Inspect keyspace with KEYS or SCAN to verify TTLs and presence.
  - Validate Lua script behavior by running EVAL directly against Redis with known inputs.
  - Monitor latency of Lua invocations and HINCRBY operations.

References:
- [Config save/get:27-52](file://src/rate_limit.rs#L27-L52)
- [Evaluate with Lua scripts:54-94](file://src/rate_limit.rs#L54-L94)
- [Stats recording and scanning:15-107](file://src/stats.rs#L15-L107)
- [Lua scripts:1-48](file://src/scripts/token_bucket.lua#L1-L48), [file://src/scripts/sliding_window.lua#L1-L39]

**Section sources**
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [stats.rs:15-107](file://src/stats.rs#L15-L107)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Connection Pool Monitoring
- The service uses deadpool-redis with Tokio runtime.
- Health endpoint performs a PING through the pool to validate connectivity.
- Debugging tips:
  - Check pool exhaustion by observing timeouts or errors when acquiring connections.
  - Tune pool size based on concurrency and Redis capacity.
  - Correlate pool errors with increased latency spikes.

References:
- [Pool creation:31-36](file://src/main.rs#L31-L36)
- [Health check using pool:71-80](file://src/handlers.rs#L71-L80)

**Section sources**
- [main.rs:31-36](file://src/main.rs#L31-L36)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

### Async Task Inspection
- StatsCollector.record spawns a background task to increment counters without blocking the request path.
- If background tasks fail, warnings are emitted; these should be surfaced via tracing.
- Debugging tips:
  - Ensure warn! calls are captured by your tracing subscriber.
  - Investigate if background tasks are starving due to high spawn volume or Redis unavailability.

References:
- [Background recording and warning logs:15-58](file://src/stats.rs#L15-L58)

**Section sources**
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

### Error Handling and Observability
- AppError maps domain errors to HTTP statuses and JSON bodies.
- For better observability, add tracing spans around error paths and include context like client_key and algorithm.

References:
- [AppError definitions and IntoResponse:26-56](file://src/config.rs#L26-L56)

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)

### Class Diagram of Core Types
```mermaid
classDiagram
class AppState {
+limiter : Arc~RateLimiter~
+stats : Arc~StatsCollector~
+instance_id : String
}
class RateLimiter {
-pool : Pool
-token_bucket_script : Script
-sliding_window_script : Script
+new(pool)
+save_config(config) Result
+get_config(client_key) Result
+evaluate(config) Result
}
class StatsCollector {
-pool : Pool
+new(pool)
+record(client_key, allowed) void
+get_all_stats() Result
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
class ClientStats {
+client_key : String
+requests : u64
+denied : u64
}
AppState --> RateLimiter : "uses"
AppState --> StatsCollector : "uses"
RateLimiter --> ClientConfig : "reads/writes"
RateLimiter --> RateLimitResult : "returns"
StatsCollector --> ClientStats : "produces"
```

**Diagram sources**
- [main.rs:14-18](file://src/main.rs#L14-L18)
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [models.rs:11-38](file://src/models.rs#L11-L38)

## Dependency Analysis
External dependencies relevant to debugging and profiling:
- axum: HTTP framework and routing
- tokio: async runtime
- redis and deadpool-redis: Redis client and connection pooling
- tracing and tracing-subscriber: structured logging
- serde/serde_json: serialization
- chrono: time utilities
- thiserror: error types

```mermaid
graph LR
Cargo["Cargo.toml"] --> Axum["axum"]
Cargo --> Tokio["tokio"]
Cargo --> Redis["redis"]
Cargo --> DP["deadpool-redis"]
Cargo --> Trace["tracing + tracing-subscriber"]
Cargo --> Serde["serde + serde_json"]
Cargo --> Chrono["chrono"]
Cargo --> ThisErr["thiserror"]
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

**Section sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

## Performance Considerations
- Prefer Lua scripts for atomicity and reduced round-trips (already implemented).
- Avoid synchronous work in hot paths; stats recording is already fire-and-forget.
- Tune Redis TTLs and window sizes to balance accuracy and memory usage.
- Profile CPU and memory to identify hotspots in handlers and Lua invocations.
- Monitor Redis latency and throughput; consider separate instances for hot vs. cold data.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide

### Development Environment Setup
- Install tracing tools:
  - cargo install cargo-flamegraph
  - sudo apt install linux-tools-common linux-tools-generic (for perf)
  - Install rustup components: cargo-bench, cargo-llvm-lines, valgrind (optional)
- Configure environment variables:
  - REDIS_URL, SERVER_ADDR, INSTANCE_ID
- Start the server:
  - cargo run --release
- Verify endpoints:
  - POST /admin/config with a valid ClientConfig
  - GET /evaluate?client_key=<key>
  - GET /health
  - GET /stats
  - GET /dashboard

References:
- [Environment variable defaults:12-24](file://src/config.rs#L12-L24)
- [Routes:41-47](file://src/main.rs#L41-L47)

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [main.rs:41-47](file://src/main.rs#L14-L47)

### Common Scenarios

#### Rate Limit Misconfigurations
Symptoms:
- Unexpected 429 responses or no throttling.
- Validation errors during configuration.

Checks:
- Ensure limit > 0.
- For token_bucket, provide refill_rate > 0.
- For sliding_window, provide window_seconds > 0.

References:
- [Validation rules:17-36](file://src/handlers.rs#L17-L36)

**Section sources**
- [handlers.rs:17-36](file://src/handlers.rs#L17-L36)

#### Redis Connectivity Issues
Symptoms:
- Health check fails.
- Errors mapping to SERVICE_UNAVAILABLE or INTERNAL_SERVER_ERROR.

Checks:
- Confirm REDIS_URL and network reachability.
- Validate pool acquisition and PING success.
- Inspect deadpool-redis errors and retry/backoff strategies.

References:
- [Health check:71-80](file://src/handlers.rs#L71-L80)
- [AppError mapping:44-56](file://src/config.rs#L44-L56)

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:44-56](file://src/config.rs#L44-L56)

#### Slow Requests and Bottlenecks
Symptoms:
- Elevated p95/p99 latency.
- High CPU or I/O wait.

Actions:
- Generate flamegraphs for hot paths.
- Profile with perf to find kernel/user-space hotspots.
- Measure Redis latency and Lua script duration.

References:
- [Evaluate path:42-69](file://src/handlers.rs#L42-L69)
- [RateLimiter.evaluate:54-94](file://src/rate_limit.rs#L54-L94)

**Section sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)

#### Statistics Collection Patterns
Symptoms:
- Missing or delayed stats.
- Incorrect deny rates.

Checks:
- Verify background tasks are spawning and not failing silently.
- Confirm EXPIRE on stats keys and SCAN pagination.
- Compare dashboard values with direct Redis inspection.

References:
- [StatsCollector.record:15-58](file://src/stats.rs#L15-L58)
- [StatsCollector.get_all_stats:60-107](file://src/stats.rs#L60-L107)
- [Dashboard polling:116-160](file://src/dashboard.html#L116-L160)

**Section sources**
- [stats.rs:15-107](file://src/stats.rs#L15-L107)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

### Production Troubleshooting Workflow
- Collect traces:
  - Enable structured logging with tracing-subscriber.
  - Export to a log aggregation system (e.g., OpenTelemetry, Loki).
- Inspect Redis:
  - Use INFO, LATENCY HISTORY, and slowlog to detect bottlenecks.
  - Validate key TTLs and memory usage.
- Review pool metrics:
  - Track pool size, active/idle connections, and acquisition latency.
- Analyze dashboards:
  - Use /dashboard to spot clients with high deny rates.
- Reproduce with load tests:
  - Use provided load test script to simulate traffic and measure impact.

References:
- [Startup logging:25-29](file://src/main.rs#L25-L29)
- [Health endpoint:71-80](file://src/handlers.rs#L71-L80)
- [Stats endpoint:82-87](file://src/handlers.rs#L82-L87)
- [Dashboard:1-163](file://src/dashboard.html#L1-L163)

**Section sources**
- [main.rs:25-29](file://src/main.rs#L25-L29)
- [handlers.rs:71-87](file://src/handlers.rs#L71-L87)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)

## Conclusion
By combining structured tracing, targeted Redis inspections, connection pool monitoring, and robust profiling techniques, you can quickly diagnose misconfigurations, connectivity problems, and performance bottlenecks in the rate limiting service. The existing architecture supports effective observability and scaling; augment it with richer tracing spans and metrics to streamline troubleshooting across environments.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Profiling Workflows

#### CPU Flamegraph with cargo-flamegraph
- Build with debug symbols:
  - cargo build --release
- Generate flamegraph:
  - cargo flamegraph --bin rate-limiter -- --release
- Interpret:
  - Focus on top functions in evaluate path and Lua invocation overhead.

References:
- [Binary name](file://Cargo.toml:2-L3)

**Section sources**
- [Cargo.toml:2-3](file://Cargo.toml#L2-L3)

#### System-level Profiling with perf
- Record samples:
  - sudo perf record -g --call-graph dwarf ./target/release/rate-limiter
- Report:
  - perf report
- Correlate with traces and Redis latency.

[No sources needed since this section provides general guidance]

#### Memory Profiling
- Use heaptrack or jemalloc profiling:
  - Build with profiling features enabled.
  - Run under profiler and analyze allocations.
- Look for:
  - Large allocations in request handling.
  - Leaks in long-running processes.

[No sources needed since this section provides general guidance]

### Redis Query Reference Flowchart
```mermaid
flowchart TD
Start(["Request Entry"]) --> LoadCfg["Load ClientConfig from Redis"]
LoadCfg --> Algo{"Algorithm?"}
Algo --> |TokenBucket| TB["Invoke token_bucket.lua"]
Algo --> |SlidingWindow| SW["Invoke sliding_window.lua"]
TB --> Result["Compute allowed/remaining/reset"]
SW --> Result
Result --> Record["Record stats asynchronously"]
Record --> Respond["Return response with headers"]
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)