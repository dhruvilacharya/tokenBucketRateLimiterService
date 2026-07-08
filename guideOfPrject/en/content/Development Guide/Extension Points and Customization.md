# Extension Points and Customization

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [handlers.rs](file://src/handlers.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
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
This document explains how to extend the rate limiting service with custom algorithms, configuration parameters, middleware patterns, statistics collection, error types, response formatters, authentication mechanisms, and plugin-style integrations. It focuses on the established interface patterns in the codebase and provides guidance for maintaining backward compatibility when evolving the API surface.

## Project Structure
The application is an Axum-based HTTP service that:
- Accepts client configuration via a POST endpoint
- Evaluates requests against configured policies using Redis-backed Lua scripts
- Records lightweight per-client metrics asynchronously
- Exposes health, stats, and dashboard endpoints

```mermaid
graph TB
subgraph "HTTP Layer"
H1["/admin/config (POST)"]
H2["/evaluate (GET)"]
H3["/health (GET)"]
H4["/stats (GET)"]
H5["/dashboard (GET)"]
end
subgraph "Application State"
A["AppState"]
RL["RateLimiter"]
ST["StatsCollector"]
end
subgraph "Persistence"
R["Redis Pool"]
L1["token_bucket.lua"]
L2["sliding_window.lua"]
end
H1 --> A
H2 --> A
H3 --> A
H4 --> A
H5 --> A
A --> RL
A --> ST
RL --> R
RL --> L1
RL --> L2
ST --> R
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-87](file://src/handlers.rs#L13-L87)
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)

## Core Components
- RateLimiter: Encapsulates algorithm selection and Redis-backed evaluation. It loads Lua scripts at startup and dispatches based on AlgorithmType.
- StatsCollector: Asynchronously records request/denied counts per client key into Redis hashes and exposes them via SCAN.
- Handlers: Implement HTTP endpoints for configuration, evaluation, health, stats, and dashboard.
- Models: Define serializable structures for configuration, evaluation parameters, results, and stats.
- Configuration: Application-level settings loaded from environment variables and typed errors mapped to HTTP responses.

Key extension points:
- Adding new algorithms by extending AlgorithmType and handling branches in evaluate
- Extending ClientConfig with optional fields for algorithm-specific parameters
- Plugging in additional middleware around handlers
- Extending StatsCollector to emit additional metrics or export formats
- Customizing AppError mapping and response formatting
- Integrating authentication before evaluation

**Section sources**
- [rate_limit.rs:6-96](file://src/rate_limit.rs#L6-L96)
- [stats.rs:6-109](file://src/stats.rs#L6-L109)
- [handlers.rs:13-87](file://src/handlers.rs#L13-L87)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:6-57](file://src/config.rs#L6-L57)

## Architecture Overview
The system follows a layered architecture:
- HTTP layer (Axum routes)
- Business logic (RateLimiter, StatsCollector)
- Persistence (Redis via deadpool-redis)
- Atomic policy execution (Lua scripts)

```mermaid
sequenceDiagram
participant C as "Client"
participant AX as "Axum Router"
participant HD as "Handlers"
participant RL as "RateLimiter"
participant ST as "StatsCollector"
participant RD as "Redis"
C->>AX : GET /evaluate?client_key=...
AX->>HD : evaluate(params)
HD->>RL : get_config(client_key)
RL->>RD : GET config : {client_key}
RD-->>RL : JSON ClientConfig
HD->>RL : evaluate(ClientConfig)
RL->>RD : invoke Lua script (algorithm-specific)
RD-->>RL : {allowed, remaining, reset}
HD->>ST : record(client_key, allowed)
ST->>RD : HINCRBY stats : {client_key} ...
HD-->>C : Response + headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:40-94](file://src/rate_limit.rs#L40-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Rate Limiting Algorithms and Interface Patterns
The core extension point for algorithms is the enum-based dispatch in the evaluator. To add a new algorithm:
- Add a new variant to AlgorithmType
- Extend ClientConfig with any algorithm-specific optional parameters
- Add a branch in evaluate to handle the new algorithm and call a corresponding Lua script
- Ensure validation in configure_client enforces required parameters

```mermaid
classDiagram
class AlgorithmType {
<<enum>>
TokenBucket
SlidingWindow
NewAlgorithm
}
class ClientConfig {
+string client_key
+AlgorithmType algorithm
+u32 limit
+Option<u32> window_seconds
+Option<u32> refill_rate
+Option<u32> new_param
}
class RateLimiter {
-Pool pool
-Script token_bucket_script
-Script sliding_window_script
+new(pool)
+save_config(config) Result
+get_config(client_key) Result
+evaluate(config) Result
}
class Scripts {
+token_bucket.lua
+sliding_window.lua
+new_algorithm.lua
}
AlgorithmType <.. ClientConfig : "uses"
RateLimiter --> AlgorithmType : "dispatch"
RateLimiter --> Scripts : "invokes"
```

**Diagram sources**
- [models.rs:3-19](file://src/models.rs#L3-L19)
- [rate_limit.rs:6-94](file://src/rate_limit.rs#L6-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [models.rs:3-19](file://src/models.rs#L3-L19)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)

### Configuration Schema Extension Points
To add new client configuration parameters:
- Add optional fields to ClientConfig with serde skip_serializing_if attributes to preserve backward compatibility
- Update validation in configure_client to enforce requirements for new algorithm variants
- Persist and retrieve changes automatically through existing save/get methods

Guidelines:
- Prefer Option<T> fields to avoid breaking existing clients
- Provide sensible defaults in evaluate if needed
- Document required vs optional parameters per algorithm

**Section sources**
- [models.rs:10-19](file://src/models.rs#L10-L19)
- [handlers.rs:17-36](file://src/handlers.rs#L17-L36)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)

### Middleware Patterns for Custom Request Processing
Axum’s middleware can be added around specific routes or globally:
- Use Tower-compatible middleware to implement cross-cutting concerns such as authentication, logging, or request transformation
- Insert middleware before calling handlers to intercept and modify requests/responses
- For authentication, validate credentials early and attach user context to AppState or request extensions

Example integration points:
- Wrap the router with middleware before .with_state(...)
- Create a custom extractor to inject authenticated user info into handlers
- Apply route-scoped middleware for admin-only endpoints like /admin/config

Best practices:
- Keep middleware stateless where possible; use AppState for shared resources
- Return appropriate AppError variants for auth failures
- Avoid blocking operations in middleware; offload to async tasks if necessary

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)

### Statistics Collection System Extensions
Current implementation:
- Fire-and-forget recording of requests and denied counts per client key
- Non-blocking SCAN-based retrieval of all stats

Extension options:
- Add new counters (e.g., latency buckets, algorithm usage) to the stats hash
- Introduce periodic aggregation or export to external systems (Prometheus, OpenTelemetry)
- Support multiple reporting formats (JSON, CSV) via a new handler or query parameter
- Add sampling or filtering strategies for high-cardinality keys

Implementation tips:
- Extend StatsCollector.record to increment additional fields
- Update get_all_stats to include new fields in ClientStats
- Maintain backward compatibility by defaulting missing fields to zero

**Section sources**
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [stats.rs:61-107](file://src/stats.rs#L61-L107)
- [models.rs:33-39](file://src/models.rs#L33-L39)

### Custom Error Types and Response Formatters
AppError maps domain errors to HTTP responses:
- Redis and pool errors map to server-side status codes
- NotFound and Validation map to client-facing errors
- Internal wraps unexpected failures

To customize:
- Add new AppError variants for domain-specific cases (e.g., AuthenticationFailed)
- Map them to appropriate StatusCode and message format
- Optionally enrich responses with correlation IDs or instance_id for observability

Response formatting:
- The IntoResponse implementation returns a consistent JSON envelope
- Extend it to include extra metadata conditionally (e.g., error_code, trace_id)

**Section sources**
- [config.rs:26-57](file://src/config.rs#L26-L57)

### Authentication Mechanisms
Recommended approach:
- Implement a Tower middleware that validates tokens or API keys
- Reject unauthorized requests early with a dedicated AppError variant
- Attach authenticated identity to request extensions or AppState for downstream handlers

Integration points:
- Wrap the router with authentication middleware
- Protect sensitive endpoints (/admin/config) with stricter checks
- Log authentication events without exposing secrets

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [config.rs:26-57](file://src/config.rs#L26-L57)

### Plugin Architecture Patterns and Third-Party Integration
Patterns to support plugins:
- Strategy pattern for algorithms: each algorithm implements a common trait evaluated by RateLimiter
- Registry pattern for algorithms: dynamically discover and register new algorithms at runtime
- Hook points for pre/post processing: allow pluggable middlewares or callbacks around evaluate
- Exporters for metrics: separate module for exporting stats to different backends

Concrete steps:
- Define a trait for algorithm implementations with a method signature compatible with current evaluate flow
- Store registered algorithms in a registry keyed by AlgorithmType
- Load third-party plugins via dynamic loading or feature flags
- Provide stable interfaces for configuration and result serialization

Backward compatibility:
- Keep AlgorithmType enum values stable; add new ones only
- Preserve existing Lua script contracts and return shapes
- Use optional fields in configuration models

**Section sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [models.rs:3-19](file://src/models.rs#L3-L19)

### Dashboard and Reporting Formats
The dashboard consumes /stats and renders deny rates per client. To extend:
- Add new columns by updating ClientStats and the HTML template
- Introduce query parameters to filter or aggregate data
- Offer alternative formats (CSV, Prometheus text) via new endpoints or content negotiation

**Section sources**
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [stats.rs:61-107](file://src/stats.rs#L61-L107)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

## Dependency Analysis
The main components depend on Axum for HTTP, Redis for persistence, and Tokio for async runtime. The dependency graph highlights clear separation between HTTP handlers, business logic, and persistence.

```mermaid
graph LR
AX["axum"] --> MAIN["main.rs"]
AX --> HAND["handlers.rs"]
TOKIO["tokio"] --> MAIN
REDIS["redis + deadpool-redis"] --> RL["rate_limit.rs"]
REDIS --> ST["stats.rs"]
SERDE["serde + serde_json"] --> MODELS["models.rs"]
CHRONO["chrono"] --> RL
TRACING["tracing + tracing-subscriber"] --> MAIN
THISERROR["thiserror"] --> CFG["config.rs"]
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [main.rs:1-18](file://src/main.rs#L1-L18)
- [rate_limit.rs:1-5](file://src/rate_limit.rs#L1-L5)
- [stats.rs:1-4](file://src/stats.rs#L1-L4)
- [config.rs:1-4](file://src/config.rs#L1-L4)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [main.rs:1-18](file://src/main.rs#L1-L18)

## Performance Considerations
- Lua scripts execute atomically in Redis, minimizing contention and ensuring correctness under concurrency
- Stats recording is fire-and-forget to avoid blocking request paths; consider batching or sampling for high throughput
- Use SCAN for non-blocking enumeration of stats keys; tune COUNT for performance trade-offs
- Leverage connection pooling via deadpool-redis to reduce overhead
- Consider adding TTLs and eviction policies to prevent unbounded growth of keys

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and remedies:
- Redis connectivity problems: check REDIS_URL and network access; pool errors map to SERVICE_UNAVAILABLE
- Missing client configuration: NotFound errors indicate missing config entries; ensure /admin/config was called
- Validation failures: ensure algorithm-specific parameters are provided and positive
- High latency: verify Lua script efficiency and Redis performance; consider tuning window sizes and limits
- Stats not appearing: confirm STATS recording tasks are running; inspect warnings for Redis errors

Operational tips:
- Use /health to verify Redis reachability and instance identity
- Monitor /stats and dashboard for anomalies
- Enable tracing logs to capture detailed request flows

**Section sources**
- [config.rs:44-57](file://src/config.rs#L44-L57)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [stats.rs:49-57](file://src/stats.rs#L49-L57)

## Conclusion
The service provides clear extension points for algorithms, configuration, middleware, statistics, error handling, and reporting. By following the established patterns—enum-based dispatch, optional configuration fields, Tower middleware, and asynchronous stats—you can safely evolve the system while preserving backward compatibility. Adopt strategy and registry patterns for plugin-style extensibility and maintain stable contracts for Lua scripts and model serialization.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Backward Compatibility Checklist
- Add new AlgorithmType variants only; do not rename or remove existing ones
- Use Option<T> fields in ClientConfig to avoid breaking existing payloads
- Preserve Lua script return shapes and key naming conventions
- Keep existing HTTP endpoints unchanged; add new endpoints or query parameters instead
- Default unknown fields gracefully in deserialization where feasible

**Section sources**
- [models.rs:3-19](file://src/models.rs#L3-L19)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)

### Example Implementation Paths
- Custom algorithm: extend AlgorithmType and add a branch in evaluate; create a new Lua script and reference it similarly to existing scripts
- New configuration parameter: add an optional field to ClientConfig and update validation in configure_client
- Middleware: wrap the router with Tower middleware before .with_state(...); protect admin endpoints
- Custom error type: add a variant to AppError and map it to a suitable StatusCode and message
- Stats exporter: extend StatsCollector.record and get_all_stats; add a new handler for alternate formats

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:17-25](file://src/rate_limit.rs#L17-L25)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [config.rs:26-57](file://src/config.rs#L26-L57)