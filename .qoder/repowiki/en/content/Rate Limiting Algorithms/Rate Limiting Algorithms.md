# Rate Limiting Algorithms

<cite>
**Referenced Files in This Document**
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [rate_limit.rs](file://src/rate_limit.rs)
- [models.rs](file://src/models.rs)
- [handlers.rs](file://src/handlers.rs)
- [config.rs](file://src/config.rs)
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
This document explains the rate limiting algorithms implemented in this project, focusing on:
- Token Bucket algorithm: concept, configuration parameters (bucket_size and refill_rate), performance characteristics, and use cases.
- Sliding Window algorithm: mathematical foundation, window size configuration, precision trade-offs, and memory usage patterns.
- A unified interface pattern that allows switching between algorithms without changing calling code.
- Distributed consistency guarantees provided by Redis Lua scripts.
- Performance implications, scalability considerations, and migration strategies between algorithms.

The implementation uses atomic Redis Lua scripts to ensure correctness under concurrency and distributed access.

## Project Structure
The rate limiting logic is split into:
- Lua scripts for atomic operations in Redis
- Rust module that loads and executes these scripts
- Models and handlers that configure clients and evaluate requests

```mermaid
graph TB
subgraph "Rust Application"
H["handlers.rs"]
RL["rate_limit.rs"]
M["models.rs"]
C["config.rs"]
end
subgraph "Redis"
TBLUA["scripts/token_bucket.lua"]
SWLUA["scripts/sliding_window.lua"]
end
H --> RL
RL --> TBLUA
RL --> SWLUA
RL --> M
H --> M
C -.-> RL
```

**Diagram sources**
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Core Components
- Unified evaluation entry point: a single method selects the algorithm based on configuration and returns a consistent result shape.
- Algorithm selection via an enum type and optional per-algorithm parameters.
- Atomic execution of Lua scripts in Redis ensures linearizable behavior across instances.

Key responsibilities:
- Configuration validation and persistence
- Time source acquisition and parameter mapping
- Script invocation and response normalization
- Header population for API consumers

**Section sources**
- [rate_limit.rs:12-96](file://src/rate_limit.rs#L12-L96)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [handlers.rs:13-69](file://src/handlers.rs#L13-L69)

## Architecture Overview
The system exposes endpoints to configure client limits and evaluate requests. The evaluator delegates to the appropriate Lua script stored in Redis.

```mermaid
sequenceDiagram
participant Client as "Client"
participant Handler as "handlers.rs"
participant Limiter as "rate_limit.rs"
participant Redis as "Redis Server"
participant TB as "token_bucket.lua"
participant SW as "sliding_window.lua"
Client->>Handler : "GET /evaluate?client_key=..."
Handler->>Limiter : "get_config(client_key)"
Limiter-->>Handler : "ClientConfig"
Handler->>Limiter : "evaluate(ClientConfig)"
alt Algorithm == TokenBucket
Limiter->>Redis : "EVAL token_bucket.lua KEYS[1] ARGV[1..3]"
Redis->>TB : "Execute Lua atomically"
TB-->>Redis : "{allowed, remaining}"
Redis-->>Limiter : "Result"
else Algorithm == SlidingWindow
Limiter->>Redis : "EVAL sliding_window.lua KEYS[1] ARGV[1..3]"
Redis->>SW : "Execute Lua atomically"
SW-->>Redis : "{allowed, remaining}"
Redis-->>Limiter : "Result"
end
Limiter-->>Handler : "RateLimitResult"
Handler-->>Client : "HTTP status + X-RateLimit-* headers"
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Token Bucket Algorithm
Concept theory
- Maintains a bucket with a maximum capacity (bucket_size). Each request consumes one token if available. Tokens are refilled at a constant rate (refill_rate tokens per second). If the bucket is empty, requests are denied until tokens are refilled.

Configuration parameters
- bucket_size: Maximum burst capacity; corresponds to limit in the script arguments.
- refill_rate: Number of tokens added per second; passed as refill_rate argument.
- Time source: Current timestamp in milliseconds is supplied from the application.

Data model and Redis state
- Key format: ratelimit:{client_key}
- Hash fields:
  - tokens: current number of tokens (float-like value represented as integer arithmetic scaled by time)
  - last_refill_ts: last update timestamp in milliseconds
- TTL: Fixed expiration for idle keys to prevent unbounded growth.

Algorithm flow
- Read current tokens and last_refill_ts.
- Initialize bucket on first access with full tokens and current timestamp.
- Compute elapsed time since last refill and add new_tokens = elapsed_ms * refill_rate / 1000.
- Cap tokens at bucket_size.
- If tokens >= 1, decrement by 1, persist updated tokens and last_refill_ts, set TTL, return allowed with remaining tokens.
- Otherwise deny and return zero remaining.

Performance characteristics
- Time complexity: O(1) per request due to hash reads/writes and simple arithmetic.
- Memory usage: Constant per client key (two fields plus TTL metadata).
- Precision: Integer arithmetic only; fractional tokens are implicitly handled by accumulation over time. Small refill rates or very short intervals may round down to zero tokens per step.

Use case scenarios
- Bursty traffic with smooth long-term throughput control.
- APIs where occasional spikes are acceptable but average rate must be constrained.
- Systems requiring predictable steady-state throughput with limited burst tolerance.

Atomicity and distributed consistency
- All read-modify-write steps occur within a single Lua script executed atomically by Redis, ensuring linearizable behavior even under concurrent access from multiple application instances.

Example Redis operations used
- Hash get/set for tokens and last_refill_ts
- EXPIRE for idle key eviction

**Section sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [rate_limit.rs:58-75](file://src/rate_limit.rs#L58-L75)
- [handlers.rs:21-28](file://src/handlers.rs#L21-L28)

#### Token Bucket Flowchart
```mermaid
flowchart TD
Start(["Entry"]) --> ReadState["Read 'tokens' and 'last_refill_ts' from hash"]
ReadState --> InitCheck{"Initialized?"}
InitCheck --> |No| Init["Set tokens=limit<br/>last_refill_ts=current_ts_ms"]
InitCheck --> |Yes| CalcElapsed["elapsed_ms = current_ts_ms - last_refill_ts"]
Init --> CalcElapsed
CalcElapsed --> AddTokens["new_tokens = tokens + (elapsed_ms * refill_rate / 1000)"]
AddTokens --> Cap["Cap new_tokens at limit"]
Cap --> CanConsume{"new_tokens >= 1?"}
CanConsume --> |Yes| Consume["new_tokens = new_tokens - 1"]
Consume --> Persist["HSET tokens=new_tokens, last_refill_ts=current_ts_ms"]
Persist --> Expire["EXPIRE key (idle eviction)"]
Expire --> ReturnAllow["Return {allowed=1, remaining=new_tokens}"]
CanConsume --> |No| ReturnDeny["Return {allowed=0, remaining=0}"]
ReturnAllow --> End(["Exit"])
ReturnDeny --> End
```

**Diagram sources**
- [token_bucket.lua:15-47](file://src/scripts/token_bucket.lua#L15-L47)

### Sliding Window Algorithm
Mathematical foundation
- Tracks individual request timestamps within a moving time window of fixed duration (window_size_ms). A request is allowed if the count of timestamps within the current window is below the configured limit.

Configuration parameters
- limit: Maximum number of requests allowed in the window.
- window_seconds: Window duration in seconds; converted to milliseconds before passing to the script.
- Time source: Current timestamp in milliseconds is supplied from the application.

Data model and Redis state
- Key format: ratelimit:{client_key}:window
- Data structure: Sorted set where:
  - score = request timestamp in milliseconds
  - member = unique identifier composed of timestamp and current count to avoid collisions
- TTL: Set equal to window_size_ms to automatically expire old entries.

Algorithm flow
- Compute window_start = current_ts_ms - window_size_ms.
- Remove all members with scores less than or equal to window_start.
- Count remaining members in the sorted set.
- If count < limit:
  - Create a unique member using current timestamp and current count.
  - Add member with score = current_ts_ms.
  - Set PEXPIRE key to window_size_ms.
  - Return allowed with remaining = limit - count - 1.
- Else deny and return zero remaining.

Precision trade-offs
- Exact counting within the window provides precise enforcement.
- Requires storing one entry per request within the window; memory grows linearly with request volume during the window.

Memory usage patterns
- One sorted set entry per allowed request in the active window.
- Entries expire after window_size_ms, so memory usage depends on request rate and window length.

Performance characteristics
- Time complexity: O(log N) for ZADD and ZCARD, where N is the number of entries in the window.
- Cleanup cost: ZREMRANGEBYSCORE removes expired entries; cost proportional to number of removed entries.

Use case scenarios
- Strict rate limits over fixed windows (e.g., “no more than N requests per minute”).
- Scenarios requiring exact counts rather than smoothed averages.
- When precise enforcement is more important than minimal memory overhead.

Atomicity and distributed consistency
- All operations (cleanup, count, add, TTL) run inside a single Lua script, guaranteeing atomicity and preventing race conditions across instances.

Example Redis operations used
- ZREMRANGEBYSCORE to prune expired entries
- ZCARD to count entries in the window
- ZADD to insert new request
- PEXPIRE to set TTL aligned with window duration

**Section sources**
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [rate_limit.rs:76-92](file://src/rate_limit.rs#L76-L92)
- [handlers.rs:29-36](file://src/handlers.rs#L29-L36)

#### Sliding Window Flowchart
```mermaid
flowchart TD
Start(["Entry"]) --> ComputeStart["window_start = current_ts_ms - window_size_ms"]
ComputeStart --> Prune["ZREMRANGEBYSCORE key '-inf' window_start"]
Prune --> Count["count = ZCARD key"]
Count --> UnderLimit{"count < limit?"}
UnderLimit --> |Yes| Member["member = current_ts_ms ':' count"]
Member --> Add["ZADD key current_ts_ms member"]
Add --> Expire["PEXPIRE key window_size_ms"]
Expire --> Allow["Return {allowed=1, remaining=limit-count-1}"]
UnderLimit --> |No| Deny["Return {allowed=0, remaining=0}"]
Allow --> End(["Exit"])
Deny --> End
```

**Diagram sources**
- [sliding_window.lua:15-38](file://src/scripts/sliding_window.lua#L15-L38)

### Unified Interface Pattern
The application exposes a single evaluation path that abstracts away algorithm differences:
- Configuration includes an algorithm selector and algorithm-specific parameters.
- The evaluator maps configuration to script arguments and normalizes results into a common response shape.
- Handlers remain unchanged when switching algorithms; only configuration changes.

Benefits
- Zero-code changes to callers when swapping algorithms.
- Centralized validation and error handling.
- Consistent HTTP headers and response semantics.

**Section sources**
- [models.rs:3-19](file://src/models.rs#L3-L19)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [handlers.rs:13-69](file://src/handlers.rs#L13-L69)

## Dependency Analysis
External dependencies relevant to rate limiting:
- Redis client and connection pooling for executing Lua scripts efficiently.
- Chrono for millisecond timestamps.
- Serde/JSON for configuration serialization.

```mermaid
graph LR
RL["rate_limit.rs"] --> RCL["redis crate"]
RL --> DP["deadpool-redis"]
RL --> CH["chrono"]
RL --> SERDE["serde_json"]
RL --> MODEL["models.rs"]
RL --> LUA_TB["token_bucket.lua"]
RL --> LUA_SW["sliding_window.lua"]
```

**Diagram sources**
- [rate_limit.rs:1-25](file://src/rate_limit.rs#L1-L25)
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

**Section sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [rate_limit.rs:1-25](file://src/rate_limit.rs#L1-L25)

## Performance Considerations
Token Bucket
- Pros:
  - O(1) per request; minimal CPU and I/O.
  - Constant memory per client.
  - Smooths bursts while enforcing average rate.
- Cons:
  - Approximate enforcement due to integer arithmetic; small refill rates may undercount tokens per step.
  - Reset calculation assumes continuous refill; actual reset depends on consumption pattern.

Sliding Window
- Pros:
  - Exact enforcement within the window.
  - Predictable behavior for strict quotas.
- Cons:
  - O(log N) per request; higher CPU and network overhead.
  - Memory usage scales with request volume during the window.
  - Cleanup cost increases with high churn.

Distributed consistency
- Both algorithms execute entirely within Redis Lua scripts, which are atomic and non-preemptive. This guarantees:
  - Linearizable reads and writes across all application instances.
  - No lost updates or double-counting under concurrent access.

Scalability tips
- Prefer Token Bucket for high-throughput services with moderate burst tolerance.
- Use Sliding Window when strict per-window enforcement is required and request volumes are manageable.
- Tune window_seconds and bucket_size/refill_rate to balance accuracy and resource usage.
- Monitor Redis latency and memory to detect hotspots.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and remedies
- Validation errors:
  - Token Bucket requires refill_rate > 0.
  - Sliding Window requires window_seconds > 0.
  - Ensure limit > 0.
- Redis connectivity:
  - Pool or Redis errors surface as service unavailable or internal server errors.
  - Health check endpoint can verify Redis reachability.
- Unexpected resets:
  - Token Bucket reset estimation depends on limit and refill_rate; actual reset varies with consumption.
  - Sliding Window reset aligns with window_seconds.

Operational checks
- Inspect Redis keys:
  - Token Bucket: ratelimit:{client_key} (hash with tokens and last_refill_ts).
  - Sliding Window: ratelimit:{client_key}:window (sorted set with timestamp-scored entries).
- Verify TTLs:
  - Token Bucket uses a fixed TTL for idle eviction.
  - Sliding Window sets TTL equal to window duration.

**Section sources**
- [handlers.rs:17-36](file://src/handlers.rs#L17-L36)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [token_bucket.lua:41-43](file://src/scripts/token_bucket.lua#L41-L43)
- [sliding_window.lua:32-33](file://src/scripts/sliding_window.lua#L32-L33)

## Conclusion
This implementation provides two complementary rate limiting strategies backed by atomic Redis Lua scripts:
- Token Bucket offers efficient, low-memory smoothing with bounded bursts.
- Sliding Window delivers precise enforcement at the cost of higher memory and CPU.

A unified interface enables seamless algorithm switching through configuration alone. For most high-throughput systems, Token Bucket is preferred; for strict quotas, Sliding Window is appropriate. Migration between algorithms should consider parameter equivalence, header semantics, and operational monitoring.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Decision Matrix: Choosing an Algorithm
- Choose Token Bucket when:
  - You need O(1) performance and constant memory.
  - Bursts are acceptable but average rate must be controlled.
  - You prefer simpler configuration with limit and refill_rate.
- Choose Sliding Window when:
  - You require exact counts within a fixed window.
  - Regulatory or business rules mandate strict per-window limits.
  - Request volume and window size keep memory and CPU within acceptable bounds.

[No sources needed since this section provides general guidance]

### Configuration Examples and Migration Strategies
- Token Bucket configuration fields:
  - client_key: Unique identifier for the client.
  - algorithm: token_bucket.
  - limit: bucket_size (maximum burst capacity).
  - refill_rate: tokens per second.
- Sliding Window configuration fields:
  - client_key: Unique identifier for the client.
  - algorithm: sliding_window.
  - limit: maximum requests per window.
  - window_seconds: window duration in seconds.

Migration strategy
- From Token Bucket to Sliding Window:
  - Map limit to the same numeric cap.
  - Choose window_seconds to approximate the effective rate (e.g., window_seconds such that limit/window_seconds ≈ refill_rate).
  - Validate that memory usage remains acceptable under peak load.
- From Sliding Window to Token Bucket:
  - Derive refill_rate ≈ limit/window_seconds.
  - Set bucket_size to desired burst allowance (often equal to limit).
  - Observe behavior under burst patterns and adjust accordingly.

Note: These mappings are guidelines; always validate with load tests and monitor Redis metrics.

**Section sources**
- [models.rs:10-19](file://src/models.rs#L10-L19)
- [handlers.rs:21-36](file://src/handlers.rs#L21-L36)
- [rate_limit.rs:58-92](file://src/rate_limit.rs#L58-L92)