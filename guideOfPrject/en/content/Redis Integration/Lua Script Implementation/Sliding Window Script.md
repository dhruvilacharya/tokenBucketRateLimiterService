# Sliding Window Script

<cite>
**Referenced Files in This Document**
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [rate_limit.rs](file://src/rate_limit.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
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

## Introduction
This document explains the sliding window rate limiting implementation using an atomic Redis Lua script. The algorithm tracks request timestamps within a moving time window and enforces per-client limits atomically on the Redis server. It documents all script parameters, return values, internal logic (including cleanup of expired entries, sorted set operations, window boundary calculations, and counting), and provides performance and debugging guidance tailored to this approach.

## Project Structure
The project is a Rust service that exposes HTTP endpoints for configuring clients and evaluating rate limits. Rate limiting logic is implemented via Redis Lua scripts, with the sliding window algorithm defined in a dedicated Lua file and invoked from Rust code.

```mermaid
graph TB
Client["Client"] --> API["Axum Handlers<br/>evaluate()"]
API --> RL["RateLimiter.evaluate()<br/>rate_limit.rs"]
RL --> SWLua["Sliding Window Lua Script<br/>sliding_window.lua"]
RL --> Redis["Redis Server"]
SWLua --> Redis
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [sliding_window.lua:10-38](file://src/scripts/sliding_window.lua#L10-L38)

**Section sources**
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- Sliding window Lua script: Implements the core atomic algorithm using Redis sorted sets to store request timestamps and enforce limits.
- Rust integration: Loads the Lua script, computes current time, constructs keys, and invokes the script with appropriate arguments.
- HTTP handlers: Validate configuration, call the evaluator, and return standardized headers indicating allowed/denied status and remaining requests.

Key responsibilities:
- Sliding window script: Maintain ordered timestamps, remove expired entries, count active requests, and decide allow/deny.
- Rate limiter: Build keys, convert seconds to milliseconds, invoke the script, and map results to application-level responses.
- Handlers: Expose REST endpoints, attach rate limit headers, and record basic stats.

**Section sources**
- [sliding_window.lua:10-38](file://src/scripts/sliding_window.lua#L10-L38)
- [rate_limit.rs:76-94](file://src/rate_limit.rs#L76-L94)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)

## Architecture Overview
The sliding window evaluation flow is fully atomic on Redis. The Rust layer prepares inputs and interprets outputs; the Lua script performs all state mutations and decisions.

```mermaid
sequenceDiagram
participant C as "Client"
participant H as "Axum Handler"
participant R as "RateLimiter"
participant S as "Sliding Window Lua Script"
participant D as "Redis"
C->>H : GET /evaluate?client_key=...
H->>R : evaluate(config)
R->>R : compute now_ms and window_ms
R->>S : KEYS[1]=key, ARGV[1]=limit, ARGV[2]=window_size_ms, ARGV[3]=current_timestamp_ms
S->>D : ZREMRANGEBYSCORE key -inf window_start
S->>D : ZCARD key
alt count < limit
S->>D : ZADD key score=current_ts_ms member="timestamp : count"
S->>D : PEXPIRE key window_size_ms
S-->>R : {allowed=1, remaining}
else
S-->>R : {allowed=0, remaining=0}
end
R-->>H : RateLimitResult{allowed, remaining, reset}
H-->>C : Response with X-RateLimit-* headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:76-94](file://src/rate_limit.rs#L76-L94)
- [sliding_window.lua:15-38](file://src/scripts/sliding_window.lua#L15-L38)

## Detailed Component Analysis

### Sliding Window Lua Script
The script implements an atomic sliding window counter using a Redis sorted set where each member represents a request timestamp and the score is the same timestamp. This allows efficient range deletions and cardinality queries.

Parameters:
- KEYS[1]: client-specific key for the sliding window (e.g., "ratelimit:{client_key}:window")
- ARGV[1]: limit (maximum number of requests allowed in the window)
- ARGV[2]: window_size_ms (duration of the sliding window in milliseconds)
- ARGV[3]: current_timestamp_ms (current time in milliseconds since epoch)

Return values:
- A two-element array:
  - First element: 1 if allowed, 0 if denied
  - Second element: remaining requests in the current window (0 when denied)

Internal logic overview:
- Compute window start by subtracting window_size_ms from current_timestamp_ms.
- Remove all entries older than or equal to window_start using a range delete by score.
- Count remaining entries within the window using cardinality.
- If count is below limit:
  - Create a unique member by concatenating current timestamp and the current count.
  - Add the new entry with the current timestamp as the score.
  - Set a TTL equal to window_size_ms to ensure automatic eviction after the window passes.
  - Return allowed with remaining = limit - count - 1.
- Else:
  - Return denied with remaining = 0.

```mermaid
flowchart TD
Start(["Script Entry"]) --> ReadParams["Read KEYS[1], ARGV[1..3]"]
ReadParams --> CalcWindowStart["window_start = current_ts_ms - window_size_ms"]
CalcWindowStart --> Cleanup["ZREMRANGEBYSCORE key -inf window_start"]
Cleanup --> Count["count = ZCARD key"]
Count --> Check{"count < limit?"}
Check --> |Yes| MakeMember["member = tostring(current_ts_ms) .. ':' .. tostring(count)"]
MakeMember --> AddEntry["ZADD key score=current_ts_ms member"]
AddEntry --> SetTTL["PEXPIRE key window_size_ms"]
SetTTL --> ReturnAllowed["return {1, limit - count - 1}"]
Check --> |No| ReturnDenied["return {0, 0}"]
ReturnAllowed --> End(["Script Exit"])
ReturnDenied --> End
```

**Diagram sources**
- [sliding_window.lua:10-38](file://src/scripts/sliding_window.lua#L10-L38)

**Section sources**
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Redis Sorted Set Operations Used
- ZREMRANGEBYSCORE: Removes all members with scores less than or equal to window_start, effectively pruning expired timestamps.
- ZCARD: Returns the number of members currently stored in the sorted set, representing the number of requests within the active window.
- ZADD: Adds a new member with the current timestamp as the score, preserving order and enabling future range operations.
- PEXPIRE: Sets a millisecond-based TTL equal to the window size so that the key is automatically removed after the window expires.

These commands are chosen for their efficiency and O(log N) complexity for insertions and deletions by score, making them suitable for high-throughput scenarios.

**Section sources**
- [sliding_window.lua:19-33](file://src/scripts/sliding_window.lua#L19-L33)

### Rust Integration and Key Construction
The Rust layer loads the Lua script at startup and invokes it during evaluation:
- Computes current time in milliseconds.
- Builds the Redis key as "ratelimit:{client_key}:window".
- Converts window_seconds to milliseconds for the script.
- Invokes the script with limit, window_size_ms, and current_timestamp_ms.
- Maps the returned array to a structured result containing allowed, remaining, and reset time.

```mermaid
classDiagram
class RateLimiter {
+pool
+token_bucket_script
+sliding_window_script
+new(pool)
+save_config(config)
+get_config(client_key)
+evaluate(config)
}
class SlidingWindowLua {
+KEYS[1] : string
+ARGV[1] : integer (limit)
+ARGV[2] : integer (window_size_ms)
+ARGV[3] : integer (current_timestamp_ms)
+returns : [allowed, remaining]
}
class Handlers {
+configure_client()
+evaluate()
+health_check()
+get_stats()
}
RateLimiter --> SlidingWindowLua : "invokes via redis : : Script"
Handlers --> RateLimiter : "calls evaluate()"
```

**Diagram sources**
- [rate_limit.rs:17-25](file://src/rate_limit.rs#L17-L25)
- [rate_limit.rs:76-94](file://src/rate_limit.rs#L76-L94)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)

**Section sources**
- [rate_limit.rs:17-25](file://src/rate_limit.rs#L17-L25)
- [rate_limit.rs:76-94](file://src/rate_limit.rs#L76-L94)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)

### Configuration and Validation
- For sliding window algorithms, window_seconds must be provided and greater than zero.
- The handler validates these constraints before persisting configuration.
- The rate limiter converts window_seconds to milliseconds when invoking the script.

**Section sources**
- [handlers.rs:29-36](file://src/handlers.rs#L29-L36)
- [rate_limit.rs:78](file://src/rate_limit.rs#L78)
- [models.rs:10-19](file://src/models.rs#L10-L19)

## Dependency Analysis
The sliding window feature depends on:
- Redis server for persistence and atomic execution of the Lua script.
- Redis sorted sets for efficient timestamp management.
- Rust dependencies for async Redis access and scripting.

```mermaid
graph TB
Cargo["Cargo.toml"] --> Axum["axum"]
Cargo --> Tokio["tokio"]
Cargo --> Redis["redis"]
Cargo --> Deadpool["deadpool-redis"]
Cargo --> Serde["serde/serde_json"]
Cargo --> Chrono["chrono"]
Cargo --> Tracing["tracing/tracing-subscriber"]
Cargo --> ThisError["thiserror"]
App["Application Code"] --> RedisLib["redis crate"]
App --> Pool["deadpool-redis"]
App --> LuaScript["sliding_window.lua"]
LuaScript --> RedisServer["Redis Server"]
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [rate_limit.rs:1-4](file://src/rate_limit.rs#L1-L4)
- [sliding_window.lua:19-33](file://src/scripts/sliding_window.lua#L19-L33)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [rate_limit.rs:1-4](file://src/rate_limit.rs#L1-L4)

## Performance Considerations
- Time complexity: Each evaluation performs one range deletion by score, one cardinality query, and potentially one insertion. These operations are logarithmic in the number of stored timestamps, which scales well under high load.
- Memory usage: Each request stores one member in the sorted set. The TTL ensures keys expire after the window duration, preventing unbounded growth.
- Throughput: Executing the entire logic inside Redis avoids network round-trips for intermediate steps and guarantees atomicity.
- Key design: Using a per-client key ("ratelimit:{client_key}:window") isolates state and reduces contention.
- TTL strategy: Setting PEXPIRE to window_size_ms aligns key lifetime with the sliding window, minimizing manual cleanup overhead.
- Member uniqueness: Concatenating timestamp and count ensures unique members even under high-frequency bursts, avoiding collisions.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and diagnostics:
- Incorrect window_seconds: Ensure window_seconds is configured and greater than zero for sliding window algorithms.
- Time synchronization: Verify that the application’s system clock is accurate; the script relies on current_timestamp_ms.
- Key naming: Confirm the key format includes ":window" suffix for sliding window evaluations.
- Redis connectivity: Use the health check endpoint to verify Redis availability.
- Inspect state:
  - Use Redis CLI to examine the sorted set for a specific client key.
  - Check TTL to ensure expiration is working as expected.
  - Validate counts and recent timestamps to confirm correct behavior.
- Error mapping: Application errors are mapped to HTTP status codes; inspect error messages for Redis or pool failures.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:26-56](file://src/config.rs#L26-L56)

## Conclusion
The sliding window Lua script provides a robust, atomic rate limiting mechanism backed by Redis sorted sets. By storing timestamps and leveraging efficient range operations, it accurately enforces per-client limits over a moving time window. The Rust integration cleanly maps configuration and timing into script parameters and returns actionable results to clients via standard headers. With careful configuration and monitoring, this approach scales well under high request volumes while maintaining correctness and low latency.