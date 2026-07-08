# Single Instance Deployment

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [handlers.rs](file://src/handlers.rs)
- [stats.rs](file://src/stats.rs)
- [models.rs](file://src/models.rs)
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
This document explains how to deploy the rate limiting service as a single instance. It covers environment configuration, application startup, Redis dependency initialization with connection pooling, graceful shutdown, and step-by-step deployment guidance for development, staging, and production environments. It also includes resource requirements, performance tuning parameters, example configurations, and troubleshooting steps tailored for a single-instance setup.

## Project Structure
The project is a Rust-based HTTP service built with Axum that exposes endpoints to configure clients, evaluate rate limits, and view health and statistics. It uses Redis (with deadpool-redis) for persistence and atomic Lua scripts for rate limiting algorithms.

```mermaid
graph TB
subgraph "Process"
A["main.rs<br/>Entry point"] --> B["config.rs<br/>AppConfig from env"]
A --> C["rate_limit.rs<br/>RateLimiter"]
A --> D["stats.rs<br/>StatsCollector"]
A --> E["handlers.rs<br/>HTTP routes"]
C --> F["scripts/token_bucket.lua"]
C --> G["scripts/sliding_window.lua"]
D --> H["Redis via deadpool-redis Pool"]
E --> I["dashboard.html"]
end
J["Redis Server"] --- H
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- Application state and entrypoint: Initializes tracing, loads configuration, creates a Redis pool, constructs shared services, registers HTTP routes, binds TCP listener, and starts the server with graceful shutdown.
- Configuration: Reads REDIS_URL, SERVER_ADDR, and INSTANCE_ID from environment variables with sensible defaults.
- Rate limiter: Loads embedded Lua scripts and performs token bucket or sliding window evaluations against Redis using an async connection pool.
- Stats collector: Records request/deny counts asynchronously and provides a scan-based stats retrieval endpoint.
- Handlers: Expose endpoints for client configuration, evaluation, health checks, stats, and dashboard.

Key responsibilities:
- main.rs: Orchestration, lifecycle, and server bootstrap.
- config.rs: Environment-driven configuration and error mapping.
- rate_limit.rs: Algorithm execution via Lua scripts and Redis operations.
- stats.rs: Asynchronous metrics recording and retrieval.
- handlers.rs: HTTP interface and response shaping.

**Section sources**
- [main.rs:14-59](file://src/main.rs#L14-L59)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)

## Architecture Overview
The service runs as a single process exposing HTTP endpoints. It maintains a shared Redis connection pool and uses Lua scripts for atomic rate limit decisions. The stats collector records metrics asynchronously without blocking request paths.

```mermaid
sequenceDiagram
participant Client as "Client"
participant App as "Axum Router"
participant Handler as "evaluate handler"
participant Limiter as "RateLimiter"
participant Redis as "Redis (Lua)"
participant Stats as "StatsCollector"
Client->>App : GET /evaluate?client_key=...
App->>Handler : invoke evaluate()
Handler->>Limiter : get_config(client_key)
Limiter-->>Handler : ClientConfig
Handler->>Limiter : evaluate(ClientConfig)
Limiter->>Redis : execute Lua script (atomic)
Redis-->>Limiter : {allowed, remaining, reset}
Limiter-->>Handler : RateLimitResult
Handler->>Stats : record(client_key, allowed)
Handler-->>Client : Response + headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

## Detailed Component Analysis

### Application Startup and Lifecycle
- Tracing is initialized at process start.
- Configuration is loaded from environment variables with defaults.
- A Redis connection pool is created using tokio runtime integration.
- Shared AppState holds Arc-wrapped RateLimiter, StatsCollector, and instance_id.
- Routes are registered and served over a Tokio TCP listener.
- Graceful shutdown listens for SIGINT (Ctrl+C).

```mermaid
flowchart TD
Start(["Process start"]) --> InitTracing["Initialize tracing"]
InitTracing --> LoadCfg["Load AppConfig from env"]
LoadCfg --> CreatePool["Create Redis pool (deadpool-redis)"]
CreatePool --> BuildState["Build AppState (limiter, stats, instance_id)"]
BuildState --> RegisterRoutes["Register HTTP routes"]
RegisterRoutes --> BindListener["Bind TCP listener"]
BindListener --> Serve["Start axum::serve with graceful shutdown"]
Serve --> ShutdownSignal{"SIGINT received?"}
ShutdownSignal --> |Yes| Graceful["Log graceful shutdown"]
ShutdownSignal --> |No| Serve
```

**Diagram sources**
- [main.rs:20-59](file://src/main.rs#L20-L59)
- [config.rs:12-24](file://src/config.rs#L12-L24)

**Section sources**
- [main.rs:20-59](file://src/main.rs#L20-L59)
- [config.rs:12-24](file://src/config.rs#L12-L24)

### Environment Variables and Defaults
- REDIS_URL: Redis connection URL; default points to localhost on standard port if not provided.
- SERVER_ADDR: Address and port the HTTP server binds to; default is all interfaces on port 8080.
- INSTANCE_ID: Unique identifier for this instance; defaults to a generated value including process id.

These values are consumed during startup to initialize logging, Redis pool, and route context.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [main.rs:24-39](file://src/main.rs#L24-L39)

### Redis Connection Pooling
- The service uses deadpool-redis configured from REDIS_URL and running on the Tokio runtime.
- The pool is shared across RateLimiter and StatsCollector.
- Health check validates connectivity by executing PING through the pool.

Operational implications:
- Ensure the Redis server is reachable from the host running the service.
- Tune pool size and timeouts based on expected concurrency and latency targets.

**Section sources**
- [main.rs:31-39](file://src/main.rs#L31-L39)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

### Graceful Shutdown Handling
- The server is started with a graceful shutdown hook that waits for Ctrl+C.
- On signal, it logs a shutdown message and allows in-flight requests to complete before exiting.

Best practices:
- Use container orchestration signals (e.g., SIGTERM) mapped to SIGINT if necessary.
- Ensure external load balancers drain connections before stopping the process.

**Section sources**
- [main.rs:55-66](file://src/main.rs#L55-L66)

### Rate Limiting Algorithms (Lua Scripts)
- Token Bucket: Maintains tokens and last refill timestamp; refills proportionally to elapsed time; caps at burst limit; sets TTL for idle eviction.
- Sliding Window: Uses a sorted set to track request timestamps within a window; removes expired entries; enforces limit per window duration.

Both scripts return decision results used to compute allowed/remaining/reset fields.

```mermaid
flowchart TD
A["Evaluate request"] --> B{"Algorithm"}
B --> |Token Bucket| T["Load tokens & last_refill_ts"]
T --> U["Compute new_tokens = tokens + elapsed_ms * refill_rate / 1000"]
U --> V{"new_tokens >= 1?"}
V --> |Yes| W["Decrement tokens, persist, EXPIRE key"]
V --> |No| X["Deny, persist no change"]
B --> |Sliding Window| S["Remove entries outside window"]
S --> Y{"count < limit?"}
Y --> |Yes| Z["Add entry with score=timestamp, PEXPIRE key"]
Y --> |No| AA["Deny"]
```

**Diagram sources**
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)
- [sliding_window.lua:15-38](file://src/scripts/sliding_window.lua#L15-L38)

**Section sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-39)

### Statistics Collection
- Record calls are fire-and-forget: they spawn background tasks to increment counters and set expiry.
- Retrieval scans keys matching a pattern and aggregates counts into a list of client stats.

Operational notes:
- Stats are stored in Redis hashes with TTLs to avoid unbounded growth.
- SCAN-based retrieval avoids blocking the server on large datasets.

**Section sources**
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)

### HTTP Endpoints
- POST /admin/config: Configure a client’s rate limit policy.
- GET /evaluate: Evaluate whether a request should be allowed.
- GET /health: Health check returning status and instance_id.
- GET /stats: Retrieve aggregated client stats.
- GET /dashboard: Serve a static HTML dashboard that polls /stats.

Response headers include rate limit metadata such as limit, remaining, and reset.

**Section sources**
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

## Dependency Analysis
External dependencies and their roles:
- axum: HTTP framework and routing.
- tokio: Async runtime with full features.
- redis: Redis client with tokio support.
- deadpool-redis: Connection pooling for Redis.
- serde/serde_json: Serialization/deserialization.
- chrono: Time utilities for timestamps.
- dotenvy: Optional .env loading.
- tracing/tracing-subscriber: Structured logging.
- thiserror: Error type derivation.

Build-time optimizations:
- Release profile enables LTO and reduces codegen units for smaller binaries and faster startup.

```mermaid
graph LR
Main["main.rs"] --> Axum["axum"]
Main --> Tokio["tokio"]
Main --> DP["deadpool-redis"]
DP --> RedisC["redis"]
Main --> Tracing["tracing + tracing-subscriber"]
Main --> Serde["serde + serde_json"]
Main --> Chrono["chrono"]
Main --> Dotenvy["dotenvy"]
Main --> ThisError["thiserror"]
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [main.rs:1-12](file://src/main.rs#L1-L12)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Performance Considerations
- Concurrency model: The service is fully asynchronous using Tokio; ensure your workload does not block the runtime.
- Redis latency: Keep Redis local or in the same region to minimize round-trip times.
- Lua scripts: Atomic operations reduce contention and improve throughput.
- Stats collection: Background recording prevents request path overhead.
- Resource usage: Typical CPU usage is low unless under heavy load; memory footprint depends on Redis data volume and pool size.

Tuning recommendations:
- Adjust pool size based on concurrent request expectations and Redis capacity.
- Monitor Redis memory and eviction policies; consider appropriate TTLs for keys.
- Enable release build optimizations for production deployments.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and resolutions for single instance deployment:

- Cannot connect to Redis
  - Verify REDIS_URL is correct and reachable.
  - Check firewall rules and network ACLs.
  - Confirm Redis is accepting connections on the specified host/port.

- Service fails to bind address
  - Ensure SERVER_ADDR is valid and the port is available.
  - Check permissions for binding to privileged ports.

- Health check returns errors
  - Inspect Redis connectivity and authentication settings.
  - Validate credentials and TLS configuration if applicable.

- High latency or timeouts
  - Review Redis performance and network latency.
  - Tune deadpool-redis pool size and timeouts.
  - Reduce payload sizes and optimize client configurations.

- Dashboard shows no data
  - Ensure /evaluate is being called and stats are recorded.
  - Confirm Redis keys are not expiring too quickly.

- Graceful shutdown not observed
  - Ensure the orchestrator sends SIGINT or map SIGTERM appropriately.
  - Verify no long-running tasks prevent exit.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [stats.rs:49-57](file://src/stats.rs#L49-L57)
- [main.rs:55-66](file://src/main.rs#L55-L66)

## Conclusion
Deploying the rate limiting service as a single instance involves configuring environment variables, initializing a Redis connection pool, starting the HTTP server, and handling graceful shutdown. With Lua-backed algorithms and asynchronous stats collection, the service delivers efficient, scalable rate limiting suitable for development, staging, and production workloads. Proper resource sizing and monitoring will ensure reliable operation.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Step-by-Step Deployment Instructions

#### Development
- Install prerequisites: Rust toolchain, Cargo, and a local Redis server.
- Set environment variables:
  - REDIS_URL: Point to local Redis (default works if not set).
  - SERVER_ADDR: Default 0.0.0.0:8080 is fine.
  - INSTANCE_ID: Optional; defaults to a generated value.
- Build and run:
  - cargo build --release
  - ./target/release/rate-limiter
- Validate:
  - GET http://localhost:8080/health
  - GET http://localhost:8080/dashboard

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [main.rs:49-58](file://src/main.rs#L49-L58)

#### Staging
- Provision a dedicated Redis instance accessible from the host.
- Configure environment variables:
  - REDIS_URL: Staging Redis URL.
  - SERVER_ADDR: Bind to internal interface and port.
  - INSTANCE_ID: Provide a meaningful identifier (e.g., hostname).
- Build with release profile and deploy to the target host.
- Add health checks and readiness probes pointing to /health.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

#### Production
- Use a managed Redis service with high availability and proper security.
- Set secure environment variables:
  - REDIS_URL: Include authentication and TLS if supported.
  - SERVER_ADDR: Bind to private interface only.
  - INSTANCE_ID: Unique per deployment (e.g., pod name).
- Deploy behind a reverse proxy/load balancer with health checks.
- Enable structured logging and monitoring.
- Perform load testing to validate performance and adjust pool size.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [main.rs:31-39](file://src/main.rs#L31-L39)

### Example Configurations

- Development
  - REDIS_URL=redis://127.0.0.1:6379
  - SERVER_ADDR=0.0.0.0:8080
  - INSTANCE_ID=dev-instance

- Staging
  - REDIS_URL=redis://staging-redis.internal:6379
  - SERVER_ADDR=0.0.0.0:8080
  - INSTANCE_ID=staging-hostname

- Production
  - REDIS_URL=redis://user:password@prod-redis.internal:6379/0
  - SERVER_ADDR=0.0.0.0:8080
  - INSTANCE_ID=prod-pod-name

Note: These examples reflect the environment variables consumed by the application.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)

### Resource Requirements and Tuning

- CPU
  - Low baseline usage; spikes under high concurrency.
  - Tune number of worker threads based on CPU cores and latency targets.

- Memory
  - Process memory depends on pool size and active connections.
  - Redis memory usage grows with client keys and stats; ensure TTLs are appropriate.

- Network
  - Minimize latency between service and Redis.
  - Use local or colocated Redis for best performance.

- Pool tuning
  - Increase pool size for higher concurrency.
  - Monitor Redis connection utilization and adjust accordingly.

[No sources needed since this section provides general guidance]

### API Quick Reference

- POST /admin/config
  - Purpose: Configure client rate limit policy.
  - Body: Client configuration object.

- GET /evaluate?client_key=...
  - Purpose: Evaluate whether a request should be allowed.
  - Headers: Returns X-RateLimit-Limit, X-RateLimit-Remaining, X-RateLimit-Reset.

- GET /health
  - Purpose: Health check returning status and instance_id.

- GET /stats
  - Purpose: Retrieve aggregated client stats.

- GET /dashboard
  - Purpose: Serve dashboard UI that polls /stats.

**Section sources**
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)