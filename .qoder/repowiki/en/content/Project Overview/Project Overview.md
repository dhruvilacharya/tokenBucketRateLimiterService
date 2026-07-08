# Project Overview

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
This project is a distributed rate limiter designed as a high-performance API throttling service for microservices. It provides real-time, per-client rate limiting using two algorithms: Token Bucket and Sliding Window. The service is implemented in async Rust with Axum, uses Redis for shared state and atomic evaluation via Lua scripts, and exposes an HTTP API for configuration, evaluation, health checks, and monitoring. A lightweight dashboard visualizes live statistics, and a load test demonstrates multi-instance behavior.

Key concepts used throughout this document align with the codebase terminology:
- rate limiter: the core component that evaluates whether a request should be allowed or denied based on client configuration and algorithm state stored in Redis.
- client configuration: the per-client settings (algorithm, limits, window size, refill rate) persisted in Redis and retrieved during evaluation.
- evaluation: the process of checking current usage against configured limits and returning an allow/deny decision along with remaining capacity and reset time.

The service is ideal for protecting APIs from abuse, shaping traffic to respect backend capacity, and providing observability into usage patterns across multiple instances sharing a single Redis backend.

## Project Structure
The repository follows a clear separation of concerns:
- Application entrypoint and routing setup
- Configuration management
- Rate limiting logic and Redis integration
- HTTP handlers for admin, evaluation, health, stats, and dashboard
- Data models and enums
- Stats collection and reporting
- Embedded Lua scripts for atomic operations
- Dashboard UI
- Build configuration and load testing script

```mermaid
graph TB
subgraph "Service"
A["main.rs<br/>App startup, Router, AppState"]
B["handlers.rs<br/>HTTP endpoints"]
C["rate_limit.rs<br/>RateLimiter"]
D["stats.rs<br/>StatsCollector"]
E["config.rs<br/>AppConfig, AppError"]
F["models.rs<br/>ClientConfig, AlgorithmType, etc."]
end
subgraph "Redis"
R1["token_bucket.lua"]
R2["sliding_window.lua"]
end
subgraph "Observability"
H["dashboard.html"]
end
A --> B
A --> C
A --> D
B --> C
B --> D
C --> R1
C --> R2
B --> H
```

