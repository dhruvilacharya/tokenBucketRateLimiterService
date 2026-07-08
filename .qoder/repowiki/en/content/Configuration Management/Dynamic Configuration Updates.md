# Dynamic Configuration Updates

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [handlers.rs](file://src/handlers.rs)
- [config.rs](file://src/config.rs)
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
This document explains how dynamic configuration updates are implemented and consumed by the rate limiter service via the admin API. It focuses on the POST /admin/config endpoint, which allows updating client configurations at runtime without restarting the service. The system persists configuration to Redis and applies it immediately to active rate limiting operations.

Key capabilities covered:
- Request validation for new or updated client configurations
- Atomic persistence to Redis using a single SET operation
- Immediate application to live rate limiting requests
- Error handling and response semantics
- Concurrency and consistency guarantees provided by Redis
- Practical examples and troubleshooting guidance

Where relevant, this document also discusses limitations of the current implementation (e.g., absence of built-in versioning, audit logging, and rollback mechanisms) and provides recommended strategies to extend the system safely.

## Project Structure
The project is an Axum-based HTTP service that exposes endpoints for configuration, evaluation, health checks, stats, and a dashboard. Configuration is stored in Redis and consumed by Lua-backed atomic algorithms for token bucket and sliding window rate limiting.

```mermaid
graph TB
Client["Client"] --> Router["Axum Router<br/>Routes"]
Router --> AdminCfg["POST /admin/config<br/>handlers::configure_client"]
Router --> Evaluate["GET /evaluate<br/>handlers::evaluate"]
Router --> Health["GET /health<br/>handlers::health_check"]
Router --> Stats["GET /stats<br/>handlers::get_stats"]
Router --> Dashboard["GET /dashboard<br/>handlers::dashboard"]
AdminCfg --> Limiter["RateLimiter.save_config()"]
Evaluate --> LimiterGet["RateLimiter.get_config()"]
Evaluate --> LimiterEval["RateLimiter.evaluate()"]
LimiterEval --> LuaTB["Lua: token_bucket.lua"]
LimiterEval --> LuaSW["Lua: sliding_window.lua"]
Limiter --> Redis["Redis (deadpool-redis pool)"]
LimiterGet --> Redis
LuaTB --> Redis
LuaSW --> Redis
Evaluate --> StatsRec["StatsCollector.record()"]
StatsRec --> Redis
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:1-59](file://src/main.rs#L1-L59)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- App state and routing:
  - AppState holds shared references to RateLimiter, StatsCollector, and instance_id.
  - Routes include POST /admin/config, GET /evaluate, GET /health, GET /stats, and GET /dashboard.
- Handlers:
  - configure_client validates incoming JSON and persists configuration via RateLimiter.save_config.
  - evaluate retrieves configuration and performs rate limit evaluation, recording stats.
- Rate limiter:
  - save_config serializes ClientConfig to JSON and stores it under a deterministic key in Redis.
  - get_config reads and deserializes configuration from Redis.
  - evaluate dispatches to Lua scripts for atomic rate limiting decisions.
- Models:
  - ClientConfig defines algorithm type, limits, and algorithm-specific parameters.
  - AlgorithmType supports token_bucket and sliding_window.
- Error handling:
  - AppError maps errors to appropriate HTTP status codes and JSON error bodies.

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:26-56](file://src/config.rs#L26-L56)

## Architecture Overview
The dynamic configuration flow uses Redis as the single source of truth for per-client settings. When a client sends a request to /admin/config, the server validates the payload and writes the configuration atomically to Redis. Subsequent rate limit evaluations read the latest configuration from Redis before executing the Lua script, ensuring immediate effect without restarts.

```mermaid
sequenceDiagram
participant C as "Client"
participant A as "Axum Router"
participant H as "handlers : : configure_client"
participant R as "RateLimiter"
participant D as "Redis"
C->>A : "POST /admin/config {client_key, algorithm, limit, ...}"
A->>H : "Invoke handler with State and Json"
H->>H : "Validate fields and algorithm-specific params"
H->>R : "save_config(config)"
R->>D : "SET config : {client_key} <JSON>"
D-->>R : "OK"
R-->>H : "Result"
H-->>C : "200 OK {status : ok}"
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)

## Detailed Component Analysis

### POST /admin/config Endpoint
Responsibilities:
- Parse and validate the JSON body into ClientConfig.
- Enforce business rules:
  - limit must be greater than zero.
  - For token_bucket, refill_rate must be present and greater than zero.
  - For sliding_window, window_seconds must be present and greater than zero.
- Persist configuration to Redis under key config:{client_key}.
- Return success response on completion.

Validation and persistence details:
- Validation occurs in-memory before any I/O.
- Persistence uses a single SET command; there is no explicit transactional wrapper around multiple keys.

Immediate application:
- Subsequent calls to /evaluate will fetch the latest configuration from Redis and apply it to the chosen algorithm.

```mermaid
flowchart TD
Start(["Request received"]) --> Parse["Parse JSON to ClientConfig"]
Parse --> ValidateLimit{"limit > 0?"}
ValidateLimit --> |No| ErrLimit["Return 400 Validation error"]
ValidateLimit --> |Yes| CheckAlgo{"Algorithm type?"}
CheckAlgo --> |Token Bucket| CheckRefill{"refill_rate present and > 0?"}
CheckRefill --> |No| ErrRefill["Return 400 Validation error"]
CheckRefill --> |Yes| Save["Persist to Redis: SET config:{client_key}"]
CheckAlgo --> |Sliding Window| CheckWindow{"window_seconds present and > 0?"}
CheckWindow --> |No| ErrWindow["Return 400 Validation error"]
CheckWindow --> |Yes| Save
Save --> Done(["Return 200 OK"])
```

**Diagram sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [models.rs:10-19](file://src/models.rs#L10-L19)

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)

### Configuration Storage and Retrieval
Storage model:
- Key format: config:{client_key}
- Value: JSON-serialized ClientConfig
- Operation: Single SET for write; GET for read

Retrieval behavior:
- If the key does not exist, evaluate returns a not-found error.
- On successful retrieval, the configuration is used for the subsequent rate limit decision.

```mermaid
classDiagram
class RateLimiter {
+pool() Pool
+new(pool)
+save_config(config) Result
+get_config(client_key) Result~ClientConfig~
+evaluate(config) Result~RateLimitResult~
}
class ClientConfig {
+client_key String
+algorithm AlgorithmType
+limit u32
+window_seconds Option<u32>
+refill_rate Option<u32>
}
class AlgorithmType {
<<enum>>
TokenBucket
SlidingWindow
}
RateLimiter --> ClientConfig : "persists/reads"
ClientConfig --> AlgorithmType : "uses"
```

**Diagram sources**
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [models.rs:1-19](file://src/models.rs#L1-L19)

**Section sources**
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [models.rs:1-19](file://src/models.rs#L1-L19)

### Evaluation Flow and Immediate Application
When a client invokes /evaluate?client_key=..., the service:
- Retrieves the latest configuration from Redis.
- Executes the appropriate Lua script (token bucket or sliding window) atomically.
- Records usage statistics asynchronously.
- Returns headers indicating limit, remaining, and reset time.

```mermaid
sequenceDiagram
participant C as "Client"
participant A as "Axum Router"
participant H as "handlers : : evaluate"
participant RL as "RateLimiter"
participant R as "Redis"
participant S as "StatsCollector"
C->>A : "GET /evaluate?client_key=..."
A->>H : "Invoke handler"
H->>RL : "get_config(client_key)"
RL->>R : "GET config : {client_key}"
R-->>RL : "JSON config or NotFound"
RL-->>H : "ClientConfig"
H->>RL : "evaluate(ClientConfig)"
RL->>R : "Invoke Lua script (atomic)"
R-->>RL : "{allowed, remaining, reset}"
RL-->>H : "RateLimitResult"
H->>S : "record(client_key, allowed)"
H-->>C : "Response with X-RateLimit-* headers"
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:40-94](file://src/rate_limit.rs#L40-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

**Section sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:40-94](file://src/rate_limit.rs#L40-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

### Lua Scripts for Atomic Rate Limiting
Both algorithms execute inside Redis Lua scripts to ensure atomicity and correctness under concurrency.

- Token bucket:
  - Maintains tokens and last_refill_ts in a hash.
  - Refills based on elapsed milliseconds and refill_rate.
  - Caps tokens at limit and sets TTL for idle eviction.
- Sliding window:
  - Uses a sorted set with timestamps as scores.
  - Removes expired entries outside the window.
  - Adds new entry if under limit and sets PEXPIRE equal to window duration.

```mermaid
flowchart TD
TBStart(["Token Bucket Script Entry"]) --> ReadState["Read tokens and last_refill_ts"]
ReadState --> InitCheck{"Initialized?"}
InitCheck --> |No| Init["Initialize tokens=limit, last_refill_ts=current_ms"]
InitCheck --> |Yes| CalcElapsed["Compute elapsed_ms = now - last_refill_ts"]
Init --> CalcElapsed
CalcElapsed --> NewTokens["new_tokens = tokens + elapsed_ms * refill_rate / 1000"]
NewTokens --> Cap["Cap at limit"]
Cap --> TryConsume{"new_tokens >= 1?"}
TryConsume --> |Yes| Dec["tokens = new_tokens - 1"]
Dec --> Persist["HSET tokens,last_refill_ts + EXPIRE"]
Persist --> Allow["Return {1, new_tokens}"]
TryConsume --> |No| Deny["Return {0, 0}"]
```

**Diagram sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)

```mermaid
flowchart TD
SWStart(["Sliding Window Script Entry"]) --> WindowStart["window_start = now - window_size_ms"]
WindowStart --> Trim["ZREMRANGEBYSCORE key -inf window_start"]
Trim --> Count["count = ZCARD key"]
Count --> UnderLimit{"count < limit?"}
UnderLimit --> |Yes| Add["ZADD key score=now member=now:count"]
Add --> Expire["PEXPIRE key window_size_ms"]
Expire --> Allow["Return {1, limit - count - 1}"]
UnderLimit --> |No| Deny["Return {0, 0}"]
```

**Diagram sources**
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Error Handling and Response Semantics
AppError variants map to HTTP responses:
- Redis errors: 500 Internal Server Error
- Pool errors: 503 Service Unavailable
- Not found: 404 Not Found
- Validation errors: 400 Bad Request
- Internal errors: 500 Internal Server Error

Configuration update failures:
- Validation errors return 400 with a descriptive message.
- Redis connectivity issues during save_config propagate as 503 or 500 depending on the underlying error type.

Evaluation-time errors:
- Missing configuration returns 404 Not Found.
- Redis/script execution errors return 500 Internal Server Error.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)

## Dependency Analysis
High-level dependencies:
- main.rs wires routes and shares AppState across handlers.
- handlers.rs depends on models, config, and app state.
- rate_limit.rs depends on Redis pool and Lua scripts.
- stats.rs records metrics asynchronously using Redis.

```mermaid
graph LR
Main["main.rs"] --> Handlers["handlers.rs"]
Main --> Config["config.rs"]
Main --> Models["models.rs"]
Main --> RateLimit["rate_limit.rs"]
Main --> Stats["stats.rs"]
Handlers --> Models
Handlers --> Config
RateLimit --> Models
RateLimit --> LuaTB["token_bucket.lua"]
RateLimit --> LuaSW["sliding_window.lua"]
Stats --> Models
```

**Diagram sources**
- [main.rs:1-47](file://src/main.rs#L1-L47)
- [handlers.rs:1-12](file://src/handlers.rs#L1-L12)
- [rate_limit.rs:1-25](file://src/rate_limit.rs#L1-L25)
- [stats.rs:1-8](file://src/stats.rs#L1-L8)

**Section sources**
- [main.rs:1-47](file://src/main.rs#L1-L47)
- [handlers.rs:1-12](file://src/handlers.rs#L1-L12)
- [rate_limit.rs:1-25](file://src/rate_limit.rs#L1-L25)
- [stats.rs:1-8](file://src/stats.rs#L1-L8)

## Performance Considerations
- Atomicity: Both rate limiting algorithms run inside Redis Lua scripts, ensuring consistent state transitions under concurrent access.
- Persistence: Configuration updates use a single SET operation, minimizing contention and avoiding multi-key transactions.
- Asynchronous stats: Stats collection is fire-and-forget to avoid blocking hot paths.
- Timeouts and TTLs: Lua scripts set appropriate TTLs to evict stale keys and reduce memory growth.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and resolutions:
- Validation failures:
  - Symptom: 400 Bad Request with validation message.
  - Cause: limit equals zero, or missing/invalid algorithm-specific parameters.
  - Resolution: Ensure limit > 0 and provide required fields for the selected algorithm.
- Redis connectivity problems:
  - Symptom: 503 Service Unavailable or 500 Internal Server Error.
  - Cause: Redis pool errors or network issues.
  - Resolution: Verify REDIS_URL, Redis availability, and firewall rules.
- Missing configuration:
  - Symptom: 404 Not Found when evaluating.
  - Cause: No configuration persisted for the requested client_key.
  - Resolution: Call POST /admin/config first to create/update the configuration.
- Inconsistent results after update:
  - Cause: Clients may still hold cached configurations locally (not applicable here since configs are fetched per request).
  - Resolution: Confirm clients call /evaluate after updates; verify Redis contains the expected config key.

Operational tips:
- Use GET /health to confirm service and Redis connectivity.
- Use GET /stats to review recent request/denied counts.
- Inspect logs for warnings emitted by stats recording failures.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [stats.rs:49-57](file://src/stats.rs#L49-L57)

## Conclusion
The service implements dynamic configuration updates through a simple and robust pattern: validate, persist to Redis, and consume immediately on evaluation. Redis-backed Lua scripts guarantee atomic rate limiting under concurrency. While the current implementation lacks explicit versioning, audit logging, and rollback features, its design makes these extensions straightforward. Recommended enhancements include adding configuration versions, audit trails, and optimistic locking to support safe rollbacks and conflict resolution in multi-writer environments.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Practical Examples

- Create or update a token bucket configuration:
  - Method: POST /admin/config
  - Body fields: client_key, algorithm=token_bucket, limit, refill_rate
  - Expected response: 200 OK with status ok
- Create or update a sliding window configuration:
  - Method: POST /admin/config
  - Body fields: client_key, algorithm=sliding_window, limit, window_seconds
  - Expected response: 200 OK with status ok
- Evaluate a client’s rate limit:
  - Method: GET /evaluate?client_key=...
  - Headers returned: X-RateLimit-Limit, X-RateLimit-Remaining, X-RateLimit-Reset
  - Status: 200 if allowed, 429 if denied

Note: These examples describe the API contract and expected behaviors derived from the implementation.

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [models.rs:10-19](file://src/models.rs#L10-L19)

### Versioning, Audit Logging, and Rollback Strategies

Current state:
- No explicit version field in ClientConfig.
- No audit log storage for configuration changes.
- No rollback mechanism beyond overwriting the existing configuration.

Recommended approach:
- Introduce a version field in ClientConfig and store it alongside the configuration.
- Implement optimistic locking by comparing versions on update and rejecting conflicting updates.
- Maintain an append-only audit log (e.g., Redis list or external log sink) capturing change events with timestamps and actor identity.
- Provide a rollback endpoint that restores a previous version from the audit log.

These enhancements would improve safety and observability for multi-writer scenarios and compliance requirements.

[No sources needed since this section proposes conceptual improvements not present in the codebase]

### Concurrency and Consistency Guarantees

- Configuration writes:
  - Each update is a single SET to config:{client_key}, providing strong consistency for that key.
- Reads:
  - Evaluations perform a GET for the latest configuration before invoking the Lua script.
- Atomic rate limiting:
  - Lua scripts ensure atomic read-modify-write within Redis, preventing race conditions.
- Multi-instance deployments:
  - All instances share the same Redis backend, so updates are visible to all instances immediately after the SET completes.

Potential considerations:
- If future changes introduce multi-key transactions for configuration updates, consider using Redis transactions or Lua scripts to maintain atomicity.
- Monitor Redis latency and connection pool sizing to avoid bottlenecks under high load.

**Section sources**
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)
- [rate_limit.rs:40-52](file://src/rate_limit.rs#L40-L52)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)