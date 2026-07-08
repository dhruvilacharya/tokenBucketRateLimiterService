# Token Bucket Script

<cite>
**Referenced Files in This Document**
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [rate_limit.rs](file://src/rate_limit.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [config.rs](file://src/config.rs)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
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
This document explains the token bucket rate limiting algorithm implemented as an atomic Redis Lua script and integrated into a Rust service. It covers how tokens are consumed and refilled, the script parameters and return values, internal logic (initialization, elapsed time calculation, refill formula using integer arithmetic, burst capacity capping), state persistence via Redis hash fields, and TTL-based eviction for idle keys. It also provides performance considerations, error handling patterns, and debugging techniques specific to this implementation.

## Project Structure
The project is a Rust application that exposes HTTP endpoints to configure clients and evaluate rate limits. The core token bucket logic resides in a Lua script executed atomically on Redis. The Rust layer loads the script, prepares arguments, and interprets results.

```mermaid
graph TB
Client["Client"] --> API["HTTP Handler<br/>evaluate()"]
API --> RL["RateLimiter::evaluate()"]
RL --> RedisLua["Redis Lua Script<br/>token_bucket.lua"]
RedisLua --> Redis["Redis Server"]
RL --> Result["RateLimitResult"]
API --> Headers["Response Headers<br/>X-RateLimit-*"]
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)

**Section sources**
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)

## Core Components
- Token Bucket Lua Script: Implements the atomic token bucket algorithm with refill based on elapsed time and caps at burst limit.
- Rate Limiter (Rust): Loads the Lua script, computes current timestamp, invokes the script, and maps results to a structured response.
- HTTP Handlers: Validate configuration, call the limiter, set standard rate limit headers, and return appropriate status codes.
- Models: Define client configuration, evaluation parameters, and result structures used across layers.

Key responsibilities:
- Lua script: Stateful token accounting and persistence under a single key.
- Rust layer: Orchestration, argument preparation, and result interpretation.
- Handlers: Input validation and user-facing responses.

**Section sources**
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)
- [rate_limit.rs:17-25](file://src/rate_limit.rs#L17-L25)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [models.rs:1-39](file://src/models.rs#L1-L39)

## Architecture Overview
The token bucket flow is fully atomic within Redis. The Rust service only supplies the current timestamp and policy parameters; all state transitions occur inside the Lua script.

```mermaid
sequenceDiagram
participant C as "Client"
participant H as "HTTP Handler"
participant R as "RateLimiter"
participant L as "Lua Script"
participant D as "Redis"
C->>H : GET /evaluate?client_key=...
H->>R : get_config(client_key)
R-->>H : ClientConfig
H->>R : evaluate(ClientConfig)
R->>R : now_ms = current time
R->>L : KEYS[1]=key, ARGV[1..3]
L->>D : HGET tokens,last_refill_ts
D-->>L : state or nil
L->>L : init if missing, compute elapsed, refill, cap
L->>D : HSET tokens,last_refill_ts + EXPIRE 1500
D-->>L : OK
L-->>R : {allowed, remaining}
R-->>H : RateLimitResult
H-->>C : Status + X-RateLimit-* headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)

## Detailed Component Analysis

### Token Bucket Lua Script
The script implements a classic token bucket with continuous refill proportional to elapsed time. It uses integer arithmetic to avoid floating-point issues and ensures atomicity by running entirely in Redis.

Parameters:
- KEYS[1]: Client bucket key (e.g., ratelimit:{client_key})
- ARGV[1]: limit (maximum burst capacity)
- ARGV[2]: refill_rate (tokens added per second)
- ARGV[3]: current_timestamp_ms (milliseconds since epoch)

Return values:
- Array with two integers:
  - allowed/denied status: 1 (allowed) or 0 (denied)
  - remaining tokens after the operation

Internal logic overview:
- Read current tokens and last_refill_ts from the hash.
- Initialize bucket if first request: tokens set to limit, last_refill_ts set to current timestamp.
- Compute elapsed milliseconds since last refill.
- Refill tokens using integer arithmetic: add floor(elapsed_ms * refill_rate / 1000).
- Cap tokens at limit to enforce burst capacity.
- If at least one token available, consume one token, persist updated tokens and last_refill_ts, set a fixed TTL of 1500 seconds for idle eviction, and return allowed with remaining tokens.
- Otherwise, return denied with zero remaining.

```mermaid
flowchart TD
Start(["Script Entry"]) --> ReadState["Read 'tokens' and 'last_refill_ts' from hash"]
ReadState --> InitCheck{"Both fields present?"}
InitCheck --> |No| InitBucket["Initialize: tokens=limit,<br/>last_refill_ts=current_ts_ms"]
InitCheck --> |Yes| CalcElapsed["elapsed_ms = current_ts_ms - last_refill_ts"]
InitBucket --> CalcElapsed
CalcElapsed --> Refill["new_tokens = tokens + (elapsed_ms * refill_rate / 1000)"]
Refill --> Cap["if new_tokens > limit then new_tokens = limit"]
Cap --> CanConsume{"new_tokens >= 1 ?"}
CanConsume --> |Yes| Consume["new_tokens = new_tokens - 1"]
Consume --> Persist["HSET tokens,new_tokens and last_refill_ts,current_ts_ms"]
Persist --> Expire["EXPIRE key 1500"]
Expire --> ReturnAllowed["return {1, new_tokens}"]
CanConsume --> |No| ReturnDenied["return {0, 0}"]
ReturnAllowed --> End(["Exit"])
ReturnDenied --> End
```

