# Configuration Management

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [models.rs](file://src/models.rs)
- [handlers.rs](file://src/handlers.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [dashboard.html](file://src/dashboard.html)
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
This document explains how configuration is managed for the rate limiting service, focusing on the ClientConfig data model, dynamic updates via the admin API, validation rules, defaults, persistence with Redis, and operational practices such as versioning and rollback strategies. It also provides practical examples for common scenarios like per-user limits, tiered API quotas, and geographic-based restrictions, along with troubleshooting guidance for conflicts and validation errors.

## Project Structure
The service is a Rust application built with Axum. Configuration management spans:
- Data models and algorithm selection
- Admin API endpoints for dynamic configuration
- Persistence to Redis
- Atomic evaluation using Lua scripts
- Health checks and statistics

```mermaid
graph TB
subgraph "Service"
A["main.rs<br/>App startup, routing"]
B["handlers.rs<br/>Admin API, evaluate, stats"]
C["rate_limit.rs<br/>RateLimiter (Redis ops)"]
D["stats.rs<br/>StatsCollector"]
E["config.rs<br/>AppError mapping"]
F["models.rs<br/>ClientConfig, AlgorithmType"]
end
subgraph "Persistence"
R["Redis<br/>Keys: config:{client_key}, ratelimit:*"]
end
subgraph "Scripts"
L1["scripts/token_bucket.lua"]
L2["scripts/sliding_window.lua"]
end
A --> B
B --> C
B --> D
C --> R
C --> L1
C --> L2
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- ClientConfig: The primary configuration object for a client or group. It includes:
  - client_key: unique identifier used to scope configuration and rate limit state
  - algorithm: one of TokenBucket or SlidingWindow
  - limit: maximum allowed requests/burst capacity
  - window_seconds: required when algorithm is SlidingWindow; defines the time window length
  - refill_rate: required when algorithm is TokenBucket; tokens added per second
- RateLimiter: Persists and retrieves ClientConfig from Redis and evaluates requests atomically using Lua scripts.
- Handlers: Provide admin endpoints to update configuration at runtime and an evaluate endpoint that enforces limits.
- StatsCollector: Records request/deny counts per client key in Redis.

Key responsibilities:
- Dynamic configuration updates without restarts
- Validation before persisting
- Efficient, atomic enforcement via Redis Lua scripts
- Observability through headers and stats

**Section sources**
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)

## Architecture Overview
Configuration flows through the admin API into Redis and is consumed by the evaluator. The following sequence shows a typical update and evaluation cycle.

```mermaid
sequenceDiagram
participant Admin as "Admin Client"
participant API as "handlers.configure_client"
participant RL as "RateLimiter.save_config"
participant Redis as "Redis"
participant Eval as "handlers.evaluate"
participant RL2 as "RateLimiter.get_config + evaluate"
participant Scripts as "Lua scripts"
Admin->>API : POST /admin/config {ClientConfig}
API->>API : Validate fields
API->>RL : save_config(config)
RL->>Redis : SET config : {client_key} JSON
Redis-->>RL : OK
RL-->>API : Ok
API-->>Admin : 200 OK
Admin->>Eval : GET /evaluate?client_key=...
Eval->>RL2 : get_config(client_key)
RL2->>Redis : GET config : {client_key}
Redis-->>RL2 : JSON
RL2->>RL2 : evaluate(config)
RL2->>Scripts : invoke token_bucket.lua or sliding_window.lua
Scripts-->>RL2 : {allowed, remaining, reset}
RL2-->>Eval : RateLimitResult
Eval-->>Admin : 200/429 + X-RateLimit-* headers
```

**Diagram sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### ClientConfig Data Model
- Fields:
  - client_key: string; identifies the client or logical group
  - algorithm: enum; TokenBucket or SlidingWindow
  - limit: integer > 0; max burst or window quota
  - window_seconds: optional integer > 0; required for SlidingWindow
  - refill_rate: optional integer > 0; required for TokenBucket
- Defaults:
  - When evaluating, if refill_rate is missing it defaults to 1
  - If window_seconds is missing, it defaults to 60 seconds
- Serialization:
  - snake_case naming
  - Optional fields are omitted when null during serialization

Validation rules enforced by the admin handler:
- limit must be greater than 0
- For TokenBucket: refill_rate must be present and greater than 0
- For SlidingWindow: window_seconds must be present and greater than 0

Practical modeling patterns:
- Per-user limits: set client_key to a user identifier
- Tiered API quotas: use a group key (e.g., plan_tier) to share limits across users
- Geographic restrictions: include region code in client_key to apply regional policies

**Section sources**
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)

### Dynamic Configuration Updates (Admin API)
- Endpoint: POST /admin/config
- Request body: ClientConfig JSON
- Behavior:
  - Validates fields
  - Persists configuration under Redis key config:{client_key}
  - Returns 200 OK on success
- No restart required: subsequent evaluations read the latest config from Redis

Operational notes:
- Idempotent updates: repeated calls overwrite previous values
- Immediate effect: new configs apply to next evaluation call

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)

### Evaluation Flow and Headers
- Endpoint: GET /evaluate?client_key=...
- Behavior:
  - Retrieves ClientConfig from Redis
  - Evaluates using the selected algorithm’s Lua script
  - Records stats asynchronously
  - Responds with HTTP status and rate limit headers:
    - X-RateLimit-Limit
    - X-RateLimit-Remaining
    - X-RateLimit-Reset

Headers semantics:
- Limit: configured limit value
- Remaining: tokens or slots left after this request
- Reset: approximate time (seconds) until the bucket/window resets

**Section sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)

### Persistence and Storage Layout
- Configuration storage:
  - Key pattern: config:{client_key}
  - Value: JSON representation of ClientConfig
- Rate limit state:
  - TokenBucket: key ratelimit:{client_key}; hash fields tokens and last_refill_ts; TTL 1500 seconds
  - SlidingWindow: key ratelimit:{client_key}:window; sorted set of timestamps; TTL equals window duration
- Stats storage:
  - Key pattern: stats:{client_key}; hash fields requests and denied; TTL 3600 seconds

Backup and restore procedures:
- Backup:
  - Dump all keys matching config:* and ratelimit:* and stats:* using Redis tools (e.g., redis-cli --scan)
  - Export to file or external storage
- Restore:
  - Load exported data back into Redis
  - Ensure key patterns match expected formats
- Caution:
  - Restoring live state may affect ongoing rate limiting behavior; prefer restoring only configuration keys for safe rollbacks

**Section sources**
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

### Versioning and Rollback Strategies
- Current implementation does not include explicit version fields or history.
- Recommended approach:
  - Maintain a separate Redis key for each client_key pointing to a versioned configuration snapshot (e.g., config:{client_key}:v{N})
  - Keep a pointer key config:{client_key} referencing the active version
  - On rollback, switch the pointer to a previous version
  - Optionally store audit entries under a dedicated key space (e.g., audit:config)

Note: These strategies are recommended and not implemented in the current codebase.

[No sources needed since this section proposes general strategies]

### Audit Logging
- The service uses tracing for structured logs but does not implement persistent audit logs for configuration changes.
- Recommended approach:
  - Persist audit events to Redis (e.g., audit:config:{client_key}) or an external logging system
  - Include timestamp, actor, old/new values, and operation type

Note: Not implemented in the current codebase.

[No sources needed since this section proposes general strategies]

### Practical Configuration Scenarios
- Per-user limits:
  - Set client_key to a unique user ID
  - Choose TokenBucket for smooth bursts or SlidingWindow for strict windows
- API tier management:
  - Use a shared client_key per tier (e.g., free, pro, enterprise)
  - Adjust limit and window/refill_rate accordingly
- Geographic-based restrictions:
  - Include region code in client_key (e.g., us-east-1)
  - Apply stricter limits per region if needed

[No sources needed since this section provides conceptual usage patterns]

## Dependency Analysis
High-level dependencies:
- Axum routes expose admin and evaluation endpoints
- Handlers depend on models and error types
- RateLimiter depends on Redis pool and Lua scripts
- StatsCollector records metrics asynchronously

```mermaid
graph LR
M["main.rs"] --> H["handlers.rs"]
H --> MD["models.rs"]
H --> RL["rate_limit.rs"]
H --> ST["stats.rs"]
RL --> REDIS["Redis"]
RL --> LB["token_bucket.lua"]
RL --> SW["sliding_window.lua"]
ST --> REDIS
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
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Performance Considerations
- Atomic evaluation:
  - Lua scripts ensure consistent reads/writes in Redis, avoiding race conditions
- Timeouts and TTLs:
  - TokenBucket keys expire after 1500 seconds when idle
  - SlidingWindow keys expire after the configured window duration
  - Stats keys expire after 3600 seconds
- Asynchronous stats recording:
  - Stats are recorded in background tasks to minimize latency on hot paths
- Connection pooling:
  - Redis connections are pooled via deadpool-redis for efficient reuse

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and resolutions:
- Validation errors:
  - Missing or invalid fields (limit, window_seconds, refill_rate) result in 400 Bad Request
  - Check algorithm-specific requirements and ensure positive integers
- Client not found:
  - GET /evaluate returns 404 if no configuration exists for the provided client_key
  - Configure the client first via POST /admin/config
- Redis connectivity:
  - 503 Service Unavailable indicates connection pool errors
  - Verify REDIS_URL environment variable and network access
- Internal errors:
  - 500 Internal Server Error may indicate serialization or unexpected failures
  - Inspect service logs for details

Operational tips:
- Use health check endpoint to verify Redis connectivity and instance identity
- Monitor dashboard for deny rates and adjust limits accordingly

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [main.rs:71-80](file://src/main.rs#L71-L80)

## Conclusion
The service supports dynamic configuration management without restarts, with robust validation and persistence in Redis. While explicit versioning and audit logging are not implemented, recommended patterns can be layered atop the existing architecture. The design emphasizes atomic enforcement via Lua scripts and low-latency evaluation, with observability through headers and a dashboard.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### API Reference Summary
- POST /admin/config
  - Body: ClientConfig JSON
  - Success: 200 OK
  - Errors: 400 Validation, 500 Internal
- GET /evaluate?client_key=...
  - Response: 200 OK or 429 Too Many Requests
  - Headers: X-RateLimit-Limit, X-RateLimit-Remaining, X-RateLimit-Reset
  - Errors: 404 Not Found, 500 Internal
- GET /health
  - Response: JSON with status and instance_id
- GET /stats
  - Response: Array of ClientStats objects
- GET /dashboard
  - Response: HTML dashboard page

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [dashboard.html:1-163](file://src/dashboard.html#L1-163)