# Configuration Errors and Validation

<cite>
**Referenced Files in This Document**
- [config.rs](file://src/config.rs)
- [main.rs](file://src/main.rs)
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
This document provides a comprehensive troubleshooting guide for configuration-related issues and validation errors in the application. It focuses on:
- Common configuration mistakes (invalid Redis URLs, incorrect server addresses, malformed client configurations)
- Configuration validation rules and API error responses
- Step-by-step debugging workflows for environment variables, file-based configuration, and runtime updates
- Valid and invalid configuration schemas with explanations of constraint violations
- Migration considerations and backwards compatibility concerns

The goal is to help operators and developers quickly diagnose and resolve configuration problems while understanding how the system validates and processes configuration data at startup and during runtime.

## Project Structure
The project is an Axum-based HTTP service that uses Redis as a shared backend for rate limiting and statistics. Configuration is primarily loaded from environment variables with optional .env file support. Client-specific rate-limiting policies are configured at runtime via an admin endpoint and persisted in Redis.

```mermaid
graph TB
subgraph "Process"
A["main.rs<br/>startup, router, bind"] --> B["config.rs<br/>AppConfig, AppError"]
A --> C["handlers.rs<br/>/admin/config, /evaluate, /health, /stats"]
C --> D["rate_limit.rs<br/>RateLimiter"]
C --> E["stats.rs<br/>StatsCollector"]
D --> F["Redis Pool (deadpool-redis)"]
E --> F
D --> G["Lua Scripts<br/>token_bucket.lua, sliding_window.lua"]
end
```

**Diagram sources**
- [main.rs:20-58](file://src/main.rs#L20-L58)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [handlers.rs:13-86](file://src/handlers.rs#L13-L86)
- [rate_limit.rs:12-95](file://src/rate_limit.rs#L12-L95)
- [stats.rs:6-108](file://src/stats.rs#L6-L108)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Core Components
- AppConfig: Loads REDIS_URL, SERVER_ADDR, INSTANCE_ID from environment variables with defaults.
- AppError: Centralized error type mapping to HTTP status codes and JSON bodies.
- RateLimiter: Persists and retrieves client configs in Redis; evaluates requests using Lua scripts.
- StatsCollector: Records request/deny counts asynchronously in Redis.
- Handlers: Expose endpoints for health, stats, dashboard, client configuration, and evaluation.

Key responsibilities:
- Startup configuration loading and server binding
- Runtime client policy configuration and validation
- Redis connectivity and pool management
- Request evaluation and response headers

**Section sources**
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:13-86](file://src/handlers.rs#L13-L86)
- [rate_limit.rs:12-95](file://src/rate_limit.rs#L12-L95)
- [stats.rs:6-108](file://src/stats.rs#L6-L108)

## Architecture Overview
The application initializes configuration from environment variables, creates a Redis connection pool, sets up the Axum router, binds to the configured address, and serves requests. Client configuration is validated and stored in Redis; evaluation uses Lua scripts for atomic operations.

```mermaid
sequenceDiagram
participant Proc as "Process"
participant Main as "main.rs"
participant Cfg as "config.rs"
participant Redis as "Redis"
participant Router as "Axum Router"
participant Hdl as "handlers.rs"
participant RL as "rate_limit.rs"
participant ST as "stats.rs"
Proc->>Main : start
Main->>Cfg : AppConfig : : from_env()
Cfg-->>Main : AppConfig{redis_url, server_addr, instance_id}
Main->>Redis : create_pool(redis_url)
Redis-->>Main : Pool
Main->>Router : build routes + state
Main->>Main : TcpListener.bind(server_addr)
Main->>Router : serve(listener)
Note over Router,Hdl : Requests arrive
Router->>Hdl : POST /admin/config or GET /evaluate
alt configure_client
Hdl->>RL : save_config(ClientConfig)
RL->>Redis : SET config : {client_key}
RL-->>Hdl : Ok
Hdl-->>Router : 200 OK
else evaluate
Hdl->>RL : get_config(client_key)
RL->>Redis : GET config : {client_key}
RL-->>Hdl : ClientConfig or NotFound
Hdl->>RL : evaluate(ClientConfig)
RL->>Redis : invoke Lua script
RL-->>Hdl : RateLimitResult
Hdl->>ST : record(client_key, allowed)
ST->>Redis : HINCRBY stats : * (async)
Hdl-->>Router : 200 or 429 with headers
end
```

**Diagram sources**
- [main.rs:20-58](file://src/main.rs#L20-L58)
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [handlers.rs:13-86](file://src/handlers.rs#L13-L86)
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

## Detailed Component Analysis

### Configuration Loading and Defaults
- Environment variables:
  - REDIS_URL: URL used to create the Redis pool. If missing, defaults to a local Redis instance.
  - SERVER_ADDR: TCP address to bind the HTTP server. If missing, defaults to all interfaces on port 8080.
  - INSTANCE_ID: Identifier for this process instance. If missing, defaults to a generated value including the process ID.
- The .env file is loaded automatically if present.

Common pitfalls:
- Missing REDIS_URL leads to connecting to default local Redis; ensure it points to the intended instance.
- Incorrect SERVER_ADDR can cause bind failures or unreachable services.
- INSTANCE_ID not set may reduce observability across multiple instances.

Validation behavior:
- No explicit format validation is performed at load time for these fields. Invalid values surface later when attempting to connect or bind.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [main.rs:24-34](file://src/main.rs#L24-L34)
- [main.rs:49-53](file://src/main.rs#L49-L53)

### Error Model and API Responses
All application errors map to structured JSON responses with appropriate HTTP status codes:
- Redis errors: 500 Internal Server Error
- Pool errors: 503 Service Unavailable
- Not found: 404 Not Found
- Validation errors: 400 Bad Request
- Internal errors: 500 Internal Server Error

Response body shape:
- { "error": "<message>" }

Operational guidance:
- Inspect the "error" field to identify the root cause.
- Use health checks to verify Redis connectivity before relying on other endpoints.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)

### Client Configuration Schema and Validation Rules
Client configuration is submitted via POST /admin/config. The schema includes:
- client_key: string identifier for the client
- algorithm: one of token_bucket or sliding_window
- limit: integer greater than 0
- window_seconds: required and > 0 for sliding_window
- refill_rate: required and > 0 for token_bucket

Validation rules enforced by the handler:
- limit must be greater than zero
- For token_bucket: refill_rate must be present and greater than zero
- For sliding_window: window_seconds must be present and greater than zero

If validation fails, the API returns 400 Bad Request with a descriptive message.

Example valid payloads:
- Token bucket: { "client_key": "api-client", "algorithm": "token_bucket", "limit": 100, "refill_rate": 10 }
- Sliding window: { "client_key": "web-client", "algorithm": "sliding_window", "limit": 50, "window_seconds": 60 }

Example invalid payloads and expected errors:
- limit equals 0: returns 400 with a message indicating limit must be greater than zero
- token_bucket without refill_rate or with refill_rate equal to 0: returns 400 with a message indicating refill_rate is required and must be greater than zero
- sliding_window without window_seconds or with window_seconds equal to 0: returns 400 with a message indicating window_seconds is required and must be greater than zero

Note: The exact wording of messages matches the implementation’s validation logic.

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [models.rs:1-38](file://src/models.rs#L1-L38)

### Evaluation Endpoint Behavior and Headers
GET /evaluate?client_key=... performs a rate limit check:
- Retrieves the client configuration from Redis
- Evaluates using the appropriate Lua script
- Returns 200 OK if allowed, 429 Too Many Requests if denied
- Includes rate limit headers:
  - X-RateLimit-Limit
  - X-RateLimit-Remaining
  - X-RateLimit-Reset

Missing client configuration results in a 404 Not Found.

**Section sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:40-94](file://src/rate_limit.rs#L40-L94)

### Health Check and Redis Connectivity
GET /health verifies Redis connectivity by sending PING through the pool. On success, returns 200 OK with status and instance_id. Failures propagate as Redis or pool errors mapped to 500 or 503 respectively.

Use this endpoint to validate Redis availability and correct REDIS_URL configuration.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:26-56](file://src/config.rs#L26-L56)

### Statistics Endpoint
GET /stats returns aggregated per-client statistics collected asynchronously. These counters are incremented in Redis and expire after a fixed TTL.

**Section sources**
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [stats.rs:16-108](file://src/stats.rs#L16-L108)

## Dependency Analysis
External dependencies relevant to configuration and validation:
- dotenvy: loads .env files into environment variables
- deadpool-redis: manages Redis connection pools
- redis: low-level Redis client
- axum: HTTP framework and routing
- serde_json: serialization/deserialization for configuration payloads

Potential coupling points:
- main.rs depends on AppConfig for startup and binding
- handlers.rs depends on models.rs for payload parsing and validation
- rate_limit.rs depends on Lua scripts for atomic algorithms
- stats.rs depends on Redis for asynchronous metrics

```mermaid
graph LR
Cargo["Cargo.toml"] --> Axum["axum"]
Cargo --> Tokio["tokio"]
Cargo --> Redis["redis"]
Cargo --> Deadpool["deadpool-redis"]
Cargo --> Dotenvy["dotenvy"]
Cargo --> Serde["serde + serde_json"]
Main["main.rs"] --> Cfg["config.rs"]
Main --> Hdl["handlers.rs"]
Hdl --> Models["models.rs"]
Hdl --> RL["rate_limit.rs"]
Hdl --> Stats["stats.rs"]
RL --> LuaTB["token_bucket.lua"]
RL --> LuaSW["sliding_window.lua"]
```

**Diagram sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [main.rs:1-18](file://src/main.rs#L1-L18)
- [handlers.rs:1-12](file://src/handlers.rs#L1-L12)
- [rate_limit.rs:1-10](file://src/rate_limit.rs#L1-L10)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Performance Considerations
- Redis pool creation occurs once at startup; ensure REDIS_URL points to a reachable and appropriately sized Redis instance.
- Stats recording is fire-and-forget to avoid blocking request paths; transient Redis errors are logged but do not fail requests.
- Lua scripts execute atomically in Redis, minimizing contention and ensuring consistent rate limiting behavior.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide

### Common Configuration Mistakes and Fixes

- Invalid REDIS_URL
  - Symptoms:
    - Startup failure when creating the Redis pool
    - Health check returns 500 or 503
  - Causes:
    - Malformed URL scheme or host/port
    - Network unreachable or authentication missing
  - Fixes:
    - Ensure REDIS_URL follows the expected scheme and contains a valid host and port
    - Verify network reachability and credentials if applicable
    - Use GET /health to confirm connectivity after changes

- Incorrect SERVER_ADDR
  - Symptoms:
    - Startup failure when binding the listener
  - Causes:
    - Address already in use
    - Invalid host or port
  - Fixes:
    - Choose a free port and accessible interface
    - Confirm firewall and container networking settings

- Malformed Client Configurations
  - Symptoms:
    - POST /admin/config returns 400 Bad Request
  - Causes:
    - limit equals 0
    - token_bucket missing refill_rate or refill_rate equals 0
    - sliding_window missing window_seconds or window_seconds equals 0
  - Fixes:
    - Provide positive integers for limit and required parameters based on algorithm
    - Validate payload structure before submission

### Configuration Validation Rules Summary
- Global (environment):
  - REDIS_URL: Must be a valid Redis URL recognized by the Redis client library
  - SERVER_ADDR: Must be a valid TCP address suitable for binding
  - INSTANCE_ID: Optional; defaults to a generated value if not provided
- Client (runtime):
  - client_key: non-empty string
  - algorithm: token_bucket or sliding_window
  - limit: integer > 0
  - For token_bucket: refill_rate must be present and > 0
  - For sliding_window: window_seconds must be present and > 0

API error responses:
- 400 Bad Request: Validation error with a descriptive message
- 404 Not Found: Client configuration not found
- 500 Internal Server Error: Redis or internal processing errors
- 503 Service Unavailable: Redis pool errors

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)

### Step-by-Step Debugging Workflows

#### Environment Variable Issues
1. Verify .env presence and variable names:
   - Ensure REDIS_URL, SERVER_ADDR, and INSTANCE_ID are defined as expected
   - Confirm no typos in variable names or values
2. Confirm environment loading:
   - The application loads .env automatically at startup
3. Test connectivity:
   - Call GET /health to validate Redis connectivity
4. Validate server binding:
   - Review logs for “Listening on” message and address
5. Adjust and restart:
   - Update environment variables and restart the process

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [main.rs:24-34](file://src/main.rs#L24-L34)
- [main.rs:49-53](file://src/main.rs#L49-L53)

#### File-Based Configuration Problems
- If using a .env file:
  - Ensure it is located where dotenvy will find it
  - Confirm file permissions allow reading
  - Validate syntax and encoding
- After changes:
  - Restart the application to reload configuration

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)

#### Runtime Configuration Updates
- Configure clients:
  - POST /admin/config with a valid payload
  - Expect 200 OK on success
- Evaluate limits:
  - GET /evaluate?client_key=<key>
  - Check response status and rate limit headers
- Diagnose missing clients:
  - 404 indicates the client has not been configured yet

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)

### Examples of Valid and Invalid Schemas

Valid examples:
- Token bucket:
  - { "client_key": "svc-a", "algorithm": "token_bucket", "limit": 100, "refill_rate": 10 }
- Sliding window:
  - { "client_key": "svc-b", "algorithm": "sliding_window", "limit": 50, "window_seconds": 60 }

Invalid examples and constraints violated:
- limit equals 0: violates limit > 0 rule
- token_bucket without refill_rate or refill_rate equals 0: violates required parameter rule
- sliding_window without window_seconds or window_seconds equals 0: violates required parameter rule

Expected responses:
- 400 Bad Request with a message describing the specific violation

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [models.rs:1-38](file://src/models.rs#L1-L38)

### Backwards Compatibility and Migration Notes
- Current client configuration schema:
  - Required fields: client_key, algorithm, limit
  - Conditional fields: refill_rate for token_bucket, window_seconds for sliding_window
- Potential migration scenarios:
  - Adding new optional fields to client configuration should remain compatible with existing clients
  - Changing required fields or semantics may break older clients; coordinate updates and versioning strategies
- Recommendations:
  - Introduce a version field in client configuration if future breaking changes are anticipated
  - Maintain backward-compatible defaults for optional fields
  - Document deprecation timelines and provide migration guides

[No sources needed since this section provides general guidance]

## Conclusion
This guide consolidates configuration loading, validation, and error handling behaviors observed in the codebase. By following the troubleshooting workflows and adhering to the documented validation rules, operators can quickly resolve configuration issues and maintain reliable rate limiting and monitoring. When planning migrations, consider maintaining backward compatibility and clear deprecation policies to minimize disruption.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### API Reference Summary
- POST /admin/config
  - Purpose: Create or update client rate-limiting configuration
  - Success: 200 OK
  - Failure: 400 Bad Request (validation), 500/503 (internal/pool errors)
- GET /evaluate?client_key=...
  - Purpose: Evaluate whether a request is allowed under the configured policy
  - Success: 200 OK with rate limit headers
  - Denied: 429 Too Many Requests with rate limit headers
  - Not found: 404 Not Found
- GET /health
  - Purpose: Health check and Redis connectivity verification
  - Success: 200 OK with status and instance_id
  - Failure: 500/503 depending on underlying error
- GET /stats
  - Purpose: Retrieve aggregated per-client statistics
  - Success: 200 OK with array of stats
  - Failure: 500/503 depending on underlying error

**Section sources**
- [handlers.rs:13-87](file://src/handlers.rs#L13-L87)
- [config.rs:26-56](file://src/config.rs#L26-L56)