**Diagram sources**
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)

**Section sources**
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)

#### Redis Operations and Data Model
- Hash fields:
  - tokens: current number of available tokens
  - last_refill_ts: last refill timestamp in milliseconds
- Commands:
  - HGET to read state
  - HSET to update state
  - EXPIRE to set a fixed TTL of 1500 seconds for idle key eviction

TTL behavior:
- A fixed TTL of 1500 seconds is applied whenever the bucket is updated. This evicts idle buckets after 25 minutes without activity.

Note on TTL semantics:
- The script uses EXPIRE with a value in seconds. The comment indicates a fixed TTL of 1500 seconds. Ensure the intended unit matches your operational expectations.

**Section sources**
- [token_bucket.lua:16-42](file://src/scripts/token_bucket.lua#L16-L42)

### Rust Integration Layer
The Rust side:
- Loads the Lua script at startup using include_str! and registers it as a redis::Script.
- Computes current time in milliseconds.
- Builds the Redis key as ratelimit:{client_key}.
- Invokes the script with limit, refill_rate, and current timestamp.
- Interprets the returned array to produce a RateLimitResult including allowed, remaining, and reset time.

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
RateLimiter --> ClientConfig : "reads"
RateLimiter --> RateLimitResult : "returns"
```

**Diagram sources**
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [models.rs:10-31](file://src/models.rs#L10-L31)

**Section sources**
- [rate_limit.rs:17-25](file://src/rate_limit.rs#L17-L25)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [models.rs:10-31](file://src/models.rs#L10-L31)

### HTTP Handler Flow
The handler validates configuration, retrieves client settings, evaluates the rate limit, records stats, sets standard rate limit headers, and returns either success or too many requests.

```mermaid
sequenceDiagram
participant U as "User Agent"
participant H as "Handler.evaluate()"
participant RL as "RateLimiter"
U->>H : GET /evaluate?client_key=...
H->>RL : get_config(client_key)
RL-->>H : ClientConfig
H->>RL : evaluate(ClientConfig)
RL-->>H : RateLimitResult
H->>H : Set X-RateLimit-Limit/Remaining/Reset
H-->>U : 200 OK or 429 Too Many Requests
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)

**Section sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)

## Dependency Analysis
- The Lua script depends only on Redis commands and operates atomically.
- The Rust layer depends on:
  - redis crate for scripting and async execution
  - deadpool-redis for connection pooling
  - chrono for timestamps
  - serde_json for config serialization
- The handlers depend on axum for routing and response building.

```mermaid
graph LR
Cargo["Cargo.toml"] --> Axum["axum"]
Cargo --> Redis["redis"]
Cargo --> Deadpool["deadpool-redis"]
Cargo --> Chrono["chrono"]
Cargo --> Serde["serde/serde_json"]
Handlers["handlers.rs"] --> RateLimit["rate_limit.rs"]
RateLimit --> Scripts["scripts/*.lua"]
RateLimit --> Redis
```

**Diagram sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)

## Performance Considerations
- Atomicity: All state reads, calculations, writes, and TTL updates happen within a single Lua invocation, eliminating race conditions and reducing round-trips.
- Integer arithmetic: The refill formula uses integer division, avoiding floating-point overhead and ensuring deterministic behavior.
- Minimal network I/O: Only a few Redis commands per evaluation (HGET/HSET/EXPIRE).
- Burst control: Capping tokens at limit prevents unbounded growth and keeps memory usage predictable.
- TTL strategy: Fixed TTL of 1500 seconds evicts idle buckets automatically. Be mindful that the script applies EXPIRE with seconds; confirm whether this aligns with your desired eviction window.
- Time source consistency: The caller supplies current_timestamp_ms. Ensure system clocks are synchronized across instances to avoid skew affecting refill calculations.

## Troubleshooting Guide
Common issues and diagnostics:
- Missing or invalid configuration:
  - Validation errors are returned for missing or non-positive limit/refill_rate/window_seconds depending on algorithm.
- Redis connectivity:
  - Pool and Redis errors propagate as distinct AppError variants with appropriate HTTP status codes.
- Unexpected denial:
  - Verify refill_rate and limit values.
  - Check that current_timestamp_ms is monotonic and not lagging behind last_refill_ts.
  - Inspect Redis hash fields tokens and last_refill_ts for the client key.
- TTL confusion:
  - The script uses EXPIRE with a fixed value. Confirm whether seconds vs milliseconds match your operational expectations.
- Debugging steps:
  - Use Redis CLI to inspect the bucket: HGETALL ratelimit:{client_key}
  - Check TTL: TTL ratelimit:{client_key}
  - Compare server time with current_timestamp_ms passed to the script.
  - Review logs around configuration retrieval and script invocation.

Operational tips:
- Keep refill_rate and limit tuned to expected traffic patterns.
- Monitor X-RateLimit-Remaining and X-RateLimit-Reset headers to validate behavior.
- For high-throughput scenarios, ensure Redis latency is low and connection pool sizing is adequate.

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [token_bucket.lua:16-42](file://src/scripts/token_bucket.lua#L16-L42)

## Conclusion
The token bucket implementation leverages an atomic Redis Lua script to provide precise, scalable rate limiting with minimal coordination overhead. By computing refill based on elapsed time using integer arithmetic and capping tokens at the configured burst limit, it balances fairness and throughput. The Rust integration cleanly separates concerns: configuration management, script orchestration, and HTTP response formatting. With careful tuning of limit, refill_rate, and TTL semantics, the system can handle diverse traffic patterns while maintaining predictability and simplicity.