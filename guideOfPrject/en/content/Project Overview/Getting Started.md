# Getting Started

<cite>
**Referenced Files in This Document**
- [Cargo.toml](file://Cargo.toml)
- [src/main.rs](file://src/main.rs)
- [src/config.rs](file://src/config.rs)
- [src/handlers.rs](file://src/handlers.rs)
- [src/models.rs](file://src/models.rs)
- [src/rate_limit.rs](file://src/rate_limit.rs)
- [src/stats.rs](file://src/stats.rs)
- [src/scripts/token_bucket.lua](file://src/scripts/token_bucket.lua)
- [src/scripts/sliding_window.lua](file://src/scripts/sliding_window.lua)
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

## Introduction
This guide helps you get a distributed rate limiting service up and running quickly. The service is implemented in Rust, uses Redis for distributed state, and exposes a small HTTP API to configure clients and evaluate rate limits. You will:
- Install the Rust toolchain
- Configure Redis
- Set environment variables (REDIS_URL, SERVER_ADDR, INSTANCE_ID)
- Build and run the service
- Make your first API calls to configure a client and evaluate rate limits
- Verify health with the built-in health check endpoint

## Project Structure
The project is organized into modules that separate configuration, HTTP handlers, data models, rate limiting logic, statistics collection, and Redis Lua scripts used by the algorithms.

```mermaid
graph TB
A["Cargo.toml"] --> B["src/main.rs"]
B --> C["src/config.rs"]
B --> D["src/handlers.rs"]
B --> E["src/models.rs"]
B --> F["src/rate_limit.rs"]
B --> G["src/stats.rs"]
F --> H["src/scripts/token_bucket.lua"]
F --> I["src/scripts/sliding_window.lua"]
```

**Diagram sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [src/main.rs:1-67](file://src/main.rs#L1-L67)
- [src/config.rs:1-57](file://src/config.rs#L1-L57)
- [src/handlers.rs:1-92](file://src/handlers.rs#L1-92)
- [src/models.rs:1-39](file://src/models.rs#L1-39)
- [src/rate_limit.rs:1-96](file://src/rate_limit.rs#L1-96)
- [src/stats.rs:1-109](file://src/stats.rs#L1-109)
- [src/scripts/token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-48)
- [src/scripts/sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-39)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [src/main.rs:1-67](file://src/main.rs#L1-L67)

## Core Components
- Configuration: Reads REDIS_URL, SERVER_ADDR, and INSTANCE_ID from environment variables with sensible defaults.
- HTTP server: Exposes endpoints for configuring clients, evaluating rate limits, health checks, stats, and a dashboard.
- Rate limiter: Stores client configurations in Redis and evaluates requests using either Token Bucket or Sliding Window algorithms via atomic Lua scripts.
- Statistics: Records request counts per client in Redis asynchronously.

Key environment variables:
- REDIS_URL: Redis connection URL (default redis://127.0.0.1:6379)
- SERVER_ADDR: Address to bind the HTTP server (default 0.0.0.0:8080)
- INSTANCE_ID: Identifier for this instance (defaults to instance-<pid>)

Endpoints:
- POST /admin/config — Configure a client’s rate limit policy
- GET /evaluate?client_key=... — Evaluate whether a request is allowed
- GET /health — Health check including Redis connectivity
- GET /stats — Retrieve aggregated stats per client
- GET /dashboard — Serve a simple dashboard page

**Section sources**
- [src/config.rs:13-24](file://src/config.rs#L13-L24)
- [src/main.rs:41-47](file://src/main.rs#L41-L47)
- [src/handlers.rs:13-92](file://src/handlers.rs#L13-92)
- [src/rate_limit.rs:12-96](file://src/rate_limit.rs#L12-L96)
- [src/stats.rs:10-109](file://src/stats.rs#L10-L109)

## Architecture Overview
High-level flow:
- The application loads configuration from environment variables.
- It creates a Redis connection pool and initializes the rate limiter and stats collector.
- Axum routes are registered for admin, evaluation, health, stats, and dashboard.
- On startup, it binds to SERVER_ADDR and serves requests.

```mermaid
sequenceDiagram
participant U as "User"
participant AX as "Axum Router"
participant HL as "handlers.rs"
participant RL as "rate_limit.rs"
participant ST as "stats.rs"
participant RD as "Redis"
U->>AX : "POST /admin/config {ClientConfig}"
AX->>HL : "configure_client()"
HL->>RL : "save_config(config)"
RL->>RD : "SET config : {client_key} JSON"
RD-->>RL : "OK"
RL-->>HL : "Ok"
HL-->>U : "200 OK"
U->>AX : "GET /evaluate?client_key=..."
AX->>HL : "evaluate(params)"
HL->>RL : "get_config(client_key)"
RL->>RD : "GET config : {client_key}"
RD-->>RL : "JSON"
RL-->>HL : "ClientConfig"
HL->>RL : "evaluate(ClientConfig)"
RL->>RD : "Run Lua script (TokenBucket/SlidingWindow)"
RD-->>RL : "{allowed, remaining, reset}"
RL-->>HL : "RateLimitResult"
HL->>ST : "record(client_key, allowed)"
ST->>RD : "HINCRBY stats : {client_key} ... (async)"
HL-->>U : "200 or 429 + headers"
```

**Diagram sources**
- [src/main.rs:41-58](file://src/main.rs#L41-L58)
- [src/handlers.rs:13-69](file://src/handlers.rs#L13-L69)
- [src/rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [src/stats.rs:16-58](file://src/stats.rs#L16-L58)

## Detailed Component Analysis

### Installation and Setup

#### Prerequisites
- Rust toolchain installed (Rustup recommended)
- A running Redis server accessible at REDIS_URL

#### Step-by-step
1. Install Rust if not already installed:
   - Follow the official installer instructions for your platform.
2. Clone or open the project directory.
3. Ensure Redis is running and reachable:
   - Default address is redis://127.0.0.1:6379 unless overridden by REDIS_URL.
4. Create a .env file in the project root with the following variables:
   - REDIS_URL=redis://127.0.0.1:6379
   - SERVER_ADDR=0.0.0.0:8080
   - INSTANCE_ID=my-instance-1
   Alternatively, export these variables in your shell before running the app.

Build and run:
- cargo build
- cargo run

Verify the service:
- curl http://localhost:8080/health
- Expected response includes status ok and an instance_id.

**Section sources**
- [src/config.rs:13-24](file://src/config.rs#L13-L24)
- [src/main.rs:24-58](file://src/main.rs#L24-L58)

### Quick Start Examples

Configure a client (Token Bucket):
- Endpoint: POST /admin/config
- Body example:
  - {
    "client_key": "user-1",
    "algorithm": "token_bucket",
    "limit": 10,
    "refill_rate": 2
  }

Evaluate a request (Token Bucket):
- Endpoint: GET /evaluate?client_key=user-1
- Response includes standard rate limit headers indicating allowed/denied and remaining tokens.

Configure a client (Sliding Window):
- Endpoint: POST /admin/config
- Body example:
  - {
    "client_key": "api-client",
    "algorithm": "sliding_window",
    "limit": 100,
    "window_seconds": 60
  }

Evaluate a request (Sliding Window):
- Endpoint: GET /evaluate?client_key=api-client
- Response indicates whether the request is allowed within the current window.

Health check:
- Endpoint: GET /health
- Returns status ok and instance_id.

Stats:
- Endpoint: GET /stats
- Returns per-client aggregated request and denied counts.

Dashboard:
- Endpoint: GET /dashboard
- Serves a basic HTML dashboard.

Notes on responses:
- Successful evaluations return 200 OK when allowed, or 429 Too Many Requests when denied.
- Headers include X-RateLimit-Limit, X-RateLimit-Remaining, and X-RateLimit-Reset.

**Section sources**
- [src/handlers.rs:13-69](file://src/handlers.rs#L13-L69)
- [src/models.rs:1-39](file://src/models.rs#L1-39)

### Minimal Setup Checklist
- Redis is reachable at REDIS_URL
- SERVER_ADDR is set and not conflicting with other services
- INSTANCE_ID is set for observability
- Service starts without errors and responds to /health

**Section sources**
- [src/config.rs:13-24](file://src/config.rs#L13-L24)
- [src/main.rs:49-58](file://src/main.rs#L49-L58)

## Dependency Analysis
External dependencies relevant to setup and runtime:
- axum: HTTP framework
- tokio: async runtime
- redis and deadpool-redis: Redis client and connection pooling
- serde/serde_json: serialization
- dotenvy: environment variable loading
- tracing/tracing-subscriber: logging
- chrono: time utilities
- thiserror: error types

```mermaid
graph LR
App["Application"] --> Axum["axum"]
App --> Tokio["tokio"]
App --> Redis["redis + deadpool-redis"]
App --> Serde["serde + serde_json"]
App --> Dotenv["dotenvy"]
App --> Tracing["tracing + tracing-subscriber"]
App --> Chrono["chrono"]
App --> ThisError["thiserror"]
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

**Section sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

## Performance Considerations
- Redis Lua scripts execute atomically, ensuring consistent rate limiting under concurrency.
- Stats recording is fire-and-forget to avoid blocking request paths; failures are logged but do not impact core functionality.
- Connection pooling via deadpool-redis reduces overhead for frequent Redis operations.
- Release profile optimizations are enabled (LTO and single codegen unit).

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and resolutions:
- Cannot connect to Redis:
  - Verify REDIS_URL points to a reachable Redis instance.
  - Check firewall rules and network access.
  - Confirm Redis is listening on the expected host/port.
- Server fails to start:
  - Ensure SERVER_ADDR is available and not bound by another process.
  - Review logs for binding errors.
- Validation errors on configuration:
  - For token_bucket, ensure refill_rate is provided and greater than zero.
  - For sliding_window, ensure window_seconds is provided and greater than zero.
  - Ensure limit is greater than zero.
- Health check fails:
  - The health endpoint performs a PING against Redis; failures indicate Redis connectivity or authentication issues.

Where to look in code:
- Environment defaults and parsing: [src/config.rs:13-24](file://src/config.rs#L13-L24)
- Error mapping to HTTP responses: [src/config.rs:44-56](file://src/config.rs#L44-L56)
- Request validation in handler: [src/handlers.rs:17-36](file://src/handlers.rs#L17-L36)
- Health check implementation: [src/handlers.rs:71-80](file://src/handlers.rs#L71-L80)

**Section sources**
- [src/config.rs:13-24](file://src/config.rs#L13-L24)
- [src/config.rs:44-56](file://src/config.rs#L44-L56)
- [src/handlers.rs:17-36](file://src/handlers.rs#L17-L36)
- [src/handlers.rs:71-80](file://src/handlers.rs#L71-L80)

## Conclusion
You now have the essentials to install, configure, build, and run the distributed rate limiting service. Use the quick start examples to configure clients and evaluate rate limits, and rely on the health check and stats endpoints to verify operation. For advanced tuning, explore the algorithm-specific parameters and Redis configuration options.