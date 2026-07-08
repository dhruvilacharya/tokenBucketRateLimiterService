# Error Handling

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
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
10. [Appendices](#appendices)

## Introduction
This document provides comprehensive error handling documentation for all API endpoints exposed by the service. It covers:
- The AppError enum variants and their semantics
- HTTP status code mappings for each error type
- Structured JSON error response format
- End-to-end error flows across handlers, rate limiter, stats collector, and Redis
- Troubleshooting guides for common scenarios (Redis connectivity, invalid configuration, rate limit misconfiguration)
- Logging patterns and debugging techniques for production
- Error recovery strategies and circuit breaker patterns for resilient clients

## Project Structure
The application is an Axum-based HTTP server with a small set of routes that interact with Redis via a connection pool. Errors are centralized through a single AppError type and converted into HTTP responses automatically.

```mermaid
graph TB
subgraph "HTTP Layer"
A["Axum Router<br/>Routes"] --> B["Handlers<br/>(configure_client, evaluate, health_check, get_stats, dashboard)"]
end
subgraph "Domain Services"
C["RateLimiter<br/>(save_config, get_config, evaluate)"]
D["StatsCollector<br/>(record, get_all_stats)"]
end
subgraph "Data Store"
E["Redis Pool<br/>(deadpool-redis)"]
F["Lua Scripts<br/>(token_bucket.lua, sliding_window.lua)"]
end
B --> C
B --> D
C --> E
D --> E
C --> F
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-91](file://src/handlers.rs#L13-L91)
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Core Components
- AppError: Centralized error type with IntoResponse implementation mapping to HTTP status codes and a consistent JSON body.
- Handlers: Each endpoint returns Result<T, AppError>, allowing automatic conversion to HTTP responses.
- RateLimiter: Encapsulates Redis interactions and Lua script execution; maps low-level errors to AppError.
- StatsCollector: Records metrics asynchronously; logs failures without blocking request paths.

Key responsibilities:
- Validation and business rule enforcement in handlers
- Data persistence and retrieval in services
- Consistent error representation and HTTP mapping

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:13-91](file://src/handlers.rs#L13-L91)
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [stats.rs:15-107](file://src/stats.rs#L15-L107)

## Architecture Overview
The following diagram shows how requests flow through the system and where errors can occur.

```mermaid
sequenceDiagram
participant Client as "Client"
participant Router as "Axum Router"
participant Handler as "Handler"
participant Limiter as "RateLimiter"
participant Stats as "StatsCollector"
participant Redis as "Redis"
Client->>Router : HTTP Request
Router->>Handler : Route to handler
alt Configuration update
Handler->>Limiter : save_config()
Limiter->>Redis : SET config : {client_key}
Redis-->>Limiter : OK or error
Limiter-->>Handler : Result<(), AppError>
Handler-->>Client : 200 OK or mapped error
else Evaluate
Handler->>Limiter : get_config(client_key)
Limiter->>Redis : GET config : {client_key}
Redis-->>Limiter : Config or NotFound
Limiter-->>Handler : Config or NotFound
Handler->>Limiter : evaluate(config)
Limiter->>Redis : Execute Lua script
Redis-->>Limiter : {allowed, remaining, reset}
Limiter-->>Handler : RateLimitResult
Handler->>Stats : record(client_key, allowed)
Stats->>Redis : HINCRBY + EXPIRE (async)
Handler-->>Client : 200 OK or 429 Too Many Requests
else Health check
Handler->>Limiter : pool().get()
Limiter->>Redis : PING
Redis-->>Limiter : OK or error
Limiter-->>Handler : Result
Handler-->>Client : 200 OK or mapped error
end
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-91](file://src/handlers.rs#L13-L91)
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

## Detailed Component Analysis

### AppError Enum and HTTP Mapping
AppError centralizes error types and maps them to HTTP responses. The IntoResponse implementation ensures consistent JSON bodies and appropriate status codes.

- Variants and semantics:
  - Redis: Low-level Redis client errors
  - Pool: Connection pool acquisition errors
  - NotFound: Missing client configuration
  - Validation: Input validation failures
  - Internal: Unexpected internal failures (e.g., serialization issues)

- Status code mapping:
  - Redis -> 500 Internal Server Error
  - Pool -> 503 Service Unavailable
  - NotFound -> 404 Not Found
  - Validation -> 400 Bad Request
  - Internal -> 500 Internal Server Error

- Response body schema:
  - All error responses return a JSON object with a single field:
    - error: string message describing the failure

```mermaid
classDiagram
class AppError {
+Redis(error)
+Pool(error)
+NotFound(message)
+Validation(message)
+Internal(message)
+into_response() Response
}
class StatusCode {
<<enum>>
}
AppError --> StatusCode : "maps to"
```

**Diagram sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)

