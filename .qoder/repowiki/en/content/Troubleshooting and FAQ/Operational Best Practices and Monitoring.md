# Operational Best Practices and Monitoring

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [handlers.rs](file://src/handlers.rs)
- [stats.rs](file://src/stats.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [models.rs](file://src/models.rs)
- [dashboard.html](file://src/dashboard.html)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [Cargo.toml](file://Cargo.toml)
- [load_test.js](file://load_test.js)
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
This document provides operational best practices for production deployment and monitoring of the rate limiter service. It covers health checks, readiness and liveness indicators, alerting strategies using metrics from the statistics endpoint, dashboard visualization, structured logging and aggregation, capacity planning and scaling considerations, load testing methodologies, backup and disaster recovery procedures for rate limit state and configuration data, and security hardening with access control and audit logging requirements.

The application is an asynchronous HTTP service built with Axum that enforces per-client rate limits using Redis-backed algorithms (Token Bucket and Sliding Window). It exposes endpoints for client configuration, evaluation, health checks, statistics, and a simple dashboard.

## Project Structure
The project is organized by feature modules:
- Application entrypoint and server setup
- Configuration management
- HTTP handlers for API routes
- Rate limiting logic backed by Lua scripts in Redis
- Statistics collection and retrieval
- Data models
- Embedded dashboard UI
- Load test script

```mermaid
graph TB
A["main.rs<br/>Server bootstrap, routes"] --> B["handlers.rs<br/>HTTP endpoints"]
A --> C["config.rs<br/>AppConfig, error mapping"]
B --> D["rate_limit.rs<br/>RateLimiter"]
B --> E["stats.rs<br/>StatsCollector"]
D --> F["scripts/token_bucket.lua"]
D --> G["scripts/sliding_window.lua"]
E --> H["Redis (deadpool-redis)"]
D --> H
B --> I["dashboard.html<br/>Embedded UI"]
J["load_test.js<br/>k6 load test"] --> B
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [load_test.js:1-143](file://load_test.js#L1-L143)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- Server and routing: The application initializes tracing, loads configuration, creates a Redis connection pool, constructs shared state (rate limiter and stats collector), registers routes, binds to a TCP listener, and serves requests with graceful shutdown on SIGINT.
- Health check: Validates Redis connectivity and returns instance identity.
- Evaluation endpoint: Retrieves client configuration, evaluates rate limit via Redis Lua scripts, records stats asynchronously, and returns standard rate limit headers.
- Stats endpoint: Aggregates per-client request and denial counts stored in Redis hashes.
- Dashboard: Serves a static HTML page that polls /stats and renders real-time tables.
- Configuration: Reads environment variables for Redis URL, server address, and instance ID; maps errors to HTTP responses.

Key implementation references:
- Server bootstrap and routes: [main.rs:20-59](file://src/main.rs#L20-L59)
- Health check handler: [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- Evaluate handler: [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- Stats handler: [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- Stats recording and retrieval: [stats.rs:15-109](file://src/stats.rs#L15-L109)
- Rate limiter evaluate and config persistence: [rate_limit.rs:27-95](file://src/rate_limit.rs#L27-L95)
- App configuration and error mapping: [config.rs:6-57](file://src/config.rs#L6-L57)
- Models used across components: [models.rs:1-39](file://src/models.rs#L1-L39)

**Section sources**
- [main.rs:20-59](file://src/main.rs#L20-L59)
- [handlers.rs:42-87](file://src/handlers.rs#L42-L87)
- [stats.rs:15-109](file://src/stats.rs#L15-L109)
- [rate_limit.rs:27-95](file://src/rate_limit.rs#L27-L95)
- [config.rs:6-57](file://src/config.rs#L6-L57)
- [models.rs:1-39](file://src/models.rs#L1-L39)

## Architecture Overview
The system follows a thin HTTP layer over a stateless compute plane with Redis as the authoritative state store for both rate limit counters and configuration.

```mermaid
sequenceDiagram
participant Client as "Client"
participant Server as "Axum Router"
participant Handler as "evaluate handler"
participant Limiter as "RateLimiter"
participant Redis as "Redis"
participant Stats as "StatsCollector"
Client->>Server : GET /evaluate?client_key=...
Server->>Handler : invoke evaluate()
Handler->>Limiter : get_config(client_key)
Limiter->>Redis : GET config : {client_key}
Redis-->>Limiter : JSON config
Limiter-->>Handler : ClientConfig
Handler->>Limiter : evaluate(config)
Limiter->>Redis : Execute Lua (TokenBucket or SlidingWindow)
Redis-->>Limiter : {allowed, remaining, reset}
Limiter-->>Handler : RateLimitResult
Handler->>Stats : record(client_key, allowed)
Stats->>Redis : HINCRBY stats : {client_key} ...
Handler-->>Client : 200/429 + X-RateLimit-* headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Health Check, Readiness, and Liveness
- Health check endpoint: Performs a PING against Redis and returns status plus instance_id. Suitable for liveness probes if you consider Redis dependency critical. For readiness, add additional checks such as verifying the presence of required configuration keys or Redis cluster reachability.
- Graceful shutdown: The server installs a Ctrl+C signal handler and logs a shutdown message before terminating. Use this to coordinate rolling restarts and drain connections.

Operational guidance:
- Liveness probe: Call /health and expect 200 with a valid instance_id. If Redis is down, treat as unhealthy.
- Readiness probe: Optionally extend /health to verify that at least one client configuration exists or that the Redis pool can execute a lightweight command successfully.
- Startup delay: Add startupProbe behavior in orchestrators to allow initialization time before applying liveness/readiness checks.

References:
- Health endpoint implementation: [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- Server lifecycle and shutdown: [main.rs:20-67](file://src/main.rs#L20-L67)

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [main.rs:20-67](file://src/main.rs#L20-L67)

### Metrics and Alerting Strategy
- Statistics endpoint: Returns per-client aggregated counts of total requests and denied requests. These are stored in Redis hashes under stats:{client_key} with fields requests and denied.
- Dashboard: Polls /stats every few seconds and displays totals, allowed/denied counts, and deny percentage.

Alerting recommendations:
- Deny rate threshold: Alert when deny percentage exceeds a target (e.g., >10% over a 5-minute window).
- Request volume spikes: Alert on sudden increases in total requests per client or globally.
- Redis latency and errors: Monitor Redis latency and connection pool errors; alert on sustained failures.
- Health failures: Alert on consecutive failed health checks.

Implementation references:
- Stats recording (fire-and-forget): [stats.rs:15-58](file://src/stats.rs#L15-L58)
- Stats retrieval (SCAN-based): [stats.rs:60-109](file://src/stats.rs#L60-L109)
- Dashboard polling and rendering: [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

**Section sources**
- [stats.rs:15-109](file://src/stats.rs#L15-L109)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

### Logging Best Practices and Aggregation
- Structured logging: The application initializes tracing-subscriber at startup and emits structured logs for startup and shutdown events.
- Recommendations:
  - Enrich logs with instance_id, client_key, algorithm type, and result flags where appropriate.
  - Use consistent log levels: info for lifecycle events, warn for non-fatal issues (e.g., stats recording failures), error for failures affecting requests.
  - Aggregate logs centrally (e.g., file shipping to a log aggregator) and index by fields like instance_id and client_key.

References:
- Tracing initialization and startup/shutdown logs: [main.rs:22-29](file://src/main.rs#L22-L29), [main.rs:61-66](file://src/main.rs#L61-L66)
- Warning logs for stats failures: [stats.rs:49-55](file://src/stats.rs#L49-L55)

**Section sources**
- [main.rs:22-29](file://src/main.rs#L22-L29)
- [main.rs:61-66](file://src/main.rs#L61-L66)
- [stats.rs:49-55](file://src/stats.rs#L49-L55)

### Capacity Planning and Scaling Considerations
- Statelessness: Each instance is stateless; all state resides in Redis. Scale horizontally by adding instances behind a load balancer.
- Redis throughput: Ensure Redis is sized for expected RPS and key cardinality. Token bucket uses hash fields; sliding window uses sorted sets with TTL equal to window size.
- Connection pooling: deadpool-redis manages connections; tune pool size based on concurrency and Redis capacity.
- Key expiration: Token bucket keys expire after a fixed idle TTL; sliding window keys expire after the window duration. Plan eviction and memory usage accordingly.

References:
- Pool creation and reuse: [main.rs:31-37](file://src/main.rs#L31-L37)
- Token bucket TTL: [token_bucket.lua:41-42](file://src/scripts/token_bucket.lua#L41-L42)
- Sliding window TTL: [sliding_window.lua:32-33](file://src/scripts/sliding_window.lua#L32-L33)

**Section sources**
- [main.rs:31-37](file://src/main.rs#L31-L37)
- [token_bucket.lua:41-42](file://src/scripts/token_bucket.lua#L41-L42)
- [sliding_window.lua:32-33](file://src/scripts/sliding_window.lua#L32-L33)

### Load Testing Methodologies
- k6 script: Provides a burst scenario with multiple virtual users, validates health, configures clients, sends requests, asserts response codes and headers, and verifies stats capture.
- Distributed mode: Supports multiple instance URLs via environment variable and round-robin distribution.
- Thresholds: Enforce latency and failure rate targets.

Usage guidance:
- Configure BASE_URLS for multi-instance tests.
- Adjust vus and duration to simulate realistic traffic patterns.
- Validate that allowed requests do not exceed configured limits and that stats reflect activity.

References:
- Load test configuration and assertions: [load_test.js:9-21](file://load_test.js#L9-L21)
- Health and config setup: [load_test.js:34-87](file://load_test.js#L34-L87)
- Request loop and assertions: [load_test.js:89-107](file://load_test.js#L89-L107)
- Summary and stats verification: [load_test.js:109-143](file://load_test.js#L109-L143)

**Section sources**
- [load_test.js:9-21](file://load_test.js#L9-L21)
- [load_test.js:34-87](file://load_test.js#L34-L87)
- [load_test.js:89-107](file://load_test.js#L89-L107)
- [load_test.js:109-143](file://load_test.js#L109-L143)

### Backup and Disaster Recovery Procedures
- Scope: Back up configuration data and rate limit state.
- Configuration data: Stored under config:{client_key} as JSON strings.
- Rate limit state:
  - Token bucket: Hash fields tokens and last_refill_ts under ratelimit:{client_key}.
  - Sliding window: Sorted set entries under ratelimit:{client_key}:window with scores as timestamps.
- Recommended approach:
  - Periodic snapshots of Redis using native tools (e.g., RDB/AOF backups or managed service snapshots).
  - Export configuration keys periodically for versioned storage.
  - For DR, restore Redis snapshot and reconfigure instances to point to the restored instance.
- Validation: After restore, run the load test to confirm functionality and verify stats endpoint reflects expected values.

References:
- Config persistence: [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)
- Config retrieval: [rate_limit.rs:40-52](file://src/rate_limit.rs#L40-L52)
- Token bucket state structure: [token_bucket.lua:15-44](file://src/scripts/token_bucket.lua#L15-L44)
- Sliding window state structure: [sliding_window.lua:15-35](file://src/scripts/sliding_window.lua#L15-L35)

**Section sources**
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [token_bucket.lua:15-44](file://src/scripts/token_bucket.lua#L15-L44)
- [sliding_window.lua:15-35](file://src/scripts/sliding_window.lua#L15-L35)

### Security Hardening, Access Control, and Audit Logging
- Network exposure: Bind only to internal interfaces in production and place behind a reverse proxy or ingress controller.
- Authentication and authorization:
  - Protect /admin/config with mTLS, JWT, or API key validation at the gateway level.
  - Restrict /dashboard access to authorized networks or require authentication.
- Input validation: The configure_client handler validates required parameters per algorithm; ensure these validations remain enforced.
- Error handling: Errors map to appropriate HTTP status codes and include minimal details. Avoid leaking stack traces or internal state.
- Audit logging: Log administrative actions (e.g., client configuration changes) with user identity, timestamp, and action details.

References:
- Admin route registration: [main.rs:41-47](file://src/main.rs#L41-L47)
- Configuration validation: [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- Error mapping to HTTP statuses: [config.rs:44-56](file://src/config.rs#L44-L56)

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [config.rs:44-56](file://src/config.rs#L44-L56)

## Dependency Analysis
The runtime dependencies define the core capabilities:
- Web framework and async runtime: axum and tokio
- Redis client and connection pooling: redis and deadpool-redis
- Serialization and time utilities: serde, serde_json, chrono
- Environment loading: dotenvy
- Observability: tracing and tracing-subscriber
- Error modeling: thiserror

```mermaid
graph LR
Cargo["Cargo.toml"] --> Axum["axum"]
Cargo --> Tokio["tokio"]
Cargo --> Redis["redis"]
Cargo --> DP["deadpool-redis"]
Cargo --> Serde["serde / serde_json"]
Cargo --> Chrono["chrono"]
Cargo --> Dotenvy["dotenvy"]
Cargo --> Tracing["tracing / tracing-subscriber"]
Cargo --> ThisError["thiserror"]
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

**Section sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

## Performance Considerations
- Redis Lua execution: Both algorithms execute atomically in Redis, minimizing contention and ensuring correctness.
- Asynchronous stats recording: Stats updates are fire-and-forget to avoid blocking request paths; failures are logged as warnings.
- SCAN-based stats retrieval: Non-blocking iteration over stats keys avoids large scans.
- Build optimizations: Release profile enables LTO and single codegen unit for performance.

Recommendations:
- Tune Redis memory policies and TTLs to match workload characteristics.
- Monitor Redis latency and adjust pool sizes to prevent queueing.
- Consider batching or sampling stats writes if overhead becomes significant.

References:
- Stats recording strategy: [stats.rs:15-58](file://src/stats.rs#L15-L58)
- Stats retrieval strategy: [stats.rs:60-109](file://src/stats.rs#L60-L109)
- Lua scripts: [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48), [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- Release profile: [Cargo.toml:19-22](file://Cargo.toml#L19-L22)

**Section sources**
- [stats.rs:15-109](file://src/stats.rs#L15-L109)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [Cargo.toml:19-22](file://Cargo.toml#L19-L22)

## Troubleshooting Guide
Common issues and diagnostics:
- Redis connectivity failures:
  - Symptoms: Health check fails, evaluate returns service unavailable or internal errors.
  - Actions: Verify REDIS_URL, network reachability, and Redis availability. Inspect pool errors.
- Missing client configuration:
  - Symptoms: Evaluate returns not found.
  - Actions: Ensure /admin/config was called with correct client_key and parameters.
- High deny rates:
  - Symptoms: Elevated 429 responses.
  - Actions: Review client configurations and limits; analyze deny percentages via /stats and dashboard.
- Stats inconsistencies:
  - Symptoms: Discrepancies between observed and recorded stats.
  - Actions: Check Redis TTLs and SCAN behavior; review warning logs for stats write failures.

References:
- Health check and Redis PING: [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- Error mapping for Redis/pool/not found/validation/internal: [config.rs:26-56](file://src/config.rs#L26-L56)
- Stats recording warnings: [stats.rs:49-55](file://src/stats.rs#L49-L55)

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [stats.rs:49-55](file://src/stats.rs#L49-L55)

## Conclusion
By implementing robust health checks, leveraging Redis-backed atomic algorithms, and exposing actionable metrics through /stats and the dashboard, the service supports scalable and observable operations. Structured logging, centralized aggregation, and disciplined alerting enable rapid detection and resolution of issues. Horizontal scaling is straightforward due to statelessness, while careful Redis sizing and tuning ensure performance under load. Secure administration endpoints and comprehensive audit logging help meet compliance requirements. Regular load testing and DR drills validate resilience and capacity.

## Appendices

### API Endpoints Reference
- POST /admin/config: Create or update client configuration. Requires validated parameters per algorithm.
- GET /evaluate?client_key=: Evaluates rate limit for a client and returns standard rate limit headers.
- GET /health: Returns service status and instance identity.
- GET /stats: Returns per-client aggregated request and denial counts.
- GET /dashboard: Serves the embedded dashboard UI.

References:
- Route definitions: [main.rs:41-47](file://src/main.rs#L41-L47)
- Handler implementations: [handlers.rs:13-92](file://src/handlers.rs#L13-L92)

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)

### Environment Variables
- REDIS_URL: Redis connection URL.
- SERVER_ADDR: Address to bind the HTTP server.
- INSTANCE_ID: Unique identifier for the running instance.

References:
- Configuration loader: [config.rs:12-24](file://src/config.rs#L12-L24)

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)