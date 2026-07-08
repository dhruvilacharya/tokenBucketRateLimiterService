# Client Configuration API

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [config.rs](file://src/config.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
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
This document provides detailed API documentation for the client configuration endpoint used to set per-client rate limiting policies. The endpoint accepts a JSON payload describing the algorithm and parameters, validates them, persists the configuration, and returns a concise success response. It also includes guidance on security considerations and best practices for managing rate limiting policies.

## Project Structure
The application is an Axum-based HTTP service that exposes administrative and operational endpoints. The configuration endpoint is mounted at /admin/config and handled by a dedicated handler that validates input and persists the policy via Redis.

```mermaid
graph TB
A["HTTP Client"] --> B["Axum Router<br/>/admin/config POST"]
B --> C["configure_client Handler"]
C --> D["RateLimiter.save_config()"]
D --> E["Redis SET config:{client_key}"]
C --> F["JSON Response {status: ok}"]
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)

## Core Components
- Endpoint: POST /admin/config
- Request body: ClientConfig (see schema below)
- Success response: JSON with status "ok"
- Error responses: Validation errors and other AppError variants mapped to appropriate HTTP status codes

ClientConfig Schema
- Fields
  - client_key: string (required). Unique identifier for the client.
  - algorithm: enum (required). One of token_bucket or sliding_window.
  - limit: integer (required). Maximum number of requests allowed under the chosen algorithm. Must be > 0.
  - refill_rate: integer (optional). Required when algorithm is token_bucket. Must be > 0.
  - window_seconds: integer (optional). Required when algorithm is sliding_window. Must be > 0.

Validation Rules
- limit must be greater than 0.
- If algorithm is token_bucket:
  - refill_rate must be provided and greater than 0.
- If algorithm is sliding_window:
  - window_seconds must be provided and greater than 0.

Response Format
- Success: 200 OK with body {"status": "ok"}
- Errors:
  - 400 Bad Request for validation failures, body {"error": "<message>"}
  - 500 Internal Server Error for internal issues, body {"error": "<message>"}
  - 503 Service Unavailable for pool-related issues, body {"error": "<message>"}

Security Considerations
- The /admin/config endpoint is administrative; it should be protected by authentication and authorization mechanisms (e.g., mTLS, API keys, JWT bearer tokens, IP allowlists).
- Restrict network access to this route to trusted networks or management planes.
- Log all configuration changes with audit details (who, what, when) and consider immutable audit storage.
- Validate and sanitize client_key to prevent key injection into Redis keys.
- Enforce least privilege: only authorized services/users can call this endpoint.

Best Practices for Rate Limiting Policy Management
- Use descriptive, stable client_key values (e.g., service names or tenant IDs).
- Start with conservative limits and adjust based on observed usage and error rates.
- Prefer token_bucket for bursty workloads; prefer sliding_window for steady-state throughput control.
- Keep refill_rate and window_seconds aligned with expected traffic patterns and SLAs.
- Monitor stats and reset times; tune parameters to avoid excessive denials or resource exhaustion.
- Version your policies and maintain change history for rollback capability.

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:26-56](file://src/config.rs#L26-L56)

## Architecture Overview
The configuration flow involves receiving a JSON request, validating fields, persisting the policy to Redis, and returning a minimal success response.

```mermaid
sequenceDiagram
participant Client as "Admin Client"
participant Router as "Axum Router"
participant Handler as "configure_client"
participant Limiter as "RateLimiter"
participant Redis as "Redis"
Client->>Router : POST /admin/config {ClientConfig}
Router->>Handler : invoke configure_client
Handler->>Handler : validate limit, algorithm, conditional params
alt Valid
Handler->>Limiter : save_config(config)
Limiter->>Redis : SET config : {client_key}
Redis-->>Limiter : OK
Limiter-->>Handler : Ok(())
Handler-->>Client : 200 OK {"status" : "ok"}
else Invalid
Handler-->>Client : 400 Bad Request {"error" : "..."}
end
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)

## Detailed Component Analysis

### Endpoint: POST /admin/config
- Purpose: Persist a new or updated rate limiting policy for a given client_key.
- Request Body: ClientConfig JSON object.
- Behavior:
  - Validates limit > 0.
  - For token_bucket: ensures refill_rate is present and > 0.
  - For sliding_window: ensures window_seconds is present and > 0.
  - Persists configuration to Redis under key config:{client_key}.
  - Returns 200 OK with {"status": "ok"} on success.

Request Examples
- Token Bucket Algorithm
  - curl -X POST http://localhost:8080/admin/config \
      -H "Content-Type: application/json" \
      -d '{"client_key":"svc-a","algorithm":"token_bucket","limit":10,"refill_rate":2}'
- Sliding Window Algorithm
  - curl -X POST http://localhost:8080/admin/config \
      -H "Content-Type: application/json" \
      -d '{"client_key":"svc-b","algorithm":"sliding_window","limit":100,"window_seconds":60}'

Success Response
- Status: 200 OK
- Body: {"status": "ok"}

Error Responses
- 400 Bad Request: Validation failure
  - Example messages include missing or non-positive limit, missing or non-positive refill_rate for token_bucket, or missing or non-positive window_seconds for sliding_window.
  - Body: {"error": "<validation message>"}
