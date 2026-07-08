# Statistics Collection and Aggregation

<cite>
**Referenced Files in This Document**
- [stats.rs](file://src/stats.rs)
- [main.rs](file://src/main.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [config.rs](file://src/config.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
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
This document explains the statistics collection system used to record request and denial counts per client, with a focus on:
- Fire-and-forget metrics recording using tokio::spawn for non-blocking operations
- Redis data structure design using hash keys (stats:{client_key}) storing requests and denied counts
- HINCRBY atomic operations for thread-safe counter increments
- Automatic expiration handling via EXPIRE commands
- SCAN-based aggregation that avoids blocking Redis when scanning large key spaces
- Performance considerations, memory management, and error handling strategies
- Examples of statistics data structures and how to extend the system for additional metrics

The system integrates with an Axum web server and uses a Redis connection pool for efficient, concurrent access.

## Project Structure
The statistics subsystem is implemented primarily in src/stats.rs and integrated into the application through handlers and main initialization. The relevant modules are:
- stats.rs: StatsCollector implementation for recording and aggregating metrics
- handlers.rs: HTTP endpoints that trigger recording and expose aggregated stats
- models.rs: Data model for ClientStats returned by the aggregation endpoint
- config.rs: Error types and configuration used across the app
- rate_limit.rs: Rate limiting logic that produces allowed/denied results recorded by stats
- Lua scripts: Token bucket and sliding window algorithms executed atomically in Redis
- Cargo.toml: Dependencies including redis, deadpool-redis, tokio, tracing

```mermaid
graph TB
subgraph "Application"
A["Axum Router"]
H["handlers.rs<br/>evaluate(), get_stats()"]
S["stats.rs<br/>StatsCollector"]
M["models.rs<br/>ClientStats"]
C["config.rs<br/>AppError"]
R["rate_limit.rs<br/>RateLimiter"]
end
subgraph "Redis"
K1["Hash Key 'stats:{client_key}'<br/>fields: requests, denied"]
K2["Config Keys 'config:{client_key}'"]
K3["Rate Limit Keys 'ratelimit:*'"]
end
A --> H
H --> R
H --> S
S --> K1
R --> K3
R --> K2
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [models.rs:33-38](file://src/models.rs#L33-L38)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)

**Section sources**
- [stats.rs:1-109](file://src/stats.rs#L1-109)
- [handlers.rs:1-92](file://src/handlers.rs#L1-92)
- [models.rs:1-39](file://src/models.rs#L1-39)
- [config.rs:1-57](file://src/config.rs#L1-57)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-96)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- StatsCollector: Provides two primary methods:
  - record(client_key, allowed): Fire-and-forget increment of counters in Redis
  - get_all_stats(): Aggregate all stats hashes using SCAN and return Vec<ClientStats>
- ClientStats: Struct representing per-client aggregated metrics (client_key, requests, denied)
- Integration points:
  - evaluate handler calls stats.record after rate limit evaluation
  - get_stats handler returns aggregated stats via /stats endpoint

Key behaviors:
- Non-blocking recording via tokio::spawn
- Atomic increments via HINCRBY
- Expiration via EXPIRE on each write
- Non-blocking aggregation via SCAN + COUNT

**Section sources**
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [models.rs:33-38](file://src/models.rs#L33-L38)

## Architecture Overview
The statistics flow is decoupled from request processing:
- Request arrives at /evaluate
- Rate limiter evaluates and returns allowed/denied
- Handler records stats asynchronously without blocking response
- Admin or dashboard can call /stats to aggregate all stats hashes

```mermaid
sequenceDiagram
participant Client as "HTTP Client"
participant Axum as "Axum Router"
participant Handler as "handlers.evaluate()"
participant Limiter as "rate_limit.evaluate()"
participant Stats as "stats.record()"
participant Redis as "Redis"
Client->>Axum : GET /evaluate?client_key=...
Axum->>Handler : invoke evaluate()
Handler->>Limiter : evaluate(config)
Limiter-->>Handler : {allowed, remaining, reset}
Handler->>Stats : record(client_key, allowed)
Note over Stats : tokio : : spawn -> fire-and-forget
Stats->>Redis : HINCRBY stats : {client_key} requests 1
alt denied
Stats->>Redis : HINCRBY stats : {client_key} denied 1
end
Stats->>Redis : EXPIRE stats : {client_key} 3600
Handler-->>Client : Response with headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

## Detailed Component Analysis

### StatsCollector: Record Flow
- Purpose: Increment counters for requests and denials per client without blocking the caller.
- Pattern: Uses tokio::spawn to run Redis operations asynchronously; errors are logged via tracing::warn.
- Redis operations:
  - HINCRBY stats:{client_key} requests 1
  - HINCRBY stats:{client_key} denied 1 (only if denied)
  - EXPIRE stats:{client_key} 3600 (automatic expiration)

```mermaid
flowchart TD
Start(["record(client_key, allowed)"]) --> Spawn["tokio::spawn(async move {...})"]
Spawn --> GetConn["Pool.get()"]
GetConn --> IncrReq["HINCRBY stats:{client_key} requests 1"]
IncrReq --> Denied{"denied?"}
Denied --> |Yes| IncrDeny["HINCRBY stats:{client_key} denied 1"]
Denied --> |No| Expire["EXPIRE stats:{client_key} 3600"]
IncrDeny --> Expire
Expire --> Done(["Return immediately"])
```

**Diagram sources**
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

**Section sources**
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

### StatsCollector: Aggregation Flow
- Purpose: Retrieve all stats hashes without blocking Redis.
- Approach: Use SCAN with MATCH "stats:*" and COUNT 100 to iterate keys, then HGETALL each key to read fields.
- Output: Vec<ClientStats> where each entry contains client_key, requests, denied.

```mermaid
flowchart TD
Start(["get_all_stats()"]) --> Conn["Pool.get()"]
Conn --> ScanLoop["SCAN cursor=0 MATCH stats:* COUNT 100"]
ScanLoop --> ForEachKey{"For each key"}
ForEachKey --> HGetAll["HGETALL stats:{client_key}"]
HGetAll --> Parse["Parse 'requests' and 'denied'"]
Parse --> Push["Push ClientStats{client_key, requests, denied}"]
Push --> NextCursor{"cursor == 0?"}
NextCursor --> |No| ScanLoop
NextCursor --> |Yes| Return(["Return Vec<ClientStats>"])
```

**Diagram sources**
- [stats.rs:60-107](file://src/stats.rs#L60-L107)

**Section sources**
- [stats.rs:60-107](file://src/stats.rs#L60-L107)

### Data Model: ClientStats
- Fields:
  - client_key: Identifier for the client
  - requests: Total number of requests recorded
  - denied: Total number of denied requests recorded
- Serialization: Used to return JSON from /stats endpoint

```mermaid
classDiagram
class ClientStats {
+string client_key
+u64 requests
+u64 denied
}
```

**Diagram sources**
- [models.rs:33-38](file://src/models.rs#L33-L38)

**Section sources**
- [models.rs:33-38](file://src/models.rs#L33-L38)

### Integration Points
- Evaluation path:
  - handlers.evaluate calls rate_limit.evaluate and then stats.record
- Aggregation path:
  - handlers.get_stats calls stats.get_all_stats and returns JSON

```mermaid
sequenceDiagram
participant API as "Axum Router"
participant Eval as "handlers.evaluate()"
participant RL as "rate_limit.evaluate()"
participant ST as "stats.record()"
participant AGG as "handlers.get_stats()"
participant RS as "stats.get_all_stats()"
API->>Eval : GET /evaluate
Eval->>RL : evaluate(config)
RL-->>Eval : result
Eval->>ST : record(client_key, allowed)
API->>AGG : GET /stats
AGG->>RS : get_all_stats()
RS-->>AGG : Vec<ClientStats>
AGG-->>API : JSON(Vec<ClientStats>)
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)

**Section sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)

## Dependency Analysis
- External dependencies:
  - redis crate with tokio-comp and connection-manager features for async operations
  - deadpool-redis for pooled connections
  - tokio runtime for async execution and spawning tasks
  - tracing for logging warnings on failures
- Internal dependencies:
  - stats.rs depends on config.rs (AppError), models.rs (ClientStats), and redis/deadpool-redis
  - handlers.rs depends on stats.rs and models.rs
  - main.rs wires AppState with StatsCollector and exposes routes

```mermaid
graph LR
Main["main.rs"] --> Handlers["handlers.rs"]
Handlers --> Stats["stats.rs"]
Handlers --> Models["models.rs"]
Stats --> Config["config.rs"]
Stats --> Models
Stats --> Redis["redis + deadpool-redis"]
Handlers --> RateLimit["rate_limit.rs"]
RateLimit --> Scripts["Lua scripts"]
```

**Diagram sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [handlers.rs:1-92](file://src/handlers.rs#L1-92)
- [stats.rs:1-109](file://src/stats.rs#L1-109)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-96)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [handlers.rs:1-92](file://src/handlers.rs#L1-92)
- [stats.rs:1-109](file://src/stats.rs#L1-109)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-96)

## Performance Considerations
- Non-blocking recording:
  - Using tokio::spawn ensures request latency is not impacted by Redis I/O
  - Errors are logged but do not affect response delivery
- Atomic increments:
  - HINCRBY is atomic and safe under high concurrency
- Expiration strategy:
  - EXPIRE 3600 seconds prevents unbounded growth of stats hashes
  - Each write refreshes TTL, ensuring active clients remain tracked
- SCAN-based aggregation:
  - SCAN with COUNT 100 avoids blocking Redis during full scans
  - Iterative approach scales with number of client keys
- Memory management:
  - Hash fields are small integers; TTL cleans up inactive entries
  - Avoid excessive field expansion; keep only necessary metrics
- Concurrency:
  - Connection pool reduces overhead and contention
  - Async Redis operations prevent thread blocking

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and strategies:
- Redis connectivity:
  - If Pool.get fails, log and handle gracefully; consider retry/backoff for critical paths
  - Health check endpoint verifies Redis availability
- Recording failures:
  - HINCRBY/EXPIRE failures are logged via tracing::warn; monitor logs for spikes
  - Ensure EXPIRE is always called even if denied branch is skipped
- Aggregation performance:
  - Tune SCAN COUNT based on expected number of keys and throughput
  - Consider pagination or caching if /stats is polled frequently
- Data consistency:
  - HINCRBY guarantees atomic increments; no need for explicit transactions for simple counters
  - If adding new fields, ensure parsing handles missing values safely

**Section sources**
- [stats.rs:49-56](file://src/stats.rs#L49-L56)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:26-56](file://src/config.rs#L26-L56)

## Conclusion
The statistics collection system employs a robust, scalable pattern:
- Fire-and-forget recording via tokio::spawn keeps request paths fast
- HINCRBY ensures accurate, thread-safe counters
- EXPIRE manages memory automatically
- SCAN-based aggregation avoids blocking Redis
- Clear integration points allow easy extension for additional metrics

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Example Statistics Data Structures
- Redis hash key: stats:{client_key}
  - Field "requests": total requests
  - Field "denied": total denied requests
- In-memory model: ClientStats
  - Fields: client_key, requests, denied

**Section sources**
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [models.rs:33-38](file://src/models.rs#L33-L38)

### Extending the System for Additional Metrics
To add a new metric (e.g., "latency_ms"):
- Update StatsCollector.record to include an additional HINCRBY or HINCRBYFLOAT operation for the new field
- Update get_all_stats to parse the new field from HGETALL and populate it in ClientStats
- Extend ClientStats struct with the new field
- Optionally adjust EXPIRE behavior if needed

Implementation references:
- Record path: [stats.rs:15-58](file://src/stats.rs#L15-L58)
- Aggregation path: [stats.rs:60-107](file://src/stats.rs#L60-L107)
- Data model: [models.rs:33-38](file://src/models.rs#L33-L38)

**Section sources**
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [models.rs:33-38](file://src/models.rs#L33-L38)