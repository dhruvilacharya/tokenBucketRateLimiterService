# Rate Limit Evaluation API

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [config.rs](file://src/config.rs)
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
10. [Appendices](#appendices)

## Introduction
This document provides comprehensive API documentation for the rate limit evaluation endpoint GET /evaluate. It explains how clients request a rate limit decision, what parameters are required, and how to interpret response headers that indicate limits, remaining capacity, and reset time. It also covers the dual response behavior (HTTP 200 OK when allowed, HTTP 429 Too Many Requests when denied), practical curl examples, retry strategies using the Reset header, and performance best practices for high-throughput applications.

## Project Structure
The application is an Axum-based service with:
- HTTP routes defined in the main module
- Request handlers implementing business logic
- Models defining request/response structures
- A rate limiter backed by Redis Lua scripts for atomic operations
- Stats collection for observability
- Configuration loaded from environment variables

```mermaid
graph TB
Client["Client"] --> Router["Axum Router<br/>Routes"]
Router --> Evaluate["GET /evaluate handler"]
Evaluate --> Limiter["RateLimiter.evaluate()"]
Limiter --> RedisLua["Redis Lua Scripts<br/>Token Bucket / Sliding Window"]
Limiter --> Redis["Redis Pool"]
Evaluate --> Stats["StatsCollector.record()"]
Stats --> Redis
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Core Components
- EvaluateParams: Query parameter structure used by GET /evaluate. It requires client_key.
- Response Headers:
  - X-RateLimit-Limit: Maximum requests allowed per window or bucket capacity.
  - X-RateLimit-Remaining: Remaining requests available in the current window/bucket.
  - X-RateLimit-Reset: Unix timestamp (seconds) when the current window resets or tokens refill to full capacity.
- Dual Response Behavior:
  - HTTP 200 OK when the request is allowed.
  - HTTP 429 Too Many Requests when the request is denied.

Key implementation references:
- Route registration for GET /evaluate
- Handler logic that reads EvaluateParams, evaluates rate limit, sets headers, and returns appropriate status code
- Data models including EvaluateParams and RateLimitResult

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [models.rs:21-31](file://src/models.rs#L21-L31)

## Architecture Overview
The evaluate flow:
1. Client sends GET /evaluate?client_key=...
2. Handler extracts EvaluateParams and retrieves client configuration
3. RateLimiter.evaluate executes an atomic Redis Lua script based on algorithm type
4. Handler sets X-RateLimit-* headers and responds with 200 or 429
5. StatsCollector records request/deny counts asynchronously

```mermaid
sequenceDiagram
participant C as "Client"
participant H as "Handler.evaluate"
participant L as "RateLimiter.evaluate"
participant R as "Redis (Lua)"
participant S as "StatsCollector.record"
C->>H : "GET /evaluate?client_key={key}"
H->>H : "Parse EvaluateParams"
H->>L : "get_config(client_key)"
L-->>H : "ClientConfig"
H->>L : "evaluate(ClientConfig)"
L->>R : "Invoke Lua script (atomic)"
R-->>L : "{allowed, remaining, reset}"
L-->>H : "RateLimitResult"
H->>S : "record(client_key, allowed)"
H-->>C : "200 OK + X-RateLimit-* headers"
Note over H,C : "If denied, return 429 Too Many Requests with same headers"
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

## Detailed Component Analysis

### Endpoint: GET /evaluate
- Path: /evaluate
- Method: GET
- Query Parameters:
  - client_key (required): Unique identifier for the client’s rate limit configuration. Must match a configured client key stored via the admin configuration endpoint.

- Success Response:
  - Status Code: 200 OK
  - Headers:
    - X-RateLimit-Limit: Integer representing maximum allowed requests or bucket capacity.
    - X-RateLimit-Remaining: Integer representing remaining requests in the current window/bucket.
    - X-RateLimit-Reset: Integer Unix timestamp (seconds) indicating when the window resets or tokens refill to full capacity.

- Denied Response:
  - Status Code: 429 Too Many Requests
  - Headers: Same X-RateLimit-* headers as above.

- Error Responses:
  - 404 Not Found: If client_key is not configured.
  - 400 Bad Request: If validation fails elsewhere in the system.
  - 500 Internal Server Error: If internal errors occur.
  - 503 Service Unavailable: If Redis pool errors occur.

Implementation references:
- Route mapping
- Handler logic for parsing params, evaluating, setting headers, and returning status codes
- Error handling mapped to HTTP status codes

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [config.rs:26-56](file://src/config.rs#L26-L56)

### EvaluateParams Structure
- Fields:
  - client_key: String; required query parameter identifying the client’s rate limit policy.

Usage patterns:
- Include client_key in every call to GET /evaluate.
- Ensure client_key matches a previously configured client via the admin configuration endpoint.

Data model reference:
- EvaluateParams definition

**Section sources**
- [models.rs:21-24](file://src/models.rs#L21-L24)

### Response Headers: X-RateLimit-*
- X-RateLimit-Limit:
  - Token Bucket: The burst capacity (maximum tokens).
  - Sliding Window: The maximum number of requests allowed within the window duration.
- X-RateLimit-Remaining:
  - Token Bucket: Tokens left after this request.
  - Sliding Window: Remaining slots in the current window.
- X-RateLimit-Reset:
  - Token Bucket: Seconds until tokens refill to full capacity (based on limit and refill_rate).
  - Sliding Window: Seconds until the sliding window expires.

Header assignment and status selection:
- Headers set for both allowed and denied responses.
- Status code determined by whether the request was allowed.

**Section sources**
- [handlers.rs:51-68](file://src/handlers.rs#L51-L68)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)

### Algorithm Implementations and Reset Calculation
- Token Bucket:
  - Atomic Lua script manages tokens and last refill timestamp.
  - Refill calculation uses elapsed milliseconds and refill_rate.
  - Reset computed as current time (seconds) plus limit divided by refill_rate.
- Sliding Window:
  - Atomic Lua script maintains a sorted set of timestamps within the window.
  - Window size determines TTL and reset computation.
  - Reset computed as current time (seconds) plus window_seconds.

Algorithm-specific details:
- Key naming conventions for Redis keys
- TTL management for idle eviction and window expiration

**Section sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Practical curl Examples
- Allowed request (HTTP 200 OK):
  - curl -i "http://localhost:8080/evaluate?client_key=my_client"
  - Expect headers:
    - X-RateLimit-Limit
    - X-RateLimit-Remaining
    - X-RateLimit-Reset
  - Status: 200 OK

- Rate-limited request (HTTP 429 Too Many Requests):
  - curl -i "http://localhost:8080/evaluate?client_key=my_client"
  - Expect headers:
    - X-RateLimit-Limit
    - X-RateLimit-Remaining
    - X-RateLimit-Reset
  - Status: 429 Too Many Requests

Note: Replace localhost:8080 with your server address and my_client with a configured client_key.

[No sources needed since this section provides usage examples without analyzing specific files]

### Retry Logic Using X-RateLimit-Reset
Recommended client behavior:
- On receiving 429 Too Many Requests:
  - Read X-RateLimit-Reset header.
  - Compute wait_time = max(0, Reset - now_in_seconds).
  - Backoff strategy:
    - Use exponential backoff with jitter up to wait_time.
    - Do not exceed wait_time; once the reset time has passed, retry immediately.
- On receiving 200 OK:
  - Continue normal operation; monitor X-RateLimit-Remaining to anticipate future limits.

Example pseudo-code outline:
- Parse headers
- If status == 429:
  - Calculate delay based on Reset
  - Sleep with jitter
  - Retry

[No sources needed since this section provides general guidance]

## Dependency Analysis
High-level dependencies:
- Handlers depend on models and state (limiter and stats).
- RateLimiter depends on Redis pool and Lua scripts.
- StatsCollector depends on Redis pool for asynchronous recording.
- Main wires routing, state, and lifecycle.

```mermaid
graph LR
Main["main.rs"] --> Handlers["handlers.rs"]
Handlers --> Models["models.rs"]
Handlers --> RateLimiter["rate_limit.rs"]
Handlers --> Stats["stats.rs"]
RateLimiter --> LuaTB["token_bucket.lua"]
RateLimiter --> LuaSW["sliding_window.lua"]
Stats --> RedisPool["Redis Pool"]
RateLimiter --> RedisPool
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)

## Performance Considerations
- Atomicity: Both algorithms use Redis Lua scripts to ensure atomic updates, minimizing contention and race conditions under high concurrency.
- Asynchronous Stats: Stats recording is fire-and-forget to avoid blocking the evaluate path.
- Connection Pooling: Uses a Redis connection pool to reduce overhead.
- TTL Management: Keys have appropriate TTLs to prevent memory growth.
- Header Efficiency: Minimal payload; only headers are returned, reducing network overhead.

Best practices for high-throughput clients:
- Cache local decisions briefly if acceptable for your use case, but rely on server headers for authoritative state.
- Implement jittered exponential backoff capped by X-RateLimit-Reset.
- Monitor X-RateLimit-Remaining to proactively throttle before hitting 429.
- Avoid excessive parallelism per client_key; spread load across multiple client_keys if possible.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and resolutions:
- 404 Not Found:
  - Cause: client_key not configured.
  - Action: Configure the client via the admin configuration endpoint before calling evaluate.
- 503 Service Unavailable:
  - Cause: Redis pool errors.
  - Action: Check Redis connectivity and pool configuration.
- 500 Internal Server Error:
  - Cause: Internal processing errors.
  - Action: Inspect logs and verify Redis Lua scripts and data integrity.

Error mapping reference:
- AppError variants map to HTTP status codes and JSON error bodies.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)

## Conclusion
The GET /evaluate endpoint provides a lightweight, efficient mechanism for clients to check their rate limit status. By leveraging atomic Redis Lua scripts and clear response headers, it enables robust client-side retry logic and predictable throttling behavior. Following the recommended best practices ensures reliable operation even under high throughput.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### API Summary Table
- Endpoint: GET /evaluate
- Required Query Parameter:
  - client_key: String; identifies the client’s rate limit policy.
- Response Headers:
  - X-RateLimit-Limit: Integer
  - X-RateLimit-Remaining: Integer
  - X-RateLimit-Reset: Unix timestamp (seconds)
- Status Codes:
  - 200 OK: Request allowed
  - 429 Too Many Requests: Request denied
  - 404 Not Found: Client not configured
  - 500 Internal Server Error: Internal error
  - 503 Service Unavailable: Redis pool error

**Section sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [config.rs:26-56](file://src/config.rs#L26-L56)