- 500 Internal Server Error: Unexpected server-side issue
  - Body: {"error": "<internal message>"}
- 503 Service Unavailable: Redis pool error
  - Body: {"error": "<pool error message>"}

Notes
- The endpoint does not return the persisted configuration; clients should treat the success response as confirmation of acceptance.
- Conditional fields are omitted from serialization if not provided, but validation enforces their presence when required by the selected algorithm.

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [config.rs:26-56](file://src/config.rs#L26-L56)

### Data Model: ClientConfig
- Fields and types
  - client_key: String
  - algorithm: AlgorithmType (token_bucket | sliding_window)
  - limit: u32
  - window_seconds: Option<u32>
  - refill_rate: Option<u32>
- Serialization behavior
  - Optional fields are omitted when None.
  - Enum uses snake_case naming in JSON.

Validation Logic
- limit must be > 0.
- If algorithm == token_bucket:
  - refill_rate must be Some and > 0.
- If algorithm == sliding_window:
  - window_seconds must be Some and > 0.

**Section sources**
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [handlers.rs:17-36](file://src/handlers.rs#L17-L36)

### Persistence Layer: RateLimiter.save_config
- Stores the serialized ClientConfig under Redis key config:{client_key}.
- Uses a connection from the Redis pool and sets the value atomically.
- Propagates Redis/pool errors as AppError variants.

**Section sources**
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)

### Error Handling: AppError Mapping
- Validation -> 400 Bad Request with {"error": "..."}
- Pool -> 503 Service Unavailable with {"error": "..."}
- Internal -> 500 Internal Server Error with {"error": "..."}
- NotFound -> 404 Not Found with {"error": "..."}
- Redis -> 500 Internal Server Error with {"error": "..."}

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)

### Algorithm Implementations (Context)
- Token Bucket Lua script manages tokens and refill over time using Redis hash fields and TTL.
- Sliding Window Lua script maintains a sorted set of timestamps within a window and enforces counts against the configured limit.

These scripts are invoked during evaluation (not configuration), but understanding them helps interpret how limit, refill_rate, and window_seconds influence behavior after configuration.

**Section sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Dependency Analysis
The configuration endpoint depends on routing setup, handler logic, model definitions, and persistence through the rate limiter abstraction backed by Redis.

```mermaid
graph LR
Main["main.rs<br/>Router::route('/admin/config', post(...))"] --> Handlers["handlers.rs<br/>configure_client"]
Handlers --> Models["models.rs<br/>ClientConfig, AlgorithmType"]
Handlers --> ConfigErr["config.rs<br/>AppError mapping"]
Handlers --> Limiter["rate_limit.rs<br/>save_config()"]
Limiter --> Redis["Redis (SET config:{client_key})"]
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)

## Performance Considerations
- Configuration writes are single Redis SET operations and are lightweight.
- Avoid frequent reconfiguration bursts; batch updates where possible.
- Ensure Redis pool sizing matches expected concurrency to minimize contention.
- Choose algorithms and parameters that align with workload characteristics to reduce evaluation overhead.

## Troubleshooting Guide
Common Issues and Resolutions
- 400 Bad Request due to invalid limit
  - Ensure limit is a positive integer.
- 400 Bad Request for token_bucket without refill_rate or with refill_rate <= 0
  - Provide a positive refill_rate alongside token_bucket.
- 400 Bad Request for sliding_window without window_seconds or with window_seconds <= 0
  - Provide a positive window_seconds alongside sliding_window.
- 503 Service Unavailable
  - Check Redis connectivity and pool health.
- 500 Internal Server Error
  - Inspect server logs for stack traces and underlying causes.

Operational Checks
- Verify the configuration was stored by querying the Redis key config:{client_key}.
- Confirm the evaluate endpoint returns expected headers and statuses after configuration.

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [config.rs:26-56](file://src/config.rs#L26-L56)

## Conclusion
The POST /admin/config endpoint provides a simple, validated interface for defining per-client rate limiting policies. By adhering to the schema and validation rules, operators can reliably configure token bucket or sliding window strategies. Protect the admin route, monitor outcomes, and tune parameters iteratively to achieve desired performance and reliability targets.

## Appendices

### Complete Request/Response Reference
- Endpoint: POST /admin/config
- Content-Type: application/json
- Request Body: ClientConfig
  - client_key: string
  - algorithm: "token_bucket" | "sliding_window"
  - limit: integer (> 0)
  - refill_rate: integer (> 0) when algorithm is "token_bucket"
  - window_seconds: integer (> 0) when algorithm is "sliding_window"
- Success Response: 200 OK
  - Body: {"status": "ok"}
- Error Responses:
  - 400 Bad Request: {"error": "<validation message>"}
  - 500 Internal Server Error: {"error": "<internal message>"}
  - 503 Service Unavailable: {"error": "<pool error message>"}

### Security Checklist
- Require authentication and authorization for /admin/* routes.
- Restrict access to trusted networks or management interfaces.
- Audit all configuration changes.
- Sanitize client_key inputs to prevent key injection.
- Rotate credentials and enforce TLS for transport security.