**Diagram sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [rate_limit.rs:6-96](file://src/rate_limit.rs#L6-L96)
- [stats.rs:6-109](file://src/stats.rs#L6-L109)
- [config.rs:6-57](file://src/config.rs#L6-L57)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- Application state and server bootstrap:
  - Initializes tracing, loads AppConfig from environment, creates a Redis connection pool, constructs shared AppState containing the rate limiter and stats collector, and registers routes.
- Configuration:
  - Loads Redis URL, server address, and instance ID from environment variables with sensible defaults. Provides typed error responses for common failure modes.
- Rate limiter:
  - Encapsulates Redis-backed evaluation using embedded Lua scripts for Token Bucket and Sliding Window. Supports saving and retrieving client configuration.
- HTTP handlers:
  - Expose endpoints for configuring clients, evaluating requests, health checks, stats retrieval, and serving the dashboard.
- Models:
  - Define ClientConfig, EvaluateParams, RateLimitResult, and AlgorithmType used across the system.
- Stats collector:
  - Records request counts asynchronously and aggregates them using SCAN for non-blocking enumeration.

**Section sources**
- [main.rs:20-58](file://src/main.rs#L20-L58)
- [config.rs:6-57](file://src/config.rs#L6-L57)
- [rate_limit.rs:6-96](file://src/rate_limit.rs#L6-L96)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [stats.rs:6-109](file://src/stats.rs#L6-L109)

## Architecture Overview
The service runs multiple instances behind a load balancer if desired. All instances share a single Redis database for state, ensuring consistent enforcement across processes. Evaluation is performed atomically inside Redis using Lua scripts, eliminating race conditions and reducing latency by avoiding round-trip coordination.

```mermaid
sequenceDiagram
participant Client as "Client"
participant Axum as "Axum Router"
participant Handler as "evaluate handler"
participant Limiter as "RateLimiter"
participant Redis as "Redis + Lua Scripts"
participant Stats as "StatsCollector"
Client->>Axum : GET /evaluate?client_key=...
Axum->>Handler : invoke evaluate()
Handler->>Limiter : get_config(client_key)
Limiter-->>Handler : ClientConfig
Handler->>Limiter : evaluate(ClientConfig)
Limiter->>Redis : invoke Lua script (Token Bucket or Sliding Window)
Redis-->>Limiter : {allowed, remaining, reset}
Limiter-->>Handler : RateLimitResult
Handler->>Stats : record(client_key, allowed)
Handler-->>Client : 200/429 + X-RateLimit-* headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

## Detailed Component Analysis

### Rate Limiter and Algorithms
The rate limiter supports two strategies:
- Token Bucket: Allows bursts up to a configured limit and refills tokens at a steady rate. Ideal for smoothing traffic while permitting short spikes.
- Sliding Window: Counts requests within a moving time window. Suitable for strict per-window caps.

Both algorithms are executed atomically in Redis using Lua scripts, which ensures correctness under concurrent access and reduces network overhead.

```mermaid
flowchart TD
Start(["evaluate(config)"]) --> GetNow["Get current timestamp_ms"]
GetNow --> Choose{"Algorithm?"}
Choose --> |TokenBucket| TB["Run token_bucket.lua<br/>KEYS[1] = ratelimit:{client_key}<br/>ARGV = limit, refill_rate, now_ms"]
Choose --> |SlidingWindow| SW["Run sliding_window.lua<br/>KEYS[1] = ratelimit:{client_key}:window<br/>ARGV = limit, window_ms, now_ms"]
TB --> ParseTB["Parse result -> allowed, remaining"]
SW --> ParseSW["Parse result -> allowed, remaining"]
ParseTB --> ComputeResetTB["Compute reset epoch seconds"]
ParseSW --> ComputeResetSW["Compute reset epoch seconds"]
ComputeResetTB --> Result["Return RateLimitResult"]
ComputeResetSW --> Result
```

**Diagram sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [rate_limit.rs:6-96](file://src/rate_limit.rs#L6-L96)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### HTTP Handlers and API Surface
Endpoints:
- POST /admin/config: Create or update client configuration. Validates required fields per algorithm.
- GET /evaluate?client_key=: Evaluates a request against the client’s configuration and returns standard rate limit headers.
- GET /health: Health check including instance identification.
- GET /stats: Returns aggregated stats for all tracked clients.
- GET /dashboard: Serves a static HTML dashboard that polls /stats.

```mermaid
classDiagram
class Handlers {
+configure_client(State, Json(ClientConfig))
+evaluate(State, Query(EvaluateParams))
+health_check(State)
+get_stats(State)
+dashboard()
}
class RateLimiter {
+save_config(ClientConfig)
+get_config(client_key)
+evaluate(ClientConfig)
}
class StatsCollector {
+record(client_key, allowed)
+get_all_stats()
}
Handlers --> RateLimiter : "uses"
Handlers --> StatsCollector : "records & queries"
```

**Diagram sources**
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [stats.rs:16-109](file://src/stats.rs#L16-L109)

**Section sources**
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)

### Configuration Management
- Environment-driven configuration:
  - REDIS_URL, SERVER_ADDR, INSTANCE_ID with defaults.
- Client configuration model:
  - Per-client key, algorithm selection, limit, and algorithm-specific parameters (refill_rate for Token Bucket; window_seconds for Sliding Window).
- Validation:
  - Enforces positive limits and required fields depending on algorithm choice.

Practical examples:
- Protecting an API endpoint:
  - Configure a client with Token Bucket to cap burst traffic and smooth sustained load.
- Traffic shaping for batch jobs:
  - Use Sliding Window to enforce a strict number of calls per minute.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [models.rs:10-31](file://src/models.rs#L10-L31)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)

### Real-Time Monitoring and Dashboard
- Stats recording:
  - Asynchronous, fire-and-forget increments for total requests and denials per client, with TTLs to auto-expire stale data.
- Aggregation:
  - Non-blocking SCAN over keys matching stats:* and HGETALL to build a list of ClientStats.
- Dashboard:
  - Static HTML page polling /stats every few seconds and rendering a table with totals, allowed, denied, and deny percentage.

```mermaid
sequenceDiagram
participant Handler as "evaluate handler"
participant Stats as "StatsCollector.record"
participant Redis as "Redis"
Handler->>Stats : record(client_key, allowed)
Stats->>Redis : HINCRBY stats : {client_key} requests 1
alt denied
Stats->>Redis : HINCRBY stats : {client_key} denied 1
end
Stats->>Redis : EXPIRE stats : {client_key} 3600
```

**Diagram sources**
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [handlers.rs:49-49](file://src/handlers.rs#L49-L49)

**Section sources**
- [stats.rs:16-109](file://src/stats.rs#L16-L109)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

### Distributed Design and Microservices Integration
- Shared state via Redis:
  - Multiple service instances can coordinate around the same client configurations and counters without direct inter-process communication.
- Atomic evaluation:
  - Lua scripts ensure consistency even under high concurrency.
- Observability:
  - Health endpoint includes instance_id to identify nodes in logs and dashboards.
- Load testing:
  - k6 script demonstrates round-robin across multiple instances and validates both rate limiting behavior and stats capture.

```mermaid
graph TB
LB["Load Balancer"]
I1["Instance 1"]
I2["Instance 2"]
R["Redis Cluster"]
LB --> I1
LB --> I2
I1 --> R
I2 --> R
```

**Diagram sources**
- [main.rs:24-39](file://src/main.rs#L24-L39)
- [load_test.js:23-58](file://load_test.js#L23-L58)

**Section sources**
- [main.rs:24-39](file://src/main.rs#L24-L39)
- [load_test.js:23-58](file://load_test.js#L23-L58)

## Dependency Analysis
External dependencies and their roles:
- axum: HTTP framework and routing.
- tokio: Async runtime.
- redis and deadpool-redis: Redis client and connection pooling.
- serde/serde_json: Serialization for models and config.
- chrono: Time utilities for timestamps.
- dotenvy: Environment variable loading.
- tracing/tracing-subscriber: Structured logging.
- thiserror: Error type definitions.

```mermaid
graph LR
Cargo["Cargo.toml"] --> Axum["axum"]
Cargo --> Tokio["tokio"]
Cargo --> Redis["redis"]
Cargo --> Pool["deadpool-redis"]
Cargo --> Serde["serde + serde_json"]
Cargo --> Chrono["chrono"]
Cargo --> Dotenvy["dotenvy"]
Cargo --> Tracing["tracing + tracing-subscriber"]
Cargo --> ThisError["thiserror"]
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Performance Considerations
- Async Rust and Tokio:
  - Non-blocking I/O allows high throughput with minimal thread contention.
- Redis Lua scripts:
  - Atomic execution eliminates race conditions and reduces round trips, improving latency and consistency.
- Connection pooling:
  - deadpool-redis manages reusable connections, lowering handshake overhead.
- Fire-and-forget stats:
  - Stats recording is decoupled from the critical path to avoid impacting evaluation latency.
- Key expiration:
  - TTLs on rate limit and stats keys prevent unbounded growth and memory pressure.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and diagnostics:
- Redis connectivity:
  - Ensure REDIS_URL points to a reachable Redis instance. Health endpoint performs a PING to validate connectivity.
- Misconfigured client:
  - Validation errors return descriptive messages when required fields are missing or invalid.
- Missing client configuration:
  - Evaluation will fail if no configuration exists for the provided client_key.
- High denial rates:
  - Use the dashboard or /stats to inspect per-client deny percentages and adjust limits or windows accordingly.
- Instance identification:
  - Use the instance_id returned by /health to correlate logs and metrics across multiple deployments.

**Section sources**
- [config.rs:26-57](file://src/config.rs#L26-L57)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)

## Conclusion
This distributed rate limiter combines a modern async Rust stack with Redis-backed atomic evaluation to deliver scalable, consistent throttling for microservices. Its dual-algorithm support, real-time monitoring, and straightforward configuration make it suitable for API protection and traffic shaping. The design emphasizes low-latency evaluation, operational visibility, and horizontal scalability through shared state and connection pooling.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Practical Usage Examples
- API protection with Token Bucket:
  - Configure a client with a reasonable burst limit and refill rate to absorb short spikes while maintaining average throughput.
- Strict per-minute quotas with Sliding Window:
  - Set a fixed window duration and limit to cap calls precisely within each period.
- Multi-instance deployment:
  - Run multiple service instances behind a load balancer; they share Redis state so limits apply uniformly across instances.

[No sources needed since this section provides general guidance]