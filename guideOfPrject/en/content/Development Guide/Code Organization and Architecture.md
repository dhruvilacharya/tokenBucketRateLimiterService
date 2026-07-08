# Code Organization and Architecture

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [config.rs](file://src/config.rs)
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

## Introduction
This document explains the code organization and architectural patterns of a rate limiting service implemented in Rust with Axum. The service exposes HTTP endpoints to configure per-client rate limits, evaluate requests against configured algorithms, and collect usage statistics. It uses Redis for persistent state and atomic algorithm execution via Lua scripts. The codebase is organized into clear modules with separation of concerns: configuration, models, HTTP handlers, rate limiting logic, and statistics collection. Shared mutable state is managed through dependency injection using Arc<AppState>.

## Project Structure
The project follows a module-based layout with explicit responsibilities:
- main.rs: Application bootstrap, dependency wiring, server lifecycle
- config.rs: Configuration loading and error types
- models.rs: Request/response data structures and enums
- handlers.rs: Presentation layer (HTTP routes and response formatting)
- rate_limit.rs: Business logic layer (algorithm selection and evaluation)
- stats.rs: Infrastructure layer for non-blocking metrics recording and retrieval
- scripts/*.lua: Atomic Redis implementations for rate limiting algorithms

```mermaid
graph TB
subgraph "Presentation Layer"
H["handlers.rs"]
end
subgraph "Business Logic Layer"
RL["rate_limit.rs"]
end
subgraph "Data Access Layer"
REDIS["Redis (via deadpool-redis)"]
end
subgraph "Infrastructure Layer"
CFG["config.rs"]
STS["stats.rs"]
end
subgraph "Models"
M["models.rs"]
end
subgraph "Bootstrap"
MAIN["main.rs"]
end
MAIN --> H
MAIN --> RL
MAIN --> STS
MAIN --> CFG
H --> RL
H --> STS
RL --> REDIS
STS --> REDIS
H --> M
RL --> M
STS --> M
CFG --> MAIN
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [models.rs:1-39](file://src/models.rs#L1-L39)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- AppState: Central shared state injected into handlers; holds RateLimiter, StatsCollector, and instance identifier.
- AppConfig: Loads runtime configuration from environment variables with sensible defaults.
- AppError: Unified error type mapped to HTTP responses.
- Models: Data contracts for client configuration, evaluation parameters, results, and stats.
- RateLimiter: Encapsulates algorithm selection and Redis-backed evaluation using Lua scripts.
- StatsCollector: Records request/deny counts asynchronously and retrieves aggregated stats via SCAN.

Key design principles:
- Separation of concerns across layers
- Dependency injection via Arc<AppState>
- Strategy pattern for multiple algorithms
- Atomicity and correctness via Redis Lua scripts
- Non-blocking operations where appropriate

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [config.rs:6-57](file://src/config.rs#L6-L57)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [rate_limit.rs:6-96](file://src/rate_limit.rs#L6-L96)
- [stats.rs:6-109](file://src/stats.rs#L6-L109)

## Architecture Overview
The system implements a layered architecture:
- Presentation layer: Axum handlers parse requests, validate inputs, and format responses.
- Business logic layer: Rate limiter selects an algorithm strategy and evaluates requests atomically.
- Data access layer: Redis interactions are encapsulated behind typed methods and Lua scripts.
- Infrastructure layer: Configuration and error handling provide cross-cutting concerns.

```mermaid
sequenceDiagram
participant Client as "Client"
participant Router as "Axum Router"
participant Handler as "handlers : : evaluate"
participant State as "AppState"
participant Limiter as "RateLimiter"
participant Scripts as "Lua Scripts"
participant Redis as "Redis"
participant Stats as "StatsCollector"
Client->>Router : GET /evaluate?client_key=...
Router->>Handler : invoke with State<Arc<AppState>>
Handler->>Limiter : get_config(client_key)
Limiter->>Redis : GET config : {client_key}
Redis-->>Limiter : JSON config
Limiter-->>Handler : ClientConfig
Handler->>Limiter : evaluate(ClientConfig)
Limiter->>Scripts : execute token_bucket or sliding_window
Scripts->>Redis : atomic read/write
Redis-->>Scripts : {allowed, remaining}
Scripts-->>Limiter : RateLimitResult
Limiter-->>Handler : RateLimitResult
Handler->>Stats : record(client_key, allowed)
Stats->>Redis : HINCRBY + EXPIRE (async)
Handler-->>Client : Response with headers and status
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Module Responsibilities and Relationships
- main.rs
  - Initializes tracing, loads AppConfig, creates Redis pool, constructs RateLimiter and StatsCollector, wires them into AppState, registers routes, binds listener, and handles graceful shutdown.
- handlers.rs
  - Implements HTTP endpoints: configure_client, evaluate, health_check, get_stats, dashboard.
  - Validates inputs, delegates to RateLimiter and StatsCollector, formats responses and headers.
- models.rs
  - Defines AlgorithmType enum, ClientConfig, EvaluateParams, RateLimitResult, ClientStats.
- config.rs
  - AppConfig::from_env reads environment variables with defaults.
  - AppError maps errors to HTTP responses with appropriate status codes.
- rate_limit.rs
  - RateLimiter holds Redis pool and precompiled Lua scripts.
  - save_config/get_config persist and retrieve client configurations.
  - evaluate dispatches to TokenBucket or SlidingWindow strategies based on algorithm.
- stats.rs
  - StatsCollector records counters asynchronously and scans all stats keys for retrieval.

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
+new(pool)
+pool() &Pool
+save_config(config) Result
+get_config(client_key) Result
+evaluate(config) Result
}
class StatsCollector {
-pool : Pool
+new(pool)
+record(client_key, allowed) void
+get_all_stats() Result
}
class AppConfig {
+redis_url : String
+server_addr : String
+instance_id : String
+from_env() Self
}
class AppError {
<<enum>>
}
class ClientConfig
class AlgorithmType
class EvaluateParams
class RateLimitResult
class ClientStats
AppState --> RateLimiter : "holds"
AppState --> StatsCollector : "holds"
RateLimiter --> ClientConfig : "uses"
RateLimiter --> AlgorithmType : "dispatches"
RateLimiter --> RateLimitResult : "returns"
StatsCollector --> ClientStats : "produces"
handlers_rs --> AppState : "reads"
handlers_rs --> ClientConfig : "parses"
handlers_rs --> EvaluateParams : "parses"
handlers_rs --> RateLimitResult : "formats"
handlers_rs --> ClientStats : "serializes"
handlers_rs --> AppError : "throws"
rate_limit_rs --> AppError : "throws"
stats_rs --> AppError : "throws"
```

**Diagram sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:6-96](file://src/rate_limit.rs#L6-L96)
- [stats.rs:6-109](file://src/stats.rs#L6-L109)
- [config.rs:6-57](file://src/config.rs#L6-L57)
- [models.rs:1-39](file://src/models.rs#L1-L39)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)

### Dependency Injection Pattern with Arc<AppState>
- AppState aggregates shared services: RateLimiter and StatsCollector, plus instance metadata.
- Handlers receive Arc<AppState> via Axum’s State extractor, enabling concurrent access without manual locking.
- main.rs constructs AppState once and attaches it to the Router, ensuring consistent state across requests.

```mermaid
flowchart TD
Start(["Process Startup"]) --> LoadCfg["Load AppConfig from env"]
LoadCfg --> CreatePool["Create Redis Pool"]
CreatePool --> BuildRL["Build RateLimiter(pool)"]
BuildRL --> BuildStats["Build StatsCollector(pool)"]
BuildStats --> BuildState["Build AppState{limiter, stats, instance_id}"]
BuildState --> WireRoutes["Register routes with .with_state(AppState)"]
WireRoutes --> Serve["Start HTTP Server"]
```

**Diagram sources**
- [main.rs:21-58](file://src/main.rs#L21-L58)
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [rate_limit.rs:17-25](file://src/rate_limit.rs#L17-L25)
- [stats.rs:10-13](file://src/stats.rs#L10-L13)

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)

### Strategy Pattern for Rate Limiting Algorithms
- AlgorithmType enumerates supported strategies: TokenBucket and SlidingWindow.
- RateLimiter::evaluate branches on AlgorithmType and executes corresponding Lua script, returning a unified RateLimitResult.
- Lua scripts implement atomic logic for correctness under concurrency.

```mermaid
flowchart TD
Entry(["evaluate(config)"]) --> CheckAlg{"Algorithm?"}
CheckAlg --> |TokenBucket| TB["Execute token_bucket.lua"]
CheckAlg --> |SlidingWindow| SW["Execute sliding_window.lua"]
TB --> ParseTB["Parse {allowed, remaining}"]
SW --> ParseSW["Parse {allowed, remaining}"]
ParseTB --> ComputeResetTB["Compute reset timestamp"]
ParseSW --> ComputeResetSW["Compute reset timestamp"]
ComputeResetTB --> Return["Return RateLimitResult"]
ComputeResetSW --> Return
```

**Diagram sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [models.rs:3-8](file://src/models.rs#L3-L8)

**Section sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [models.rs:3-8](file://src/models.rs#L3-L8)

### Data Access Layer: Redis Operations
- Config persistence: save_config writes JSON to config:{client_key}; get_config reads and deserializes.
- Evaluation: Lua scripts perform atomic updates and return results.
- Statistics: StatsCollector increments counters and sets TTLs; get_all_stats uses SCAN to enumerate stats keys.

```mermaid
sequenceDiagram
participant RL as "RateLimiter"
participant DB as "Redis"
RL->>DB : SET config : {key} JSON
RL->>DB : GET config : {key}
RL->>DB : Execute Lua (token_bucket or sliding_window)
DB-->>RL : {allowed, remaining}
RL-->>Caller : RateLimitResult
```

**Diagram sources**
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)

### Infrastructure Layer: Configuration and Error Handling
- AppConfig::from_env provides deterministic defaults when environment variables are missing.
- AppError implements IntoResponse to convert domain errors into structured JSON responses with correct HTTP status codes.

```mermaid
flowchart TD
Env["Environment Variables"] --> Load["AppConfig::from_env"]
Load --> Defaults{"Missing vars?"}
Defaults --> |Yes| ApplyDefaults["Apply defaults"]
Defaults --> |No| UseEnv["Use provided values"]
ApplyDefaults --> Ready["Ready-to-use AppConfig"]
UseEnv --> Ready
```

**Diagram sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)

**Section sources**
- [config.rs:6-57](file://src/config.rs#L6-L57)

## Dependency Analysis
External dependencies and their roles:
- axum: HTTP framework and routing
- tokio: async runtime
- redis + deadpool-redis: Redis client and connection pooling
- serde/serde_json: serialization/deserialization
- chrono: time utilities
- dotenvy: environment variable loading
- tracing/tracing-subscriber: logging and observability
- thiserror: ergonomic error definitions

```mermaid
graph LR
Cargo["Cargo.toml"] --> Axum["axum"]
Cargo --> Tokio["tokio"]
Cargo --> Redis["redis"]
Cargo --> DPool["deadpool-redis"]
Cargo --> Serde["serde + serde_json"]
Cargo --> Chrono["chrono"]
Cargo --> Dotenvy["dotenvy"]
Cargo --> Tracing["tracing + tracing-subscriber"]
Cargo --> ThisErr["thiserror"]
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Performance Considerations
- Atomicity: Lua scripts ensure race-free updates for both TokenBucket and SlidingWindow algorithms.
- Connection pooling: deadpool-redis reduces overhead by reusing connections.
- Asynchronous I/O: All Redis calls are async; StatsCollector uses fire-and-forget recording to avoid blocking request paths.
- Efficient scanning: StatsCollector uses SCAN with COUNT to iterate large key spaces without blocking the server.
- Time precision: Millisecond timestamps in Lua scripts improve refill calculations and window boundaries.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and remedies:
- Validation failures: Ensure limit > 0 and required fields per algorithm (refill_rate for TokenBucket, window_seconds for SlidingWindow).
- Not found errors: Configure clients before evaluating; verify client_key matches saved configuration.
- Redis connectivity: Health check endpoint verifies Redis reachability; inspect pool errors and network settings.
- Graceful shutdown: Ctrl+C triggers graceful termination; ensure pending tasks complete if necessary.

Operational tips:
- Use health_check to confirm service readiness and instance identity.
- Inspect stats via /stats to monitor request volume and denial rates.
- Review logs via tracing for detailed diagnostics.

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [main.rs:61-66](file://src/main.rs#L61-L66)

## Conclusion
The rate limiting service demonstrates a clean, modular architecture with clear separation of concerns, robust dependency injection, and well-defined interfaces between layers. The strategy pattern enables easy extension of algorithms, while Redis-backed Lua scripts guarantee correctness under load. The infrastructure layer centralizes configuration and error handling, improving maintainability and operational clarity.