### Endpoint: POST /admin/config
Purpose: Configure per-client rate limiting rules.

- Inputs:
  - JSON body representing ClientConfig with fields such as client_key, algorithm, limit, window_seconds, refill_rate.

- Validation:
  - limit must be greater than zero
  - For token_bucket: refill_rate required and > 0
  - For sliding_window: window_seconds required and > 0

- Success:
  - Returns 200 OK with JSON {"status": "ok"}

- Errors:
  - 400 Bad Request for validation failures
  - 500 Internal Server Error for internal processing errors (e.g., serialization)
  - 503 Service Unavailable if Redis pool cannot provide a connection
  - 500 Internal Server Error for Redis errors

- Headers: None on success; error responses follow the standard error schema.

```mermaid
flowchart TD
Start(["POST /admin/config"]) --> Parse["Parse JSON body"]
Parse --> ValidateLimit{"limit > 0?"}
ValidateLimit --> |No| Err400["Return 400 Bad Request"]
ValidateLimit --> |Yes| CheckAlgorithm{"algorithm == token_bucket?"}
CheckAlgorithm --> |Yes| ValidateRefill{"refill_rate present and > 0?"}
ValidateRefill --> |No| Err400
ValidateRefill --> |Yes| SaveConfig["Save config to Redis"]
CheckAlgorithm --> |No| ValidateWindow{"window_seconds present and > 0?"}
ValidateWindow --> |No| Err400
ValidateWindow --> |Yes| SaveConfig
SaveConfig --> SaveOK{"Save successful?"}
SaveOK --> |No| MapErr["Map to AppError and return mapped status"]
SaveOK --> |Yes| Ok200["Return 200 OK with {\"status\":\"ok\"}"]
```

