# Lua Script Implementation

<cite>
**Referenced Files in This Document**
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [rate_limit.rs](file://src/rate_limit.rs)
- [models.rs](file://src/models.rs)
- [config.rs](file://src/config.rs)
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
This document explains the Lua script implementation for rate limiting, focusing on two atomic algorithms: Token Bucket and Sliding Window. It details how each script is parameterized, what it returns, and how internal logic performs consistent, distributed rate limiting using Redis. The document also covers Redis command usage, error handling patterns, performance considerations, debugging techniques, and migration strategies when updating script logic.

## Project Structure
The Lua scripts are embedded at compile time into the Rust application and executed atomically against a shared Redis instance. The Rust layer prepares parameters (keys, limits, timestamps), invokes the scripts, and maps results to application responses.

```mermaid
graph TB
subgraph "Rust Application"
RL["RateLimiter<br/>rate_limit.rs"]
M["Models<br/>models.rs"]
Cfg["Config & Errors<br/>config.rs"]
end
subgraph "Redis"
RBucket["Hash Key<br/>ratelimit:{client_key}"]
RWindow["Sorted Set Key<br/>ratelimit:{client_key}:window"]
end
subgraph "Lua Scripts"
TB["Token Bucket Script<br/>token_bucket.lua"]
SW["Sliding Window Script<br/>sliding_window.lua"]
end
RL --> TB
RL --> SW
TB --> RBucket
SW --> RWindow
RL --> M
RL --> Cfg
```

**Diagram sources**
- [rate_limit.rs:17-25](file://src/rate_limit.rs#L17-L25)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:1-57](file://src/config.rs#L1-L57)

## Core Components
- Token Bucket Lua script: Implements an atomic token bucket algorithm with refill based on elapsed milliseconds and integer arithmetic.
- Sliding Window Lua script: Implements an atomic sliding window counter using a sorted set of request timestamps.
- Rate limiter integration: Rust code loads both scripts, constructs keys and arguments, executes them atomically, and interprets results.

Key responsibilities:
- Maintain per-client state in Redis via deterministic key naming.
- Ensure atomicity by executing all read-modify-write operations within a single Lua invocation.
- Provide remaining capacity and reset time back to the caller.

**Section sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [rate_limit.rs:17-25](file://src/rate_limit.rs#L17-L25)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)

## Architecture Overview
The system uses Redis as a shared state store. Each client has a dedicated key space for its rate limit state. The Rust application computes current time in milliseconds and passes it to the Lua scripts. Because Redis executes Lua scripts atomically, there is no race condition between concurrent requests from multiple instances.

```mermaid
sequenceDiagram
participant App as "Rust App"
participant RL as "RateLimiter"
participant Redis as "Redis Server"
participant LuaTB as "Token Bucket Script"
participant LuaSW as "Sliding Window Script"
App->>RL : evaluate(config)
RL->>RL : compute now_ms
alt Algorithm = TokenBucket
RL->>Redis : EVAL token_bucket.lua KEYS[1] ARGV[1..3]
Redis->>LuaTB : execute atomically
LuaTB-->>Redis : {allowed, remaining}
Redis-->>RL : result
else Algorithm = SlidingWindow
RL->>Redis : EVAL sliding_window.lua KEYS[1] ARGV[1..3]
Redis->>LuaSW : execute atomically
LuaSW-->>Redis : {allowed, remaining}
Redis-->>RL : result
end
RL-->>App : RateLimitResult{allowed, remaining, reset}
```

**Diagram sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Token Bucket Script
Purpose:
- Enforce a burst limit and a steady refill rate per client.
- Use millisecond precision for refill calculations while keeping integer arithmetic.

Parameters:
- KEYS[1]: Client bucket key (e.g., "ratelimit:{client_key}")
- ARGV[1]: limit (max tokens/burst capacity)
- ARGV[2]: refill_rate (tokens per second)
- ARGV[3]: current_timestamp_ms (milliseconds since epoch)

Return values:
- Array of two integers:
  - allowed: 1 if request permitted, 0 otherwise
  - remaining: number of tokens left after processing

Internal logic:
- Read current tokens and last_refill_ts from a hash.
- Initialize to full capacity if missing.
- Compute elapsed_ms and new_tokens using integer math: tokens + (elapsed_ms * refill_rate / 1000).
- Cap tokens at limit.
- If tokens >= 1, decrement by one, persist updated tokens and last_refill_ts, set TTL, return allowed=1 and remaining.
- Otherwise, return allowed=0 and remaining=0.

Redis commands used:
- HGET: read tokens and last_refill_ts
- HSET: update tokens and last_refill_ts
- EXPIRE: set fixed TTL for idle eviction

Atomicity and consistency:
- All reads and writes occur inside a single Lua execution, ensuring no interleaving across distributed instances.

Edge cases and behavior:
- Missing state initializes to full capacity and sets last_refill_ts to current time.
- Refill uses integer division; fractional tokens are discarded, preventing over-refill.
- Fixed TTL evicts stale keys even if not actively used.

```mermaid
flowchart TD
Start(["Entry"]) --> ReadState["Read 'tokens' and 'last_refill_ts' from hash"]
ReadState --> InitCheck{"Both fields present?"}
InitCheck --> |No| Init["Initialize tokens=limit,<br/>last_refill_ts=current_ts_ms"]
InitCheck --> |Yes| CalcElapsed["elapsed_ms = current_ts_ms - last_refill_ts"]
Init --> CalcElapsed
CalcElapsed --> Refill["new_tokens = tokens + (elapsed_ms * refill_rate / 1000)"]
Refill --> Cap["Cap new_tokens at limit"]
Cap --> CanConsume{"new_tokens >= 1?"}
CanConsume --> |Yes| Consume["new_tokens = new_tokens - 1"]
Consume --> Persist["HSET tokens and last_refill_ts"]
Persist --> Expire["EXPIRE key (fixed TTL)"]
Expire --> ReturnAllow["Return {1, remaining}"]
CanConsume --> |No| ReturnDeny["Return {0, 0}"]
ReturnAllow --> End(["Exit"])
ReturnDeny --> End
```

**Diagram sources**
- [token_bucket.lua:15-47](file://src/scripts/token_bucket.lua#L15-L47)

**Section sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [rate_limit.rs:59-75](file://src/rate_limit.rs#L59-L75)

### Sliding Window Script
Purpose:
- Count requests within a moving time window using a sorted set of timestamps.

Parameters:
- KEYS[1]: Client window key (e.g., "ratelimit:{client_key}:window")
- ARGV[1]: limit (maximum requests allowed in the window)
- ARGV[2]: window_size_ms (window duration in milliseconds)
- ARGV[3]: current_timestamp_ms (milliseconds since epoch)

Return values:
- Array of two integers:
  - allowed: 1 if under limit, 0 otherwise
  - remaining: number of additional requests allowed in this window

Internal logic:
- Compute window_start = current_ts_ms - window_size_ms.
- Remove expired entries outside the window using score range removal.
- Count remaining entries in the window.
- If count < limit:
  - Create a unique member combining timestamp and current count.
  - Add entry with score=current_ts_ms.
  - Set TTL equal to window_size_ms.
  - Return allowed=1 and remaining = limit - count - 1.
- Else return allowed=0 and remaining=0.

Redis commands used:
- ZREMRANGEBYSCORE: remove entries older than window_start
- ZCARD: count entries in the window
- ZADD: add new request with timestamp as score
- PEXPIRE: set TTL in milliseconds equal to window size

Atomicity and consistency:
- Entire window cleanup, counting, and insertion happen atomically, preventing double-counting or missed deletions across instances.

Edge cases and behavior:
- Unique members avoid duplicate scores causing collisions.
- TTL ensures automatic cleanup of the entire window after expiration.

```mermaid
flowchart TD
Start(["Entry"]) --> CalcStart["window_start = current_ts_ms - window_size_ms"]
CalcStart --> Cleanup["Remove entries with score <= window_start"]
Cleanup --> Count["count = ZCARD(key)"]
Count --> UnderLimit{"count < limit?"}
UnderLimit --> |Yes| Member["member = current_ts_ms : count"]
Member --> Add["ZADD key score=current_ts_ms member"]
Add --> Expire["PEXPIRE key = window_size_ms"]
Expire --> ReturnAllow["Return {1, limit - count - 1}"]
UnderLimit --> |No| ReturnDeny["Return {0, 0}"]
ReturnAllow --> End(["Exit"])
ReturnDeny --> End
```

**Diagram sources**
- [sliding_window.lua:15-38](file://src/scripts/sliding_window.lua#L15-L38)

**Section sources**
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [rate_limit.rs:76-92](file://src/rate_limit.rs#L76-L92)

### Integration Details and Data Flow
- Key construction:
  - Token Bucket: "ratelimit:{client_key}"
  - Sliding Window: "ratelimit:{client_key}:window"
- Time source:
  - Current time is computed in Rust and passed as milliseconds to ensure consistent ordering and refill calculations.
- Result mapping:
  - Allowed flag and remaining capacity are extracted from the returned array.
  - Reset time is derived differently per algorithm:
    - Token Bucket: seconds until bucket would be full again based on limit/refill_rate.
    - Sliding Window: seconds until the current window expires.

```mermaid
classDiagram
class RateLimiter {
+pool()
+new(pool)
+save_config(config)
+get_config(client_key)
+evaluate(config)
}
class ClientConfig {
+client_key
+algorithm
+limit
+window_seconds
+refill_rate
}
class RateLimitResult {
+allowed
+remaining
+reset
}
class TokenBucketScript {
+KEYS[1]
+ARGV[1..3]
+returns {allowed, remaining}
}
class SlidingWindowScript {
+KEYS[1]
+ARGV[1..3]
+returns {allowed, remaining}
}
RateLimiter --> TokenBucketScript : "invokes"
RateLimiter --> SlidingWindowScript : "invokes"
RateLimiter --> ClientConfig : "reads"
RateLimiter --> RateLimitResult : "produces"
```

**Diagram sources**
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [models.rs:10-31](file://src/models.rs#L10-L31)

## Dependency Analysis
- Lua scripts depend only on Redis commands exposed by the Lua environment. They do not import external modules.
- Rust code depends on:
  - Redis client library for scripting and async execution.
  - Configuration module for error types and response formatting.
  - Models for configuration and result structures.

```mermaid
graph LR
TB["token_bucket.lua"] --> Redis["Redis Commands"]
SW["sliding_window.lua"] --> Redis
RL["rate_limit.rs"] --> TB
RL --> SW
RL --> Models["models.rs"]
RL --> Config["config.rs"]
```

**Diagram sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:1-57](file://src/config.rs#L1-L57)

**Section sources**
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:1-57](file://src/config.rs#L1-L57)

## Performance Considerations
- Atomic execution: Both scripts run atomically in Redis, avoiding locks and reducing contention.
- Integer arithmetic: Token bucket uses integer math to avoid floating-point overhead and ensure predictable behavior.
- Efficient cleanup: Sliding window removes only expired entries and uses a TTL equal to the window size for automatic cleanup.
- Memory footprint:
  - Token bucket stores minimal state (two fields in a hash).
  - Sliding window stores one entry per request; consider limits and window sizes to control memory growth.
- Network round-trips: Single EVAL call per request minimizes latency compared to multi-command sequences.
- TTL strategy:
  - Token bucket uses a fixed TTL for idle eviction.
  - Sliding window uses PEXPIRE aligned with window duration.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and diagnostics:
- Incorrect timestamps:
  - Ensure current_timestamp_ms is monotonic and synchronized across instances.
  - Validate that time source is accurate and not subject to large jumps.
- Unexpected denials:
  - Check limit and refill_rate/window_size_ms values.
  - Verify key names match expected patterns.
- Memory growth:
  - For sliding window, confirm window_size_ms and limit are appropriate.
  - Monitor sorted set cardinality and TTL behavior.
- TTL misconfiguration:
  - Token bucket uses a fixed TTL; sliding window uses PEXPIRE equal to window_size_ms.
  - Confirm these align with operational expectations.

Debugging techniques:
- Inspect Redis keys directly:
  - Token bucket: examine hash fields for tokens and last_refill_ts.
  - Sliding window: inspect sorted set members and scores.
- Log inputs and outputs:
  - Log KEYS and ARGV passed to scripts.
  - Log returned arrays to verify allowed/remaining values.
- Reproduce locally:
  - Run the same EVAL calls with known inputs to validate behavior.
- Error handling:
  - Map Redis errors to HTTP responses consistently via the application’s error type.

Operational checks:
- Verify Redis connectivity and pool health.
- Confirm that Lua scripts are loaded at startup and not reloaded dynamically.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)

## Conclusion
The Lua scripts implement robust, distributed rate limiting through atomic Redis operations. Token bucket provides smooth throttling with refill semantics, while sliding window offers precise counting within a moving timeframe. The Rust integration ensures clean parameterization, result interpretation, and consistent error handling. By following the guidelines here, you can maintain, debug, and evolve these scripts safely in production environments.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Migration Strategies When Updating Script Logic
- Versioned keys:
  - Introduce a version suffix or separate key namespaces during rollout to avoid conflicts.
- Backward compatibility:
  - Preserve existing fields and handle missing fields gracefully during transition.
- Gradual rollout:
  - Deploy new scripts alongside old ones and route a subset of traffic to the new logic.
- Validation:
  - Add unit tests for edge cases (initialization, overflow, TTL behavior).
- Monitoring:
  - Track metrics such as allowed/denied ratios, remaining counts, and key sizes.
- Rollback plan:
  - Keep previous script versions available and revert quickly if anomalies are detected.

[No sources needed since this section provides general guidance]