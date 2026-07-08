# Development Guide

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [dashboard.html](file://src/dashboard.html)
- [Cargo.toml](file://Cargo.toml)
- [load_test.js](file://load_test.js)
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
This guide explains how to contribute to the rate limiting service, focusing on code organization, module responsibilities, architectural patterns, dependency injection with shared state via Arc<AppState>, error handling and HTTP status mapping, debugging techniques (structured logging, profiling, Redis query analysis), contribution workflows, coding standards, development environment setup, extending functionality (new algorithms and middleware), build and release procedures, and version management.

The service is an asynchronous Rust application built with Axum, using Redis for distributed state and Lua scripts for atomic rate-limiting logic. It exposes endpoints to configure clients, evaluate requests, check health, view stats, and a dashboard UI.

## Project Structure
The project follows a feature-based layout with clear separation between web handlers, business logic, data models, configuration, and embedded scripts:

- src/main.rs: Application bootstrap, dependency injection, routing, graceful shutdown
- src/config.rs: Configuration from environment variables and unified error type with HTTP mapping
- src/models.rs: Request/response models and enums
- src/handlers.rs: HTTP route handlers
- src/rate_limit.rs: Rate limiting core using Redis Lua scripts
- src/stats.rs: Asynchronous statistics collection and retrieval
- src/scripts/*.lua: Atomic Lua scripts executed in Redis
- src/dashboard.html: Embedded dashboard UI
- Cargo.toml: Dependencies and release profile
- load_test.js: k6-based load test script

```mermaid
graph TB
A["src/main.rs"] --> B["src/handlers.rs"]
A --> C["src/config.rs"]
A --> D["src/rate_limit.rs"]
A --> E["src/stats.rs"]
D --> F["src/scripts/token_bucket.lua"]
D --> G["src/scripts/sliding_window.lua"]
B --> H["src/models.rs"]
B --> I["src/dashboard.html"]
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- AppState: Shared runtime state injected into handlers via Axum’s State extractor. Holds Arc-wrapped components and instance identity.
- RateLimiter: Encapsulates Redis pool access and Lua script execution for token bucket and sliding window algorithms. Provides config persistence and evaluation.
- StatsCollector: Records request/deny counts asynchronously and provides aggregated stats via SCAN.
- Handlers: Expose REST endpoints for client configuration, evaluation, health checks, stats, and dashboard.
- Models: Define algorithm types, client configuration, evaluation parameters, results, and stats structures.
- Config: Loads settings from environment variables and defines AppError with IntoResponse mapping to HTTP statuses.

Key responsibilities:
- main.rs wires dependencies, initializes tracing, creates Redis pool, constructs AppState, registers routes, and starts the server.
- handlers.rs validates inputs, delegates to RateLimiter and StatsCollector, sets response headers, and maps results to HTTP responses.
- rate_limit.rs persists configs and executes Lua scripts atomically in Redis.
- stats.rs uses fire-and-forget recording and non-blocking SCAN for stats retrieval.
- config.rs centralizes error modeling and HTTP status mapping.

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [rate_limit.rs:6-96](file://src/rate_limit.rs#L6-L96)
- [stats.rs:6-109](file://src/stats.rs#L6-L109)
- [models.rs:3-39](file://src/models.rs#L3-L39)
- [config.rs:6-57](file://src/config.rs#L6-L57)

## Architecture Overview
The system uses a layered architecture:
- Presentation layer: Axum routes and handlers
- Business logic: RateLimiter and StatsCollector
- Data layer: Redis with Lua scripts for atomic operations
- Shared state: AppState with Arc-wrapped components

```mermaid
sequenceDiagram
participant Client as "Client"
participant Router as "Axum Router"
participant Handler as "handlers : : evaluate"
participant Limiter as "RateLimiter"
participant Redis as "Redis Server"
participant Stats as "StatsCollector"
Client->>Router : GET /evaluate?client_key=...
Router->>Handler : invoke with State<Arc<AppState>>
Handler->>Limiter : get_config(client_key)
Limiter->>Redis : GET config : {client_key}
Redis-->>Limiter : JSON config
Limiter-->>Handler : ClientConfig
Handler->>Limiter : evaluate(ClientConfig)
Limiter->>Redis : invoke Lua script (token_bucket or sliding_window)
Redis-->>Limiter : {allowed, remaining, reset}
Limiter-->>Handler : RateLimitResult
Handler->>Stats : record(client_key, allowed)
Stats-->>Stats : spawn background task
Handler-->>Client : 200/429 + X-RateLimit-* headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:40-94](file://src/rate_limit.rs#L40-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### AppState and Dependency Injection
AppState holds shared references to RateLimiter and StatsCollector, plus instance_id. It is created once and cloned as Arc<AppState> for each handler via Axum’s State extractor. This pattern ensures thread-safe sharing across tasks and avoids global mutable state.

```mermaid
classDiagram
class AppState {
+limiter : Arc~RateLimiter~
+stats : Arc~StatsCollector~
+instance_id : String
}
class RateLimiter {
-pool : Pool
-token_bucket_script : Script
-sliding_window_script : Script
+pool() &Pool
+new(pool)
+save_config(config) Result
+get_config(client_key) Result
+evaluate(config) Result
}
class StatsCollector {
-pool : Pool
+new(pool)
+record(client_key, allowed) void
+get_all_stats() Result<Vec<ClientStats>>
}
AppState --> RateLimiter : "holds Arc"
AppState --> StatsCollector : "holds Arc"
```

**Diagram sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)

### Error Handling and HTTP Status Mapping
AppError enumerates domain-specific errors and implements IntoResponse to map to appropriate HTTP status codes and JSON bodies. This centralizes error semantics and response formatting.

- Redis and pool errors map to INTERNAL_SERVER_ERROR and SERVICE_UNAVAILABLE respectively.
- Validation errors map to BAD_REQUEST.
- Not found maps to NOT_FOUND.
- Internal errors map to INTERNAL_SERVER_ERROR.

Handlers return Result<impl IntoResponse, AppError>, allowing Axum to convert errors automatically.

**Section sources**
- [config.rs:26-57](file://src/config.rs#L26-L57)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)

### Rate Limiting Algorithms
Two algorithms are implemented via Lua scripts executed atomically in Redis:

- Token Bucket: Maintains tokens and last refill timestamp; refills based on elapsed time; caps at limit; returns allowed flag and remaining tokens.
- Sliding Window: Uses sorted set to track timestamps within a window; removes expired entries; allows if under limit; returns allowed flag and remaining capacity.

```mermaid
flowchart TD
Start(["Evaluate Request"]) --> GetCfg["Load ClientConfig from Redis"]
GetCfg --> Alg{"Algorithm?"}
Alg --> |TokenBucket| TB["Invoke token_bucket.lua<br/>with limit, refill_rate, now_ms"]
Alg --> |SlidingWindow| SW["Invoke sliding_window.lua<br/>with limit, window_ms, now_ms"]
TB --> ParseTB["Parse {allowed, remaining}"]
SW --> ParseSW["Parse {allowed, remaining}"]
ParseTB --> SetReset["Compute reset timestamp"]
ParseSW --> SetReset
SetReset --> Record["Record stats (fire-and-forget)"]
Record --> Headers["Set X-RateLimit-* headers"]
Headers --> End(["Return 200 or 429"])
```

**Diagram sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)

**Section sources**
- [rate_limit.rs:17-94](file://src/rate_limit.rs#L17-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Statistics Collection
StatsCollector records metrics asynchronously to avoid blocking request paths. It increments counters per client key and expires keys after one hour. Retrieval uses SCAN to iterate over stats:* keys without blocking Redis.

```mermaid
sequenceDiagram
participant Handler as "handlers : : evaluate"
participant Stats as "StatsCollector"
participant Redis as "Redis Server"
Handler->>Stats : record(client_key, allowed)
Stats->>Stats : tokio : : spawn(async block)
Stats->>Redis : HINCRBY stats : {client_key} requests 1
alt denied
Stats->>Redis : HINCRBY stats : {client_key} denied 1
end
Stats->>Redis : EXPIRE stats : {client_key} 3600
Note over Stats,Redis : Errors logged via warn!
```

**Diagram sources**
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

**Section sources**
- [stats.rs:15-109](file://src/stats.rs#L15-L109)

### Configuration and Environment
AppConfig loads REDIS_URL, SERVER_ADDR, and INSTANCE_ID from environment variables with sensible defaults. The application initializes tracing before loading config and starting the server.

**Section sources**
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [main.rs:21-30](file://src/main.rs#L21-L30)

### Dashboard and Static Content
The dashboard HTML is embedded at compile time and served by a dedicated route. It polls /stats every two seconds and renders client-level metrics.

**Section sources**
- [handlers.rs:89-92](file://src/handlers.rs#L89-L92)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

## Dependency Analysis
External dependencies include Axum for HTTP, Tokio for async runtime, Redis client and connection manager, deadpool-redis for pooling, serde/serde_json for serialization, chrono for timestamps, dotenvy for env loading, tracing/tracing-subscriber for structured logs, and thiserror for error derivation.

```mermaid
graph TB
App["Application"] --> Axum["axum"]
App --> Tokio["tokio"]
App --> Redis["redis"]
App --> DP["deadpool-redis"]
App --> Serde["serde + serde_json"]
App --> Chrono["chrono"]
App --> Dotenvy["dotenvy"]
App --> Tracing["tracing + tracing-subscriber"]
App --> ThisError["thiserror"]
```

**Diagram sources**
- [Cargo.toml:6-18](file://Cargo.toml#L6-L18)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Performance Considerations
- Use Lua scripts for atomicity and reduced round-trips.
- Prefer SCAN over KEYS for non-blocking iteration when retrieving stats.
- Fire-and-forget stats recording avoids latency spikes.
- Release profile enables LTO and single codegen unit for optimized binaries.
- Tune Redis TTLs and window sizes according to workload characteristics.
- Profile CPU and memory with Rust toolchains and monitor Redis latency.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
- Structured logging: Initialize tracing subscriber early in main and log startup/shutdown events. Use warn! for non-fatal issues like stats recording failures.
- Health checks: /health verifies Redis connectivity and returns instance_id.
- Common errors:
  - Redis connection failures: Check REDIS_URL and network reachability.
  - Missing client configuration: Ensure /admin/config has been called for the client_key.
  - Validation errors: Verify required fields per algorithm (refill_rate for token_bucket, window_seconds for sliding_window).
- Debugging tips:
  - Enable detailed tracing output during development.
  - Inspect Redis keys directly (e.g., config:{client_key}, ratelimit:{client_key}, stats:{client_key}).
  - Use k6 load tests to validate behavior under load.

**Section sources**
- [main.rs:21-30](file://src/main.rs#L21-L30)
- [main.rs:61-66](file://src/main.rs#L61-L66)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [stats.rs:49-57](file://src/stats.rs#L49-L57)
- [load_test.js:34-87](file://load_test.js#L34-L87)

## Conclusion
This guide outlined the codebase structure, dependency injection with Arc<AppState>, error handling patterns, and performance-oriented design choices. Following the provided guidelines will help contributors extend functionality safely, maintain high performance, and debug effectively.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Development Environment Setup
- Install Rust toolchain and cargo.
- Ensure Redis is running locally or accessible via REDIS_URL.
- Configure environment variables:
  - REDIS_URL
  - SERVER_ADDR
  - INSTANCE_ID (optional)
- Build and run:
  - cargo build
  - cargo run
- Run the dashboard at http://localhost:8080/dashboard.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [main.rs:49-58](file://src/main.rs#L49-L58)

### IDE Configuration
- Use rust-analyzer for diagnostics and completions.
- Enable format-on-save with rustfmt.
- Configure clippy lints for consistent style.
- Optional: enable tracing visualization tools for structured logs.

[No sources needed since this section provides general guidance]

### Useful Development Tools
- k6 for load testing:
  - Install k6 and run: k6 run load_test.js
  - Supports multiple instances via BASE_URLS.
- Redis CLI for inspecting keys and Lua scripts.
- curl for quick endpoint testing.

**Section sources**
- [load_test.js:1-21](file://load_test.js#L1-L21)
- [load_test.js:34-87](file://load_test.js#L34-L87)

### Contribution Guidelines and Code Review Process
- Follow existing module boundaries and naming conventions.
- Add validation in handlers and ensure AppError usage for user-facing errors.
- Keep Lua scripts minimal and well-commented; prefer atomic operations.
- Write tests where applicable; add k6 scenarios for new features impacting performance.
- Submit PRs with clear descriptions and link related issues.
- Review checklist:
  - Correctness and edge cases
  - Error handling and HTTP mappings
  - Performance implications (Redis calls, allocations)
  - Logging and observability
  - Documentation updates

[No sources needed since this section provides general guidance]

### Coding Standards
- Use thiserror for custom error types and implement IntoResponse for HTTP mapping.
- Prefer Result-returning functions with AppError for error propagation.
- Use Arc<AppState> for shared state; avoid globals.
- Keep handlers thin; delegate to services.
- Use structured logging via tracing.

**Section sources**
- [config.rs:26-57](file://src/config.rs#L26-L57)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [main.rs:14-47](file://src/main.rs#L14-L47)

### Extending Functionality
- Adding a new algorithm:
  - Create a new Lua script under src/scripts/.
  - Extend AlgorithmType enum in models.rs.
  - Update RateLimiter.evaluate to handle the new algorithm and call the corresponding script.
  - Validate required parameters in handlers::configure_client.
- Implementing custom middleware:
  - Wrap routes with Axum middleware layers before .with_state().
  - Access AppState via State<Arc<AppState>> inside middleware.
  - Log and measure latency using tracing and timers.

**Section sources**
- [models.rs:3-8](file://src/models.rs#L3-L8)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [main.rs:41-47](file://src/main.rs#L41-L47)

### Build Process, Releases, and Version Management
- Build:
  - cargo build
  - cargo build --release
- Release profile optimizations:
  - LTO enabled
  - Single codegen unit
- Versioning:
  - Update version in Cargo.toml for releases.
  - Tag commits and publish artifacts as needed.
- Distribution:
  - Cross-compilation can be configured if targeting multiple platforms.
  - Include environment documentation and example .env file.

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)