# Installation and Setup

<cite>
**Referenced Files in This Document**
- [Cargo.toml](file://Cargo.toml)
- [src/main.rs](file://src/main.rs)
- [src/config.rs](file://src/config.rs)
- [src/handlers.rs](file://src/handlers.rs)
- [src/rate_limit.rs](file://src/rate_limit.rs)
- [src/stats.rs](file://src/stats.rs)
- [src/models.rs](file://src/models.rs)
- [src/scripts/token_bucket.lua](file://src/scripts/token_bucket.lua)
- [src/scripts/sliding_window.lua](file://src/scripts/sliding_window.lua)
- [src/dashboard.html](file://src/dashboard.html)
</cite>

## Table of Contents
1. Introduction
2. Project Structure
3. Core Components
4. Architecture Overview
5. Detailed Component Analysis
6. Dependency Analysis
7. Performance Considerations
8. Troubleshooting Guide
9. Conclusion
10. Appendices

## Introduction
This document provides step-by-step installation and setup instructions for the rate limiting service, including prerequisites, environment configuration, building from source, running development instances, and guidance for production deployment. It also includes verification steps to ensure proper installation and basic functionality testing.

## Project Structure
The project is a Rust application using Axum for HTTP handling, Redis with Lua scripts for atomic rate limiting logic, and Tokio for async runtime. Key modules include:
- Application entrypoint and server setup
- Configuration loading from environment variables
- HTTP handlers for client configuration, evaluation, health checks, stats, and dashboard
- Rate limiter implementation using Redis-backed Lua scripts
- Stats collection and retrieval
- Data models for requests and responses

```mermaid
graph TB
A["src/main.rs"] --> B["src/config.rs"]
A --> C["src/handlers.rs"]
A --> D["src/rate_limit.rs"]
A --> E["src/stats.rs"]
D --> F["src/scripts/token_bucket.lua"]
D --> G["src/scripts/sliding_window.lua"]
C --> H["src/models.rs"]
E --> H
```

**Diagram sources**
- [src/main.rs:1-67](file://src/main.rs#L1-L67)
- [src/config.rs:1-57](file://src/config.rs#L1-L57)
- [src/handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [src/rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [src/stats.rs:1-109](file://src/stats.rs#L1-L109)
- [src/models.rs:1-39](file://src/models.rs#L1-L39)
- [src/scripts/token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [src/scripts/sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [src/main.rs:1-67](file://src/main.rs#L1-L67)

## Core Components
- Application entrypoint initializes tracing, loads configuration, creates a Redis connection pool, constructs shared state (rate limiter and stats collector), registers routes, binds a TCP listener, and serves requests with graceful shutdown on Ctrl+C.
- Configuration reads REDIS_URL, SERVER_ADDR, and INSTANCE_ID from environment variables with sensible defaults.
- HTTP handlers provide endpoints for configuring clients, evaluating rate limits, health checking, retrieving stats, and serving a dashboard UI.
- Rate limiter uses Redis Lua scripts for token bucket and sliding window algorithms.
- Stats collector records request/deny counts asynchronously and exposes aggregated stats via SCAN.

Environment variables:
- REDIS_URL: Redis connection URL (default redis://127.0.0.1:6379)
- SERVER_ADDR: Server bind address (default 0.0.0.0:8080)
- INSTANCE_ID: Unique instance identifier (default instance-{pid})

**Section sources**
- [src/main.rs:20-59](file://src/main.rs#L20-L59)
- [src/config.rs:12-24](file://src/config.rs#L12-L24)
- [src/handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [src/rate_limit.rs:12-95](file://src/rate_limit.rs#L12-L95)
- [src/stats.rs:10-108](file://src/stats.rs#L10-L108)

## Architecture Overview
High-level architecture shows the HTTP server layer, shared state, Redis integration, and embedded Lua scripts used for atomic operations.

```mermaid
graph TB
subgraph "Service"
M["main.rs<br/>Router & State"] --> H["handlers.rs<br/>/evaluate, /health, /stats, /dashboard"]
M --> RL["rate_limit.rs<br/>RateLimiter"]
M --> ST["stats.rs<br/>StatsCollector"]
RL --> L1["token_bucket.lua"]
RL --> L2["sliding_window.lua"]
end
subgraph "External"
R["Redis Server"]
end
H --> RL
H --> ST
RL --> R
ST --> R
```

**Diagram sources**
- [src/main.rs:41-58](file://src/main.rs#L41-L58)
- [src/handlers.rs:42-86](file://src/handlers.rs#L42-L86)
- [src/rate_limit.rs:17-95](file://src/rate_limit.rs#L17-L95)
- [src/stats.rs:10-108](file://src/stats.rs#L10-L108)
- [src/scripts/token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [src/scripts/sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Prerequisites
- Rust toolchain (edition 2021)
- Cargo build tool
- Redis server accessible at the configured REDIS_URL

Build-time dependencies are declared in the package manifest. The release profile enables link-time optimization and single codegen unit for optimized binaries.

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

### Environment Variables
- REDIS_URL: Connection string for Redis (default redis://127.0.0.1:6379)
- SERVER_ADDR: Address and port to bind (default 0.0.0.0:8080)
- INSTANCE_ID: Instance identifier used in health and logs (default instance-{pid})

These values are loaded at startup and used to configure the server and Redis pool.

**Section sources**
- [src/config.rs:12-24](file://src/config.rs#L12-L24)

### Building from Source
- Ensure Rust toolchain is installed and available in PATH.
- Build the project using Cargo.
- Optionally build a release binary for production use.

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

### Running Development Instances
- Start a local Redis server or connect to an existing one.
- Set environment variables as needed (REDIS_URL, SERVER_ADDR, INSTANCE_ID).
- Run the application; it will log startup details and listen on the configured address.
- Graceful shutdown is handled on Ctrl+C.

**Section sources**
- [src/main.rs:20-59](file://src/main.rs#L20-L59)
- [src/config.rs:12-24](file://src/config.rs#L12-L24)

### Production Deployment Configurations
- Use a managed Redis instance and set REDIS_URL accordingly.
- Bind SERVER_ADDR to the appropriate interface/port for your deployment target.
- Provide a stable INSTANCE_ID per process for observability.
- Prefer release builds for performance and smaller binaries.

**Section sources**
- [src/config.rs:12-24](file://src/config.rs#L12-L24)
- [Cargo.toml:19-22](file://Cargo.toml#L19-L22)

### API Endpoints Overview
- Configure client rules: POST /admin/config
- Evaluate rate limit: GET /evaluate?client_key=...
- Health check: GET /health
- Stats: GET /stats
- Dashboard: GET /dashboard

**Section sources**
- [src/main.rs:41-47](file://src/main.rs#L41-L47)
- [src/handlers.rs:13-92](file://src/handlers.rs#L13-L92)

### Evaluation Flow Sequence
```mermaid
sequenceDiagram
participant Client as "Client"
participant Handler as "handlers : : evaluate"
participant Limiter as "rate_limit : : RateLimiter"
participant Redis as "Redis Server"
participant Stats as "stats : : StatsCollector"
Client->>Handler : GET /evaluate?client_key=...
Handler->>Limiter : get_config(client_key)
Limiter->>Redis : GET config : {client_key}
Redis-->>Limiter : ClientConfig JSON
Handler->>Limiter : evaluate(ClientConfig)
alt TokenBucket
Limiter->>Redis : EVAL token_bucket.lua KEYS[1] ARGV[...]
else SlidingWindow
Limiter->>Redis : EVAL sliding_window.lua KEYS[1] ARGV[...]
end
Redis-->>Limiter : {allowed, remaining, reset}
Handler->>Stats : record(client_key, allowed)
Stats->>Redis : HINCRBY stats : {client_key} ...
Handler-->>Client : Response with X-RateLimit-* headers
```

**Diagram sources**
- [src/handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [src/rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [src/stats.rs:16-58](file://src/stats.rs#L16-L58)
- [src/scripts/token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [src/scripts/sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Algorithm Logic Flowcharts

#### Token Bucket
```mermaid
flowchart TD
Start(["Evaluate Token Bucket"]) --> ReadState["Read tokens and last_refill_ts"]
ReadState --> InitCheck{"Initialized?"}
InitCheck --> |No| Init["Initialize tokens=limit,<br/>last_refill_ts=current_ms"]
InitCheck --> |Yes| CalcElapsed["Compute elapsed_ms = current_ms - last_refill_ts"]
Init --> CalcElapsed
CalcElapsed --> Refill["new_tokens = tokens + (elapsed_ms * refill_rate / 1000)"]
Refill --> Cap["Cap new_tokens at limit"]
Cap --> Consume{"new_tokens >= 1?"}
Consume --> |Yes| Update["tokens = new_tokens - 1,<br/>last_refill_ts = current_ms,<br/>EXPIRE key"]
Consume --> |No| Deny["Return denied"]
Update --> ReturnAllowed["Return allowed with remaining"]
Deny --> End(["End"])
ReturnAllowed --> End
```

**Diagram sources**
- [src/scripts/token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)

#### Sliding Window
```mermaid
flowchart TD
Start(["Evaluate Sliding Window"]) --> WindowStart["window_start = current_ms - window_size_ms"]
WindowStart --> Trim["Remove entries older than window_start"]
Trim --> Count["count = ZCARD(key)"]
Count --> UnderLimit{"count < limit?"}
UnderLimit --> |Yes| AddEntry["Add member with score=current_ms"]
UnderLimit --> |No| Deny["Return denied"]
AddEntry --> Expire["PEXPIRE key = window_size_ms"]
Expire --> ReturnAllowed["Return allowed with remaining"]
Deny --> End(["End"])
ReturnAllowed --> End
```

**Diagram sources**
- [src/scripts/sliding_window.lua:15-38](file://src/scripts/sliding_window.lua#L15-L38)

### Data Models
Key data structures include algorithm type selection, client configuration parameters, evaluation results, and stats. These are serialized/deserialized for storage and API payloads.

**Section sources**
- [src/models.rs:1-39](file://src/models.rs#L1-L39)

## Dependency Analysis
Core runtime and library dependencies include an HTTP framework, async runtime, Redis client and pooling, serialization, time utilities, logging/tracing, and error handling.

```mermaid
graph TB
App["Application"] --> Axum["axum"]
App --> Tokio["tokio"]
App --> Redis["redis"]
App --> Pool["deadpool-redis"]
App --> Serde["serde / serde_json"]
App --> Chrono["chrono"]
App --> Dotenv["dotenvy"]
App --> Tracing["tracing / tracing-subscriber"]
App --> Error["thiserror"]
```

**Diagram sources**
- [Cargo.toml:6-18](file://Cargo.toml#L6-L18)

**Section sources**
- [Cargo.toml:6-18](file://Cargo.toml#L6-L18)

## Performance Considerations
- Release builds enable optimizations suitable for production.
- Redis Lua scripts execute atomically, reducing contention and ensuring correctness under concurrency.
- Stats recording is fire-and-forget to avoid blocking request paths.
- Connection pooling reduces overhead for Redis interactions.

**Section sources**
- [Cargo.toml:19-22](file://Cargo.toml#L19-L22)
- [src/rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [src/stats.rs:16-58](file://src/stats.rs#L16-L58)

## Troubleshooting Guide
Common issues and resolutions:
- Redis connectivity problems
  - Verify REDIS_URL points to a reachable Redis server.
  - Check firewall rules and network ACLs.
  - Confirm Redis version compatibility with Lua scripting support.
- Port conflicts
  - If binding fails, change SERVER_ADDR to an available port.
  - Ensure no other process is listening on the same address.
- Permission errors
  - On Unix-like systems, binding to privileged ports (<1024) may require elevated privileges.
  - Ensure the process has read access to any required files or directories.
- Validation errors
  - When configuring clients, ensure required fields are present and valid for the chosen algorithm.
- Health check failures
  - Use the health endpoint to verify Redis connectivity and service readiness.

Operational references:
- Health check performs a Redis PING and returns status along with instance ID.
- Error types map to appropriate HTTP status codes for better diagnostics.

**Section sources**
- [src/config.rs:26-56](file://src/config.rs#L26-L56)
- [src/handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [src/main.rs:49-58](file://src/main.rs#L49-L58)

## Conclusion
You now have the necessary information to install, configure, build, and run the rate limiting service across development and production environments. Use the provided endpoints and dashboard to validate functionality and monitor behavior. For advanced deployments, consider containerization and orchestration patterns aligned with your infrastructure.

## Appendices

### Verification Steps
- Start the service and confirm it logs the bound address and instance ID.
- Health check:
  - Request GET /health and expect a successful response indicating status and instance ID.
- Configure a client rule:
  - Send a POST to /admin/config with a valid client configuration payload.
- Evaluate rate limit:
  - Request GET /evaluate?client_key=<your_client_key>.
  - Inspect response headers for X-RateLimit-Limit, X-RateLimit-Remaining, and X-RateLimit-Reset.
- View live stats:
  - Open GET /stats to see aggregated request/deny counts.
  - Visit GET /dashboard for a browser-based view.

**Section sources**
- [src/handlers.rs:42-92](file://src/handlers.rs#L42-L92)
- [src/main.rs:41-58](file://src/main.rs#L41-L58)

### Docker Containerization Options
There are no Dockerfiles or container configurations included in this repository. To containerize:
- Create a multi-stage Dockerfile that installs the Rust toolchain, builds a release binary, and runs it in a minimal runtime image.
- Expose the configured SERVER_ADDR port.
- Inject REDIS_URL and INSTANCE_ID via environment variables at runtime.
- Mount or embed the Lua scripts if not statically included by the binary.

[No sources needed since this section provides general guidance]

### Kubernetes Deployment Manifests
There are no Kubernetes manifests included in this repository. As a starting point:
- Define a Deployment with replicas as needed, setting environment variables for REDIS_URL, SERVER_ADDR, and INSTANCE_ID.
- Expose a Service to route traffic to the pods.
- Configure a liveness/readiness probe using the /health endpoint.
- Manage secrets for sensitive configuration such as Redis credentials.

[No sources needed since this section provides general guidance]