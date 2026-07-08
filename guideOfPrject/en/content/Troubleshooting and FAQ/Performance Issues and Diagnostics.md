# Performance Issues and Diagnostics

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [config.rs](file://src/config.rs)
- [stats.rs](file://src/stats.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [dashboard.html](file://src/dashboard.html)
- [load_test.js](file://load_test.js)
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
This document provides a comprehensive guide to diagnosing and resolving performance issues in the rate limiting service. It focuses on high latency causes such as Redis connection pool exhaustion, Lua script execution bottlenecks, and memory usage patterns. It also documents monitoring techniques using built-in statistics endpoints and external APM tools, profiling strategies with Rust-specific tooling (cargo-flamegraph, perf), and optimization guidance for Redis operations and connection pools. Finally, it outlines common anti-patterns and their solutions, including request batching, cache warming, and resource cleanup procedures.

## Project Structure
The service is an Axum-based HTTP server that exposes configuration, evaluation, health, stats, and dashboard endpoints. Rate limiting logic is implemented via Redis-backed Lua scripts for atomicity and throughput. Statistics are recorded asynchronously and exposed via a scan-based endpoint.

```mermaid
graph TB
subgraph "Process"
Main["main.rs<br/>Server bootstrap"]
Handlers["handlers.rs<br/>HTTP routes"]
RL["rate_limit.rs<br/>RateLimiter"]
Stats["stats.rs<br/>StatsCollector"]
Models["models.rs<br/>Data types"]
Config["config.rs<br/>Config & errors"]
Dashboard["dashboard.html<br/>Web UI"]
end
subgraph "Redis"
Scripts["Lua scripts<br/>token_bucket.lua<br/>sliding_window.lua"]
end
Main --> Handlers
Handlers --> RL
Handlers --> Stats
RL --> Scripts
Stats --> Scripts
Handlers --> Dashboard
Handlers --> Models
Handlers --> Config
```

**Diagram sources**
- [main.rs:20-58](file://src/main.rs#L20-L58)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [rate_limit.rs:12-95](file://src/rate_limit.rs#L12-L95)
- [stats.rs:6-108](file://src/stats.rs#L6-L108)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:6-56](file://src/config.rs#L6-L56)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:20-58](file://src/main.rs#L20-L58)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [rate_limit.rs:12-95](file://src/rate_limit.rs#L12-L95)
- [stats.rs:6-108](file://src/stats.rs#L6-L108)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:6-56](file://src/config.rs#L6-L56)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Core Components
- Application state and routing: The main module initializes configuration, creates a Redis connection pool, constructs shared state, and registers HTTP routes.
- Rate limiter: Encapsulates Redis pool access and Lua script invocations for token bucket and sliding window algorithms.
- Statistics collector: Records per-client counters asynchronously and aggregates them via SCAN.
- Handlers: Implement configuration, evaluation, health checks, stats retrieval, and serve the dashboard.
- Data models: Define client configuration, evaluation parameters, results, and stats structures.
- Lua scripts: Provide atomic implementations for token bucket and sliding window algorithms.

Key responsibilities and interactions:
- Evaluation path: Handler fetches client config, calls RateLimiter.evaluate, records stats asynchronously, and returns headers and status.
- Stats path: Background tasks increment counters and set TTL; GET /stats scans keys and reads hashes.

**Section sources**
- [main.rs:20-58](file://src/main.rs#L20-L58)
- [rate_limit.rs:12-95](file://src/rate_limit.rs#L12-L95)
- [stats.rs:10-108](file://src/stats.rs#L10-L108)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Architecture Overview
The system follows a thin HTTP layer over a stateless rate limiting core backed by Redis. Atomic Lua scripts ensure correctness under concurrency. Stats are decoupled from the critical path using fire-and-forget background tasks.

```mermaid
sequenceDiagram
participant Client as "Client"
participant Axum as "Axum Router"
participant H as "handlers.evaluate"
participant RL as "RateLimiter.evaluate"
participant R as "Redis (Lua)"
participant S as "StatsCollector.record"
Client->>Axum : GET /evaluate?client_key=...
Axum->>H : invoke handler
H->>RL : get_config(client_key)
RL-->>H : ClientConfig
H->>RL : evaluate(ClientConfig)
RL->>R : invoke Lua script (atomic)
R-->>RL : {allowed, remaining, reset}
RL-->>H : RateLimitResult
H->>S : record(client_key, allowed) [fire-and-forget]
H-->>Client : 200/429 + X-RateLimit-* headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Rate Limiter (Token Bucket and Sliding Window)
- Token bucket algorithm uses a hash storing tokens and last refill timestamp, refills based on elapsed time, caps at limit, and decrements atomically.
- Sliding window algorithm maintains a sorted set of timestamps within a window, removes expired entries, counts current size, and adds new entry if under limit.

```mermaid
flowchart TD
Start(["Evaluate Request"]) --> FetchCfg["Fetch ClientConfig from Redis"]
FetchCfg --> ChooseAlg{"Algorithm?"}
ChooseAlg --> |TokenBucket| TB["Invoke token_bucket.lua"]
ChooseAlg --> |SlidingWindow| SW["Invoke sliding_window.lua"]
TB --> TBRes["Parse {allowed, remaining, reset}"]
SW --> SWRes["Parse {allowed, remaining, reset}"]
TBRes --> Record["Record stats (async)"]
SWRes --> Record
Record --> Return["Return response with headers"]
```

**Diagram sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [rate_limit.rs:12-95](file://src/rate_limit.rs#L12-L95)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Statistics Collector
- Asynchronous recording increments requests and denied counters and sets a one-hour TTL per client key.
- Aggregation uses SCAN to enumerate matching keys and HGETALL to read fields, returning a vector of client stats.

```mermaid
classDiagram
class StatsCollector {
-pool : Pool
+new(pool)
+record(client_key, allowed) void
+get_all_stats() Vec~ClientStats~
}
class ClientStats {
+client_key : String
+requests : u64
+denied : u64
}
StatsCollector --> ClientStats : "produces"
```

**Diagram sources**
- [stats.rs:6-108](file://src/stats.rs#L6-L108)
- [models.rs:33-39](file://src/models.rs#L33-L39)

**Section sources**
- [stats.rs:10-108](file://src/stats.rs#L10-L108)
- [models.rs:33-39](file://src/models.rs#L33-L39)

### HTTP Handlers and Endpoints
- Configuration: Validates inputs and persists client configuration to Redis.
- Evaluate: Retrieves configuration, evaluates rate limit, records stats, and returns appropriate status and headers.
- Health: Pings Redis and returns instance identity.
- Stats: Returns aggregated stats across clients.
- Dashboard: Serves a web UI polling /stats.

```mermaid
sequenceDiagram
participant C as "Client"
participant H as "handlers.get_stats"
participant S as "StatsCollector.get_all_stats"
participant R as "Redis"
C->>H : GET /stats
H->>S : get_all_stats()
S->>R : SCAN "stats : *" COUNT 100
R-->>S : cursor, keys[]
loop For each key
S->>R : HGETALL key
R-->>S : {requests, denied}
end
S-->>H : Vec<ClientStats>
H-->>C : JSON array
```

**Diagram sources**
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [stats.rs:60-108](file://src/stats.rs#L60-L108)

**Section sources**
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

### Configuration and Error Handling
- Configuration loads environment variables for Redis URL, server address, and instance ID.
- Errors map to appropriate HTTP statuses and JSON bodies.

**Section sources**
- [config.rs:6-56](file://src/config.rs#L6-L56)

## Dependency Analysis
The application depends on Axum for HTTP, Tokio for async runtime, redis and deadpool-redis for Redis connectivity, serde/serde_json for serialization, chrono for timestamps, dotenvy for env loading, tracing/tracing-subscriber for logging, and thiserror for error modeling.

```mermaid
graph LR
Cargo["Cargo.toml"]
Axum["axum"]
Tokio["tokio"]
Redis["redis"]
DP["deadpool-redis"]
Serde["serde + serde_json"]
Chrono["chrono"]
Dotenv["dotenvy"]
Tracing["tracing + tracing-subscriber"]
ThisErr["thiserror"]
Cargo --> Axum
Cargo --> Tokio
Cargo --> Redis
Cargo --> DP
Cargo --> Serde
Cargo --> Chrono
Cargo --> Dotenv
Cargo --> Tracing
Cargo --> ThisErr
```

**Diagram sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Performance Considerations

### High Latency Root Causes
- Redis connection pool exhaustion: If all connections are busy or the pool is too small, requests block waiting for a connection, increasing tail latencies.
- Lua script bottlenecks: Long-running or heavy Lua operations can block Redis single-threaded event loop, causing spikes across all keys.
- Memory pressure: Large or unbounded data structures (e.g., sliding window sets growing without eviction) increase memory usage and GC overhead.

### Monitoring Techniques
- Built-in endpoints:
  - /health: Confirms Redis connectivity and instance identity.
  - /stats: Aggregates per-client request/denied counts.
  - /dashboard: Web UI polling /stats every two seconds.
- External APM integration:
  - Use tracing spans around hot paths (evaluation, Redis commands).
  - Export metrics to Prometheus/OpenTelemetry collectors.
  - Correlate traces with Redis slowlog and latency metrics.

**Section sources**
- [handlers.rs:71-87](file://src/handlers.rs#L71-L87)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

### Profiling Strategies (Rust-specific)
- CPU profiling:
  - cargo flamegraph: Build with debug symbols and run flamegraph to identify hotspots in Lua invocation and parsing.
  - perf: Capture kernel-level profiles for I/O wait and syscalls related to Redis networking.
- Memory profiling:
  - heaptrack or jemalloc profiling to detect allocations in request handling and Redis responses.
- Network and Redis:
  - Monitor Redis latency and slowlog; correlate with application-side p95/p99 latency.
  - Track deadpool-redis pool utilization and queue depth.

[No sources needed since this section provides general guidance]

### Identifying Slow Queries and Optimizing Redis Operations
- Token bucket:
  - Uses HGET/HSET/EXPIRE; ensure TTL is reasonable and not excessively large.
  - Avoid unnecessary serialization/deserialization outside hot path.
- Sliding window:
  - ZREMRANGEBYSCORE + ZCARD + ZADD + PEXPIRE; ensure window sizes and limits keep sets bounded.
  - Tune COUNT in SCAN for stats aggregation to balance throughput and latency.
- Key design:
  - Keep keys short and consistent to reduce network payload and improve locality.
  - Use PEXPIRE/EXPIRE appropriately to prevent unbounded growth.

**Section sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [stats.rs:60-108](file://src/stats.rs#L60-L108)

### Tuning Connection Pool Settings
- Deadpool-redis pool sizing:
  - Increase max_size to match expected concurrent evaluations.
  - Adjust timeout and idle_timeout to reclaim stale connections.
- Redis server tuning:
  - Ensure adequate memory and maxclients settings.
  - Enable slowlog and monitor latency percentiles.

**Section sources**
- [main.rs:31-36](file://src/main.rs#L31-L36)

### Common Anti-Patterns and Solutions
- Anti-pattern: Blocking synchronous work in async handlers.
  - Solution: Offload non-critical work (like stats recording) to background tasks.
- Anti-pattern: Unbounded data structures.
  - Solution: Enforce TTLs and cap sizes (e.g., sliding window duration and limit).
- Anti-pattern: Excessive per-request serialization.
  - Solution: Minimize JSON payloads and reuse buffers where possible.
- Anti-pattern: Hot-path blocking on Redis.
  - Solution: Batch operations when feasible and use Lua scripts for atomic multi-command sequences.

**Section sources**
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Troubleshooting Guide

### Symptoms and Diagnostics
- Elevated p95/p99 latency:
  - Check Redis slowlog and application tracing spans around evaluate.
  - Inspect deadpool-redis pool metrics for contention.
- Intermittent 503 Service Unavailable:
  - Indicates pool errors; verify pool size and timeouts.
- High memory usage:
  - Inspect Redis keyspace growth; ensure TTLs are applied.
  - Profile process memory to find allocation hotspots.

### Actionable Steps
- Validate health and connectivity:
  - Call /health to confirm Redis reachability and instance identity.
- Review stats:
  - Use /stats and /dashboard to observe deny rates and traffic distribution.
- Load test:
  - Run load_test.js to reproduce bursts and validate thresholds.
- Profile:
  - Use cargo-flamegraph and perf to pinpoint hotspots.
- Optimize:
  - Tune deadpool-redis pool size and timeouts.
  - Reduce Lua complexity and minimize round-trips.
  - Ensure proper TTLs and key expiration.

**Section sources**
- [handlers.rs:71-87](file://src/handlers.rs#L71-L87)
- [load_test.js:1-143](file://load_test.js#L1-L143)

## Conclusion
High latency in the rate limiter typically stems from Redis connection pool saturation, Lua script contention, or unbounded memory growth. By leveraging built-in endpoints (/health, /stats, /dashboard), integrating APM, and applying Rust-native profiling tools, you can quickly identify bottlenecks. Optimize by tuning connection pools, ensuring bounded data structures, minimizing serialization overhead, and keeping Lua scripts efficient. Adopting these practices will stabilize latency and improve throughput under bursty workloads.

## Appendices

### API Reference Summary
- POST /admin/config: Configure client rate limit rules.
- GET /evaluate?client_key=: Evaluate rate limit and return headers.
- GET /health: Health check with instance identity.
- GET /stats: Aggregate per-client stats.
- GET /dashboard: Web UI for live stats.

**Section sources**
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)

### Load Testing
- Use k6 script to simulate bursts and mixed algorithms, verifying thresholds and stats capture.

**Section sources**
- [load_test.js:1-143](file://load_test.js#L1-L143)