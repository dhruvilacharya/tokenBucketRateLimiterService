# API Reference

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [config.rs](file://src/config.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
- [dashboard.html](file://src/dashboard.html)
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
This document provides a comprehensive API reference for the rate limiting service. It covers all REST endpoints, including HTTP methods, URL patterns, request and response schemas, authentication considerations, error responses, and usage examples. The service supports client configuration via an admin endpoint, real-time rate limit evaluation with standard headers, health checks, statistics collection, and a web dashboard.

## Project Structure
The application is implemented in Rust using Axum as the HTTP server. Endpoints are defined in the main module and handled by dedicated handler functions. Data models define request/response structures. Rate limiting logic uses Redis-backed Lua scripts for atomic operations. Statistics are collected asynchronously and exposed via an API and a simple HTML dashboard.

```mermaid
graph TB
subgraph "HTTP Layer"
A["Router (Axum)<br/>Routes: /admin/config, /evaluate, /health, /stats, /dashboard"]
B["Handlers<br/>configure_client, evaluate, health_check, get_stats, dashboard"]
end
subgraph "Domain Logic"
C["RateLimiter<br/>save_config, get_config, evaluate"]
D["StatsCollector<br/>record, get_all_stats"]
end
subgraph "Persistence"
E["Redis Pool"]
F["Lua Scripts<br/>token_bucket.lua, sliding_window.lua"]
end
A --> B
B --> C
B --> D
C --> E
C --> F
D --> E
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-91](file://src/handlers.rs#L13-L91)
- [rate_limit.rs:12-95](file://src/rate_limit.rs#L12-L95)
- [stats.rs:10-108](file://src/stats.rs#L10-L108)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Core Components
- Router and State: The router registers endpoints and shares application state (rate limiter, stats collector, instance ID).
- Handlers: Implement per-endpoint logic, validation, header injection, and JSON/HTML responses.
- Models: Define ClientConfig, EvaluateParams, RateLimitResult, and ClientStats.
- Rate Limiter: Persists client configs and evaluates requests using Redis-backed Lua scripts.
- Stats Collector: Records request/deny counts asynchronously and exposes aggregated stats.
- Dashboard: Serves a static HTML page that polls /stats to visualize live metrics.

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [handlers.rs:13-91](file://src/handlers.rs#L13-L91)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [rate_limit.rs:12-95](file://src/rate_limit.rs#L12-L95)
- [stats.rs:10-108](file://src/stats.rs#L10-L108)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)

## Architecture Overview
The service follows a layered architecture:
- HTTP layer (Axum) routes requests to handlers.
- Handlers validate inputs and delegate to domain services.
- Domain services interact with Redis for persistence and atomic rate limiting.
- Stats are recorded asynchronously and read back on demand.

```mermaid
sequenceDiagram
participant Client as "Client"
participant Router as "Axum Router"
participant Handler as "Handler"
participant RL as "RateLimiter"
participant Redis as "Redis"
participant Lua as "Lua Script"
Client->>Router : GET /evaluate?client_key=...
Router->>Handler : evaluate(params)
Handler->>RL : get_config(client_key)
RL->>Redis : GET config : {client_key}
Redis-->>RL : JSON config or not found
Handler->>RL : evaluate(config)
RL->>Lua : invoke token_bucket or sliding_window
Lua->>Redis : atomic ops (HGET/HSET/ZADD/PEXPIRE)
Redis-->>Lua : {allowed, remaining}
Lua-->>RL : result
RL-->>Handler : RateLimitResult
Handler-->>Client : Response + X-RateLimit-* headers
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:40-94](file://src/rate_limit.rs#L40-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Endpoint: POST /admin/config
Configure rate limiting rules for a specific client.

- Method: POST
- Path: /admin/config
- Content-Type: application/json
- Authentication: Not enforced by default; see Security Best Practices below.
- Request Body Schema: ClientConfig
  - Fields:
    - client_key: string (required)
    - algorithm: enum (required)
      - Values: "token_bucket", "sliding_window"
    - limit: integer > 0 (required)
    - window_seconds: integer > 0 (optional; required when algorithm is "sliding_window")
    - refill_rate: integer > 0 (optional; required when algorithm is "token_bucket")
- Success Response:
  - Status: 200 OK
  - Body: {"status": "ok"}
- Error Responses:
  - 400 Bad Request: Validation errors (e.g., missing or invalid fields)
  - 500 Internal Server Error: Unexpected internal failure
  - 503 Service Unavailable: Redis pool issues
- Example curl:
  - Token Bucket:
    - curl -X POST http://localhost:8080/admin/config \
      -H "Content-Type: application/json" \
      -d '{"client_key":"user-1","algorithm":"token_bucket","limit":10,"refill_rate":2}'
  - Sliding Window:
    - curl -X POST http://localhost:8080/admin/config \
      -H "Content-Type: application/json" \
      -d '{"client_key":"user-2","algorithm":"sliding_window","limit":5,"window_seconds":60}'

Notes:
- Validation enforces positive limits and requires algorithm-specific parameters.
- Configuration is persisted under Redis key pattern "config:{client_key}".

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [models.rs:10-19](file://src/models.rs#L10-L19)
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)
- [config.rs:44-56](file://src/config.rs#L44-L56)

### Endpoint: GET /evaluate
Evaluate whether a request from a client should be allowed based on configured limits.

- Method: GET
- Path: /evaluate
- Query Parameters:
  - client_key: string (required)
- Success Response:
  - Status: 200 OK if allowed
  - Status: 429 Too Many Requests if denied
  - Headers:
    - X-RateLimit-Limit: integer (configured limit)
    - X-RateLimit-Remaining: integer (remaining tokens or slots)
    - X-RateLimit-Reset: integer (Unix timestamp seconds until reset)
  - Body: None
- Error Responses:
  - 404 Not Found: Client configuration not found
  - 500 Internal Server Error: Unexpected internal failure
  - 503 Service Unavailable: Redis pool issues
- Example curl:
  - curl -i http://localhost:8080/evaluate?client_key=user-1

Notes:
- If no configuration exists for the provided client_key, a 404 is returned.
- The handler records stats asynchronously after evaluation.

**Section sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [models.rs:21-24](file://src/models.rs#L21-L24)
- [rate_limit.rs:40-94](file://src/rate_limit.rs#L40-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

### Endpoint: GET /health
Health check endpoint to verify service readiness and connectivity to Redis.

- Method: GET
- Path: /health
- Success Response:
  - Status: 200 OK
  - Body: {"status": "ok", "instance_id": "<string>"}
- Error Responses:
  - 500 Internal Server Error: Redis PING failure or unexpected error
- Example curl:
  - curl -s http://localhost:8080/health | jq

Notes:
- Uses Redis PING to confirm connectivity.
- Includes instance_id for multi-instance deployments.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:6-24](file://src/config.rs#L6-L24)

### Endpoint: GET /stats
Collect statistics across clients.

- Method: GET
- Path: /stats
- Success Response:
  - Status: 200 OK
  - Body: Array of ClientStats objects
    - Fields:
      - client_key: string
      - requests: integer (total requests counted)
      - denied: integer (denied requests counted)
- Error Responses:
  - 500 Internal Server Error: Unexpected internal failure
  - 503 Service Unavailable: Redis pool issues
- Example curl:
  - curl -s http://localhost:8080/stats | jq

Notes:
- Stats are stored in Redis hashes under "stats:{client_key}" with fields "requests" and "denied".
- Keys expire after one hour.

**Section sources**
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [models.rs:33-39](file://src/models.rs#L33-L39)
- [stats.rs:60-108](file://src/stats.rs#L60-L108)

### Endpoint: GET /dashboard
Serve the web-based dashboard for monitoring.

- Method: GET
- Path: /dashboard
- Success Response:
  - Status: 200 OK
  - Body: HTML content
- Notes:
  - The dashboard polls /stats every two seconds and renders a table with client keys, total requests, allowed, denied, and deny percentage.

**Section sources**
- [handlers.rs:89-91](file://src/handlers.rs#L89-L91)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

## Dependency Analysis
The following diagram shows how components depend on each other and external systems.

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
class Models {
<<enum>> AlgorithmType
<<struct>> ClientConfig
<<struct>> EvaluateParams
<<struct>> RateLimitResult
<<struct>> ClientStats
}
class Config {
<<struct>> AppConfig
<<enum>> AppError
}
AppState --> RateLimiter : "uses"
AppState --> StatsCollector : "uses"
RateLimiter --> Models : "consumes"
StatsCollector --> Models : "produces"
Handlers --> AppState : "reads"
Handlers --> Models : "parses"
Config --> Handlers : "error mapping"
```

**Diagram sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [handlers.rs:1-12](file://src/handlers.rs#L1-L12)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [rate_limit.rs:1-25](file://src/rate_limit.rs#L1-L25)
- [stats.rs:1-13](file://src/stats.rs#L1-L13)

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [handlers.rs:1-12](file://src/handlers.rs#L1-L12)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [rate_limit.rs:1-25](file://src/rate_limit.rs#L1-L25)
- [stats.rs:1-13](file://src/stats.rs#L1-L13)

## Performance Considerations
- Atomicity: Rate limiting logic is executed inside Redis Lua scripts to ensure atomic updates and consistent results under concurrency.
- Asynchronous Stats: Stats recording is fire-and-forget to avoid blocking request paths. Failures are logged but do not impact latency.
- Key Expiration:
  - Token bucket keys expire after a fixed TTL to reclaim memory for idle clients.
  - Sliding window keys expire after the window duration.
  - Stats keys expire after one hour.
- Scanning Stats: The stats endpoint uses SCAN to iterate over keys without blocking Redis.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common errors and their meanings:
- 400 Bad Request: Validation error. Ensure required fields are present and valid (e.g., limit > 0, algorithm-specific parameters).
- 404 Not Found: Client configuration not found. Configure the client before evaluating.
- 429 Too Many Requests: Rate limit exceeded. Check X-RateLimit-Remaining and X-RateLimit-Reset headers.
- 500 Internal Server Error: Unexpected internal failure. Inspect logs and Redis connectivity.
- 503 Service Unavailable: Redis pool unavailable. Verify Redis availability and connection settings.

Example error payloads:
- {"error": "Validation error message"}
- {"error": "Client 'x' not found"}
- {"error": "Redis error details"}

Operational tips:
- Use /health to verify Redis connectivity and service liveness.
- Use /stats to monitor denial rates and identify hotspots.
- For debugging rate limiting behavior, inspect Redis keys:
  - config:{client_key}
  - ratelimit:{client_key} (token bucket)
  - ratelimit:{client_key}:window (sliding window)
  - stats:{client_key}

**Section sources**
- [config.rs:44-56](file://src/config.rs#L44-L56)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

## Conclusion
The rate limiting service provides a minimal yet robust set of APIs for configuring per-client limits, evaluating requests with standardized headers, checking health, collecting statistics, and viewing a live dashboard. Its design emphasizes correctness through atomic Redis operations and low-latency performance via asynchronous stats recording. Secure deployment practices should be applied to protect administrative endpoints.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Request/Response Schemas

- ClientConfig
  - client_key: string
  - algorithm: "token_bucket" | "sliding_window"
  - limit: integer > 0
  - window_seconds: integer > 0 (required for "sliding_window")
  - refill_rate: integer > 0 (required for "token_bucket")

- EvaluateParams
  - client_key: string

- RateLimitResult (internal)
  - allowed: boolean
  - remaining: integer
  - reset: integer (seconds)

- ClientStats
  - client_key: string
  - requests: integer
  - denied: integer

**Section sources**
- [models.rs:10-39](file://src/models.rs#L10-L39)

### Security Best Practices
- Restrict access to /admin/config:
  - Place the service behind a reverse proxy with IP allowlisting or mTLS.
  - Require authentication (e.g., bearer token or basic auth) at the gateway level.
  - Validate and sanitize client_key values to prevent injection.
- Protect /dashboard:
  - Apply similar access controls as admin endpoints.
- Network isolation:
  - Run Redis within a private network and restrict access to the service.
- Monitoring and alerting:
  - Monitor 429 rates and 5xx errors.
  - Alert on high deny percentages or Redis connectivity failures.

[No sources needed since this section provides general guidance]