**Diagram sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)
- [config.rs:44-56](file://src/config.rs#L44-L56)

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)
- [config.rs:44-56](file://src/config.rs#L44-L56)

### Endpoint: GET /evaluate
Purpose: Evaluate whether a request from a client should be allowed under configured rate limits.

- Inputs:
  - Query parameter client_key

- Flow:
  - Retrieve client configuration from Redis
  - Evaluate using selected algorithm (token bucket or sliding window)
  - Record stats asynchronously
  - Return headers indicating rate limit state

- Success:
  - 200 OK when allowed
  - 429 Too Many Requests when denied
  - Response includes headers:
    - X-RateLimit-Limit
    - X-RateLimit-Remaining
    - X-RateLimit-Reset

- Errors:
  - 404 Not Found if client configuration not found
  - 500 Internal Server Error for internal processing errors (e.g., deserialization)
  - 503 Service Unavailable if Redis pool cannot provide a connection
  - 500 Internal Server Error for Redis errors

```mermaid
sequenceDiagram
participant Client as "Client"
participant Handler as "evaluate()"
participant Limiter as "RateLimiter"
participant Redis as "Redis"
participant Stats as "StatsCollector"
Client->>Handler : GET /evaluate?client_key=...
Handler->>Limiter : get_config(client_key)
Limiter->>Redis : GET config : {client_key}
Redis-->>Limiter : Config or NotFound
Limiter-->>Handler : Config or NotFound
alt NotFound
Handler-->>Client : 404 Not Found
else Config found
Handler->>Limiter : evaluate(config)
Limiter->>Redis : Execute Lua script
Redis-->>Limiter : {allowed, remaining, reset}
Limiter-->>Handler : RateLimitResult
Handler->>Stats : record(client_key, allowed)
Handler-->>Client : 200 OK or 429 Too Many Requests with headers
end
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:40-94](file://src/rate_limit.rs#L40-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

**Section sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:40-94](file://src/rate_limit.rs#L40-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

### Endpoint: GET /health
Purpose: Liveness/readiness probe verifying Redis connectivity.

- Flow:
  - Acquire a connection from the Redis pool
  - Send PING command
  - Return instance_id along with status

- Success:
  - 200 OK with JSON including status and instance_id

- Errors:
  - 503 Service Unavailable if pool cannot provide a connection
  - 500 Internal Server Error for Redis errors

```mermaid
sequenceDiagram
participant Client as "Client"
participant Handler as "health_check()"
participant Limiter as "RateLimiter.pool()"
participant Redis as "Redis"
Client->>Handler : GET /health
Handler->>Limiter : pool().get()
Limiter->>Redis : PING
Redis-->>Limiter : OK or error
Limiter-->>Handler : Result
alt OK
Handler-->>Client : 200 OK with status and instance_id
else Error
Handler-->>Client : Mapped error (503 or 500)
end
```

**Diagram sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [rate_limit.rs:12-15](file://src/rate_limit.rs#L12-L15)
- [config.rs:44-56](file://src/config.rs#L44-L56)

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [rate_limit.rs:12-15](file://src/rate_limit.rs#L12-L15)
- [config.rs:44-56](file://src/config.rs#L44-L56)

### Endpoint: GET /stats
Purpose: Retrieve aggregated statistics for all clients.

- Flow:
  - Scan Redis keys matching stats:*
  - Read hash fields for each key
  - Aggregate into ClientStats list

- Success:
  - 200 OK with JSON array of ClientStats objects

- Errors:
  - 503 Service Unavailable if pool cannot provide a connection
  - 500 Internal Server Error for Redis errors

```mermaid
sequenceDiagram
participant Client as "Client"
participant Handler as "get_stats()"
participant Stats as "StatsCollector.get_all_stats()"
participant Redis as "Redis"
Client->>Handler : GET /stats
Handler->>Stats : get_all_stats()
Stats->>Redis : SCAN stats : *
Redis-->>Stats : Keys
loop For each key
Stats->>Redis : HGETALL stats : {client_key}
Redis-->>Stats : Fields
end
Stats-->>Handler : Vec<ClientStats>
Handler-->>Client : 200 OK with stats
```

**Diagram sources**
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)

**Section sources**
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)

### Endpoint: GET /dashboard
Purpose: Serve static HTML dashboard.

- Behavior:
  - Returns HTML content embedded at compile time
  - No error mapping involved

**Section sources**
- [handlers.rs:89-91](file://src/handlers.rs#L89-L91)

## Dependency Analysis
The error handling depends on several crates and modules:

- thiserror: Derives Display and Error implementations for AppError
- axum: Provides IntoResponse integration for AppError
- redis and deadpool-redis: Provide Redis operations and connection pooling
- tracing and tracing-subscriber: Initialize logging and emit structured logs

```mermaid
graph LR
A["AppError (config.rs)"] --> B["IntoResponse (axum)"]
A --> C["thiserror::Error"]
D["handlers.rs"] --> A
E["rate_limit.rs"] --> A
F["stats.rs"] --> A
G["redis crate"] --> E
H["deadpool-redis"] --> E
I["tracing-subscriber"] --> J["main.rs init"]
```

**Diagram sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [main.rs:22-22](file://src/main.rs#L22-L22)

**Section sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [main.rs:22-22](file://src/main.rs#L22-L22)

## Performance Considerations
- Stats recording is fire-and-forget to avoid blocking request paths; failures are logged but do not affect response latency.
- Redis Lua scripts execute atomically, minimizing contention and ensuring accurate rate limiting.
- Connection pooling reduces overhead of establishing connections per request.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide

### Common Error Scenarios

- Redis connectivity issues
  - Symptoms: Frequent 503 Service Unavailable or 500 Internal Server Error responses
  - Causes:
    - Incorrect REDIS_URL environment variable
    - Redis server down or unreachable
    - Pool exhaustion due to high concurrency or long-running operations
  - Actions:
    - Verify REDIS_URL and network reachability
    - Monitor pool usage and adjust pool size if necessary
    - Use /health endpoint to confirm connectivity
    - Review logs for pool and Redis error messages

- Invalid configurations
  - Symptoms: 400 Bad Request responses when calling /admin/config
  - Causes:
    - limit equals zero
    - For token_bucket: missing or non-positive refill_rate
    - For sliding_window: missing or non-positive window_seconds
  - Actions:
    - Ensure all required fields are provided and positive
    - Validate payload structure before sending

- Rate limit misconfigurations
  - Symptoms: Excessive 429 Too Many Requests responses
  - Causes:
    - Overly restrictive limits or short windows
    - Misconfigured refill_rate or window_seconds
  - Actions:
    - Adjust limits and windows based on expected traffic patterns
    - Use /stats to analyze denial rates and tune accordingly

- Serialization/deserialization errors
  - Symptoms: 500 Internal Server Error during configuration save/load
  - Causes:
    - Malformed JSON payloads
    - Schema mismatches between stored configs and current models
  - Actions:
    - Validate JSON structure and field names
    - Ensure backward compatibility when evolving schemas

### Logging Patterns and Debugging Techniques

- Initialization:
  - Tracing subscriber is initialized at startup to capture structured logs
- Key log points:
  - Startup and shutdown events
  - Stats recording failures (warn level)
- Production debugging:
  - Enable structured logging output and forward to a log aggregation system
  - Correlate requests using instance_id included in health responses
  - Inspect Redis keys for diagnostics:
    - config:{client_key}
    - ratelimit:{client_key}
    - ratelimit:{client_key}:window
    - stats:{client_key}

**Section sources**
- [main.rs:22-29](file://src/main.rs#L22-L29)
- [main.rs:52-58](file://src/main.rs#L52-L58)
- [stats.rs:49-55](file://src/stats.rs#L49-L55)

### Error Recovery Strategies and Circuit Breaker Patterns

- Client-side retry with backoff:
  - Retry transient errors (503, 500) with exponential backoff and jitter
  - Limit maximum retries to prevent overload
- Circuit breaker:
  - Open circuit after consecutive failures to /health or critical endpoints
  - Half-open state to periodically test recovery
- Graceful degradation:
  - If rate limiting is unavailable, fall back to local in-memory limits or allow requests with monitoring
- Idempotency:
  - Ensure configuration updates are idempotent to handle retries safely

[No sources needed since this section provides general guidance]

## Conclusion
The service implements a centralized error model with clear HTTP status mappings and consistent JSON error responses. Handlers validate inputs and delegate data operations to services that map low-level errors to AppError. Redis interactions are robustly handled with connection pooling and Lua scripts for atomicity. Comprehensive logging supports production debugging, and clients should implement resilient patterns such as retries, backoff, and circuit breakers to handle transient failures gracefully.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### API Error Response Schemas

- Error response (all error cases):
  - Body:
    - error: string

- Success responses:
  - POST /admin/config:
    - Body:
      - status: string ("ok")
  - GET /evaluate:
    - Body: none
    - Headers:
      - X-RateLimit-Limit: integer
      - X-RateLimit-Remaining: integer
      - X-RateLimit-Reset: integer (seconds)
  - GET /health:
    - Body:
      - status: string ("ok")
      - instance_id: string
  - GET /stats:
    - Body:
      - Array of ClientStats:
        - client_key: string
        - requests: integer
        - denied: integer

**Section sources**
- [config.rs:44-56](file://src/config.rs#L44-L56)
- [handlers.rs:13-91](file://src/handlers.rs#L13-L91)
- [models.rs:33-39](file://src/models.rs#L33-L39)