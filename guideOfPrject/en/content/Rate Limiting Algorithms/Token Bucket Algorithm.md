# Token Bucket Algorithm

<cite>
**Referenced Files in This Document**
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [rate_limit.rs](file://src/rate_limit.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [config.rs](file://src/config.rs)
- [main.rs](file://src/main.rs)
- [stats.rs](file://src/stats.rs)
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
This document explains the Token Bucket algorithm implementation used for rate limiting in this project. It covers the theoretical foundation, the Lua script that performs atomic token management in Redis, configuration parameters and their effects, mathematical formulas for token calculation and burst handling, concrete examples from the actual script (Redis key patterns, data structures, and operations), performance characteristics, and typical use cases where token bucket excels.

## Project Structure
The application is an asynchronous Rust service built with Axum that exposes HTTP endpoints to configure clients and evaluate rate limits. The core rate-limiting logic is implemented as a Lua script executed atomically inside Redis.

```mermaid
graph TB
subgraph "Rust Service"
A["main.rs<br/>Server bootstrap"]
B["handlers.rs<br/>HTTP handlers"]
C["rate_limit.rs<br/>RateLimiter + Lua scripts"]
D["models.rs<br/>Config/Result types"]
E["stats.rs<br/>StatsCollector"]
F["config.rs<br/>AppError mapping"]
end
subgraph "Redis"
R1["ratelimit:{client_key}<br/>Hash: tokens, last_refill_ts"]
R2["config:{client_key}<br/>JSON config"]
R3["stats:{client_key}<br/>Hash: requests, denied"]
end
A --> B
B --> C
C --> R1
B --> E
E --> R3
C --> R2
```

**Diagram sources**
- [main.rs:20-59](file://src/main.rs#L20-L59)
- [handlers.rs:13-69](file://src/handlers.rs#L13-L69)
- [rate_limit.rs:12-95](file://src/rate_limit.rs#L12-L95)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

**Section sources**
- [main.rs:20-59](file://src/main.rs#L20-L59)
- [handlers.rs:13-69](file://src/handlers.rs#L13-L69)
- [rate_limit.rs:12-95](file://src/rate_limit.rs#L12-L95)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

## Core Components
- Rate limiter integration: The Rust layer loads the Lua script at startup and invokes it per request evaluation.
- Lua token bucket script: Performs all state reads, refill calculations, consumption, persistence, and TTL updates atomically within Redis.
- Configuration model: Each client defines limit (bucket_size), refill_rate (tokens per second), and algorithm selection.
- HTTP interface: Exposes endpoints to configure clients and evaluate requests, returning standard rate limit headers.

Key responsibilities:
- Atomic token management in Redis via Lua.
- Thread-safe execution without contention across processes or threads.
- O(1) time complexity per evaluation due to single hash access and constant-time math.

**Section sources**
- [rate_limit.rs:17-25](file://src/rate_limit.rs#L17-L25)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [models.rs:10-19](file://src/models.rs#L10-L19)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)

## Architecture Overview
The system uses a thin Rust API layer over Redis. The critical path for rate limiting executes entirely inside Redis using a Lua script, ensuring atomicity and consistency under concurrency.

```mermaid
sequenceDiagram
participant Client as "Client App"
participant Handler as "handlers : : evaluate"
participant Limiter as "rate_limit : : RateLimiter.evaluate"
participant Redis as "Redis Server"
participant Script as "token_bucket.lua"
Client->>Handler : GET /evaluate?client_key=...
Handler->>Limiter : get_config(client_key)
Limiter-->>Handler : ClientConfig
Handler->>Limiter : evaluate(ClientConfig)
Limiter->>Redis : EVAL token_bucket.lua KEYS[1] ARGV[1..3]
Redis->>Script : Execute atomically
Script->>Redis : HGET/HSET/EXPIRE
Script-->>Redis : {allowed, remaining}
Redis-->>Limiter : Result
Limiter-->>Handler : RateLimitResult
Handler-->>Client : Response with X-RateLimit-* headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)

## Detailed Component Analysis

### Token Bucket Theory and Formulas
- Tokens are added at a constant refill_rate (tokens per second).
- Requests consume one token each if available; otherwise they are denied.
- The bucket has a maximum capacity equal to limit (bucket_size).
- Time-based refill ensures smooth traffic shaping while allowing bursts up to limit.

Mathematical model:
- Let t be current timestamp in milliseconds, t0 be last_refill_ts.
- Elapsed time Δt = t − t0 (ms).
- Tokens refilled since last update: ΔT = floor((Δt × refill_rate) / 1000).
- New tokens before capping: T' = min(limit, T + ΔT).
- If T' ≥ 1: allow request, set T'' = T' − 1, update last_refill_ts = t.
- Else: deny request, keep T' unchanged.

Burst behavior:
- Up to limit tokens can be consumed immediately after initialization or when the bucket is full, enabling controlled bursts.

Smoothness:
- Between bursts, tokens refill linearly at refill_rate, smoothing out sustained traffic.

**Section sources**
- [token_bucket.lua:25-47](file://src/scripts/token_bucket.lua#L25-L47)

### Lua Script Implementation Details
The Lua script implements the token bucket atomically in Redis:

- Input parameters:
  - KEYS[1]: Redis key for the client’s bucket (e.g., ratelimit:{client_key}).
  - ARGV[1]: limit (integer).
  - ARGV[2]: refill_rate (tokens per second, integer).
  - ARGV[3]: current_timestamp_ms (integer).

- Data structure:
  - Hash fields:
    - tokens: current number of tokens (float-like value stored as string).
    - last_refill_ts: last refill timestamp in milliseconds.

- Operations:
  - Read current tokens and last_refill_ts.
  - Initialize on first access: tokens = limit, last_refill_ts = current_ts_ms.
  - Compute elapsed_ms and new_tokens using integer arithmetic.
  - Cap tokens at limit.
  - If new_tokens ≥ 1: decrement by 1, persist updated tokens and last_refill_ts, set EXPIRE for idle eviction, return allowed and remaining.
  - Else: return denied and zero remaining.

- Return values:
  - Array of two integers: [allowed (1 or 0), remaining tokens].

- Key patterns:
  - Bucket key: ratelimit:{client_key}
  - Config key: config:{client_key}
  - Stats key: stats:{client_key}

- Atomicity:
  - All reads, writes, and TTL updates occur within a single EVAL call, preventing race conditions across concurrent clients.

Concrete example references:
- Redis key pattern and arguments: see [token_bucket.lua:3-8](file://src/scripts/token_bucket.lua#L3-L8)
- Hash fields and initialization: see [token_bucket.lua:15-23](file://src/scripts/token_bucket.lua#L15-L23)
- Refill calculation and cap: see [token_bucket.lua:25-32](file://src/scripts/token_bucket.lua#L25-L32)
- Consumption and persistence: see [token_bucket.lua:34-44](file://src/scripts/token_bucket.lua#L34-L44)
- Idle eviction TTL: see [token_bucket.lua:41-42](file://src/scripts/token_bucket.lua#L41-L42)

```mermaid
flowchart TD
Start(["Start"]) --> ReadState["Read 'tokens' and 'last_refill_ts' from hash"]
ReadState --> InitCheck{"Initialized?"}
InitCheck --> |No| Init["Set tokens=limit, last_refill_ts=current_ts_ms"]
InitCheck --> |Yes| CalcElapsed["elapsed_ms = current_ts_ms - last_refill_ts"]
Init --> CalcElapsed
CalcElapsed --> Refill["new_tokens = tokens + (elapsed_ms * refill_rate / 1000)"]
Refill --> Cap["if new_tokens > limit then new_tokens = limit"]
Cap --> CanConsume{"new_tokens >= 1 ?"}
CanConsume --> |Yes| Consume["new_tokens = new_tokens - 1"]
Consume --> Persist["HSET tokens, last_refill_ts"]
Persist --> Expire["EXPIRE key (idle eviction)"]
Expire --> Allow["Return {1, new_tokens}"]
CanConsume --> |No| Deny["Return {0, 0}"]
Allow --> End(["End"])
Deny --> End
```

**Diagram sources**
- [token_bucket.lua:15-47](file://src/scripts/token_bucket.lua#L15-L47)

**Section sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)

### Rust Integration and Configuration
- Script loading:
  - The Lua script is embedded at compile time and wrapped into a redis::Script object.
- Evaluation flow:
  - Build the bucket key as ratelimit:{client_key}.
  - Pass limit, refill_rate, and current time in milliseconds to the script.
  - Parse result to determine allowed status, remaining tokens, and reset time.
- Configuration storage:
  - Client configs are persisted as JSON under config:{client_key}.
- HTTP response:
  - Standard X-RateLimit-Limit, X-RateLimit-Remaining, and X-RateLimit-Reset headers are returned.

Configuration parameters:
- limit (bucket_size): Maximum burst capacity. Must be greater than zero.
- refill_rate (tokens per second): Constant refill speed. Required and must be greater than zero for token bucket.

Validation:
- The handler enforces positive limit and non-zero refill_rate for token bucket.

**Section sources**
- [rate_limit.rs:17-25](file://src/rate_limit.rs#L17-L25)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [models.rs:10-19](file://src/models.rs#L10-L19)

### Data Models and Types
- AlgorithmType: Enumerates supported algorithms (TokenBucket, SlidingWindow).
- ClientConfig: Holds client_key, algorithm, limit, optional window_seconds, and optional refill_rate.
- EvaluateParams: Query parameters for evaluation endpoint.
- RateLimitResult: Contains allowed flag, remaining tokens, and reset timestamp.

These types drive validation and response formatting.

**Section sources**
- [models.rs:1-39](file://src/models.rs#L1-L39)

### Error Handling and Health Checks
- AppError maps Redis and pool errors to appropriate HTTP statuses.
- Health check verifies Redis connectivity via PING.
- Stats recording is fire-and-forget; failures are logged but do not block request processing.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

## Dependency Analysis
High-level dependencies:
- main.rs wires Axum routes and initializes shared state including RateLimiter and StatsCollector.
- handlers.rs provides HTTP endpoints and integrates with RateLimiter and StatsCollector.
- rate_limit.rs encapsulates Redis interactions and Lua script invocation.
- models.rs defines shared data structures.
- config.rs centralizes error mapping and environment-driven configuration.
- stats.rs records usage metrics asynchronously.

```mermaid
classDiagram
class AppState {
+limiter : Arc~RateLimiter~
+stats : Arc~StatsCollector~
+instance_id : String
}
class RateLimiter {
+pool()
+new(pool)
+save_config(config)
+get_config(client_key)
+evaluate(config)
}
class StatsCollector {
+new(pool)
+record(client_key, allowed)
+get_all_stats()
}
class Handlers {
+configure_client()
+evaluate()
+health_check()
+get_stats()
+dashboard()
}
class Models {
<<types>>
}
AppState --> RateLimiter : "uses"
AppState --> StatsCollector : "uses"
Handlers --> RateLimiter : "calls"
Handlers --> StatsCollector : "records"
Handlers --> Models : "serializes/deserializes"
```

**Diagram sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [models.rs:1-39](file://src/models.rs#L1-L39)

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [models.rs:1-39](file://src/models.rs#L1-L39)

## Performance Considerations
- Time complexity: O(1) per evaluation due to fixed number of Redis operations (HGET/HSET/EXPIRE) within a single Lua script.
- Memory usage:
  - Per-client bucket state stored in a small Redis hash with two fields (tokens, last_refill_ts).
  - Config entries stored as JSON strings under config:{client_key}.
  - Stats entries stored as hashes with counters under stats:{client_key}, with TTLs to bound memory.
- Scalability benefits:
  - Centralized state in Redis eliminates multi-process/thread contention.
  - Lua execution ensures atomicity and avoids extra network round-trips.
  - Asynchronous stats recording prevents blocking hot paths.
- Idle eviction:
  - Bucket keys have a fixed TTL to automatically clean up inactive clients.
  - Stats keys also expire to prevent unbounded growth.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and remedies:
- Redis connectivity:
  - Ensure REDIS_URL is correctly configured.
  - Use /health endpoint to verify Redis reachability.
- Validation errors:
  - limit must be greater than zero.
  - refill_rate must be provided and greater than zero for token bucket.
- Unexpected denials:
  - Verify refill_rate and limit settings for the client.
  - Check whether recent traffic exceeded burst capacity.
- High latency:
  - Confirm Redis latency and network conditions.
  - Avoid excessive client keys; consider grouping where appropriate.
- Memory growth:
  - Monitor TTLs and ensure clients are properly cleaned up.
  - Review stats retention policies.

Operational tips:
- Inspect Redis keys:
  - Bucket: ratelimit:{client_key}
  - Config: config:{client_key}
  - Stats: stats:{client_key}
- Use /stats endpoint to review aggregated counts.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)

## Conclusion
The Token Bucket implementation leverages a compact Lua script executed atomically in Redis to provide thread-safe, low-latency rate limiting with burst tolerance and smooth traffic shaping. Configuration is straightforward with limit and refill_rate controlling burst capacity and steady-state throughput. The design achieves O(1) performance per request, scales horizontally through centralized state, and includes practical features like idle eviction and asynchronous stats collection.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### API Reference Summary
- Configure client:
  - Method: POST /admin/config
  - Body: ClientConfig (includes client_key, algorithm, limit, refill_rate for token bucket)
  - Behavior: Validates inputs and persists config under config:{client_key}
- Evaluate request:
  - Method: GET /evaluate?client_key=...
  - Headers: X-RateLimit-Limit, X-RateLimit-Remaining, X-RateLimit-Reset
  - Status: 200 OK if allowed, 429 Too Many Requests if denied
- Health check:
  - Method: GET /health
  - Returns instance_id and status
- Stats:
  - Method: GET /stats
  - Returns aggregated per-client statistics

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)

### Redis Key Patterns and Structures
- Bucket key: ratelimit:{client_key}
  - Fields: tokens, last_refill_ts
- Config key: config:{client_key}
  - Value: JSON-encoded ClientConfig
- Stats key: stats:{client_key}
  - Fields: requests, denied

**Section sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

### Mathematical Formulas Recap
- Δt = current_ts_ms − last_refill_ts
- ΔT = floor((Δt × refill_rate) / 1000)
- T' = min(limit, T + ΔT)
- If T' ≥ 1: allow, T'' = T' − 1
- Else: deny

**Section sources**
- [token_bucket.lua:25-47](file://src/scripts/token_bucket.lua#L25-L47)

### Dependencies and Runtime
- Axum for HTTP routing and request handling.
- Tokio for async runtime.
- Redis client with connection pooling for high-throughput operations.
- Serde/serde_json for serialization.
- Chrono for timestamps.

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [main.rs:20-59](file://src/main.rs#L20-L59)