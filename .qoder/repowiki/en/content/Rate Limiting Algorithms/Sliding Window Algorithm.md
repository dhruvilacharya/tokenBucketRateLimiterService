# Sliding Window Algorithm

<cite>
**Referenced Files in This Document**
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [rate_limit.rs](file://src/rate_limit.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [config.rs](file://src/config.rs)
- [main.rs](file://src/main.rs)
- [stats.rs](file://src/stats.rs)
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
This document explains the sliding window rate limiting implementation that uses Redis sorted sets to track request timestamps within a moving time window. It covers the mathematical foundation, the atomic Lua script used for window maintenance and counting, configuration parameters (limit, window_seconds), precision trade-offs, performance implications, and practical use cases where strict enforcement and accurate historical tracking are required.

## Project Structure
The application is an Axum-based HTTP service that exposes endpoints to configure clients and evaluate rate limits. The sliding window logic is implemented as an atomic Redis Lua script and invoked from Rust via a Redis client pool.

```mermaid
graph TB
Client["HTTP Client"] --> Router["Axum Router"]
Router --> Handlers["Handlers<br/>configure_client / evaluate"]
Handlers --> RateLimiter["RateLimiter (Rust)"]
RateLimiter --> RedisPool["Redis Connection Pool"]
RedisPool --> Redis["Redis Server"]
subgraph "Lua Scripts"
SW["sliding_window.lua"]
TB["token_bucket.lua"]
end
RateLimiter --> SW
RateLimiter --> TB
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-69](file://src/handlers.rs#L13-L69)
- [rate_limit.rs:17-94](file://src/rate_limit.rs#L17-L94)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)

## Core Components
- Sliding window Lua script: Implements atomic window cleanup, counting, and insertion using Redis sorted sets.
- Rust rate limiter: Loads scripts at startup, builds keys, converts seconds to milliseconds, invokes the script, and maps results to response headers.
- HTTP handlers: Validate configuration, call the rate limiter, record stats, and return standardized headers and status codes.
- Models and config: Define algorithm selection, per-client configuration, error types, and environment-driven app settings.

Key responsibilities:
- Sliding window Lua script: Maintain a sorted set of timestamps per client key; remove expired entries; count current requests; allow or deny based on limit; persist TTL.
- Rate limiter: Choose algorithm, compute window duration in milliseconds, execute the appropriate Lua script, and derive remaining and reset values.
- Handlers: Enforce validation rules (e.g., window_seconds > 0 for sliding window), attach rate limit headers, and respond with correct HTTP status.

**Section sources**
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [handlers.rs:13-69](file://src/handlers.rs#L13-L69)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:1-57](file://src/config.rs#L1-L57)

## Architecture Overview
The evaluation flow for sliding window rate limiting is:

```mermaid
sequenceDiagram
participant C as "Client"
participant H as "Handlers.evaluate"
participant R as "RateLimiter.evaluate"
participant S as "sliding_window.lua"
participant D as "Redis"
C->>H : GET /evaluate?client_key=...
H->>R : get_config(client_key)
R-->>H : ClientConfig
H->>R : evaluate(ClientConfig)
R->>D : ZREMRANGEBYSCORE key -inf window_start
R->>D : ZCARD key
alt count < limit
R->>D : ZADD key current_ts_ms member
R->>D : PEXPIRE key window_size_ms
R-->>H : {allowed=true, remaining, reset}
else count >= limit
R-->>H : {allowed=false, remaining=0, reset}
end
H-->>C : Status + X-RateLimit-* headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:76-94](file://src/rate_limit.rs#L76-L94)
- [sliding_window.lua:15-38](file://src/scripts/sliding_window.lua#L15-L38)

## Detailed Component Analysis

### Mathematical Foundation
- Moving time window: Given current timestamp t (milliseconds) and window size W (milliseconds), the active window is (t - W, t].
- Sorted set membership: Each request is stored as a member with score equal to its timestamp.
- Cleanup: Remove all members with score <= t - W.
- Counting: The number of members currently in the set equals the number of requests in the window.
- Decision rule: If count < limit, allow and insert the new request; otherwise deny.
- Remaining: For allowed requests, remaining = limit - count - 1 after insertion.
- Reset time: Approximate reset is when the oldest entry expires, computed as floor(t/1000) + window_seconds.

Formulas:
- window_start = t - W
- count = |{m ∈ Set : score(m) > window_start}|
- allowed ⇔ count < limit
- remaining = max(0, limit - count - 1) if allowed, else 0
- reset = floor(t / 1000) + window_seconds

These formulas map directly to the operations performed in the Lua script and the Rust evaluator.

**Section sources**
- [sliding_window.lua:15-38](file://src/scripts/sliding_window.lua#L15-L38)
- [rate_limit.rs:76-94](file://src/rate_limit.rs#L76-L94)

### Lua Script Implementation (Atomic Operations)
The script performs these steps atomically under a single Redis execution context:
- Compute window_start from current timestamp and window duration.
- Remove expired entries outside the window.
- Count remaining entries within the window.
- If under limit:
  - Create a unique member by concatenating current timestamp and current count.
  - Insert the new entry with timestamp as score.
  - Set key TTL equal to window duration in milliseconds.
  - Return allowed flag and remaining count.
- Else:
  - Return denied flag and zero remaining.

Redis commands used:
- ZREMRANGEBYSCORE: Expire old entries by score range.
- ZCARD: Count entries in the window.
- ZADD: Add new request with timestamp score.
- PEXPIRE: Set key expiration in milliseconds.

Precision and uniqueness:
- Timestamps are in milliseconds, providing fine-grained ordering.
- Member uniqueness is ensured by appending the pre-insertion count to the timestamp string.

Cleanup strategy:
- Explicit removal of out-of-window entries ensures bounded memory usage proportional to the number of requests within the window.
- Key-level TTL provides a safety net for eviction even if explicit cleanup fails.

**Section sources**
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Rust Integration and Configuration
- Script loading: Both Lua scripts are embedded at compile time and loaded into Redis once.
- Evaluation path for sliding window:
  - Build key as "ratelimit:{client_key}:window".
  - Convert window_seconds to milliseconds for the script.
  - Invoke the script with limit, window_ms, and current timestamp.
  - Map result to allowed, remaining, and reset fields.
- Validation:
  - For sliding window, window_seconds must be provided and greater than zero.
- Headers:
  - X-RateLimit-Limit: configured maximum.
  - X-RateLimit-Remaining: remaining requests in the current window.
  - X-RateLimit-Reset: epoch seconds when the window resets.

Configuration parameters:
- limit: Maximum number of requests allowed in the window.
- window_seconds: Duration of the sliding window in seconds.
- Precision trade-off: Millisecond timestamps provide precise ordering but increase storage compared to second-level granularity.

Example references:
- Key construction and script invocation for sliding window.
- Conversion of window_seconds to milliseconds.
- Result mapping to response headers.

**Section sources**
- [rate_limit.rs:17-25](file://src/rate_limit.rs#L17-L25)
- [rate_limit.rs:76-94](file://src/rate_limit.rs#L76-L94)
- [handlers.rs:29-36](file://src/handlers.rs#L29-36)
- [handlers.rs:51-68](file://src/handlers.rs#L51-L68)
- [models.rs:10-19](file://src/models.rs#L10-L19)

### Data Model and API Contracts
- ClientConfig includes:
  - client_key: Unique identifier for the client.
  - algorithm: TokenBucket or SlidingWindow.
  - limit: Max requests per window.
  - window_seconds: Required for sliding window.
  - refill_rate: Required for token bucket (not used here).
- EvaluateParams:
  - client_key: Used to fetch configuration and evaluate.
- RateLimitResult:
  - allowed: Boolean decision.
  - remaining: Requests left in the current window.
  - reset: Epoch seconds when the window resets.

Validation behavior:
- Reject configurations where limit is zero or window_seconds is missing/zero for sliding window.

**Section sources**
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [handlers.rs:13-36](file://src/handlers.rs#L13-L36)

### Error Handling and Observability
- AppError variants cover Redis errors, pool errors, not found, validation, and internal errors.
- StatsCollector records total requests and denials per client asynchronously using fire-and-forget tasks.
- Health check verifies Redis connectivity.

Operational notes:
- Stats recording failures are logged without blocking request handling.
- SCAN-based retrieval of stats avoids blocking the server.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

## Dependency Analysis
The following diagram shows how components depend on each other during a sliding window evaluation:

```mermaid
graph LR
A["handlers.rs<br/>evaluate()"] --> B["rate_limit.rs<br/>evaluate()"]
B --> C["scripts/sliding_window.lua"]
B --> D["Redis (sorted sets)"]
A --> E["stats.rs<br/>record()"]
A --> F["models.rs<br/>ClientConfig, RateLimitResult"]
A --> G["config.rs<br/>AppError"]
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:76-94](file://src/rate_limit.rs#L76-L94)
- [sliding_window.lua:15-38](file://src/scripts/sliding_window.lua#L15-L38)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [models.rs:10-31](file://src/models.rs#L10-L31)
- [config.rs:26-56](file://src/config.rs#L26-L56)

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:76-94](file://src/rate_limit.rs#L76-L94)

## Performance Considerations
- Memory usage: Proportional to the number of requests within the window. Each request adds one sorted set member with a millisecond timestamp and a unique member string.
- Time complexity:
  - ZREMRANGEBYSCORE: O(log N + M), where N is total members and M is removed members.
  - ZCARD: O(1).
  - ZADD: O(log N).
  - PEXPIRE: O(1).
  - Overall per-request cost is dominated by O(log N) operations on the sorted set.
- TTL management:
  - Key-level TTL equals window_size_ms, ensuring eventual cleanup even if explicit removal misses some entries.
- Precision vs. storage:
  - Millisecond timestamps improve accuracy and ordering but increase storage compared to second-level granularity.
- Concurrency and atomicity:
  - All operations run inside a single Lua script, guaranteeing atomicity and consistent counts across concurrent requests.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and remedies:
- Redis connectivity problems:
  - Symptoms: Service unavailable responses or health check failures.
  - Actions: Verify REDIS_URL and network reachability; inspect connection pool errors.
- Misconfiguration:
  - Missing or invalid window_seconds for sliding window leads to validation errors.
  - Ensure window_seconds > 0 and limit > 0.
- High memory usage:
  - Large windows or high request rates increase sorted set size.
  - Reduce window_seconds or limit; consider monitoring stats and adjusting capacity.
- Incorrect remaining or reset values:
  - Confirm conversion from seconds to milliseconds and header population logic.
- Stats discrepancies:
  - Stats recording is asynchronous; brief delays are expected. Use SCAN-based retrieval for up-to-date snapshots.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:13-36](file://src/handlers.rs#L13-L36)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

## Conclusion
The sliding window implementation leverages Redis sorted sets and an atomic Lua script to enforce strict rate limits with accurate historical tracking. By storing millisecond timestamps and performing window cleanup and counting in a single transaction, it achieves deterministic behavior under concurrency. Operators should tune limit and window_seconds according to traffic patterns, monitor memory usage, and rely on TTL and explicit cleanup to maintain bounded storage.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Example References from the Lua Script
- Window start calculation and cleanup:
  - See lines computing window_start and removing expired entries.
- Counting and decision:
  - See lines counting entries and comparing against limit.
- Insertion and TTL:
  - See lines creating a unique member, adding the entry, and setting key expiration.

**Section sources**
- [sliding_window.lua:15-38](file://src/scripts/sliding_window.lua#L15-L38)

### Example References from Rust Integration
- Key construction and script invocation for sliding window:
  - See lines building the key, converting window_seconds to milliseconds, and invoking the script.
- Mapping results to headers:
  - See lines setting X-RateLimit-Limit, X-RateLimit-Remaining, and X-RateLimit-Reset.

**Section sources**
- [rate_limit.rs:76-94](file://src/rate_limit.rs#L76-L94)
- [handlers.rs:51-68](file://src/handlers.rs#L51-L68)