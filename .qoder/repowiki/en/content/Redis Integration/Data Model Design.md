# Data Model Design

<cite>
**Referenced Files in This Document**
- [rate_limit.rs](file://src/rate_limit.rs)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [stats.rs](file://src/stats.rs)
- [models.rs](file://src/models.rs)
- [handlers.rs](file://src/handlers.rs)
- [main.rs](file://src/main.rs)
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
This document describes the Redis data model used by the application to implement client configuration storage and rate limiting. It focuses on key naming conventions, keyspace organization, data types (strings, hashes, sorted sets), field definitions, relationships between structures, memory usage patterns, expiration strategies, and lifecycle management. It also provides example Redis commands and data layouts for each component.

## Project Structure
The Redis integration is implemented across a few core modules:
- Client configuration persistence and retrieval
- Token bucket state management via Lua scripts
- Sliding window timestamp tracking via Lua scripts
- Aggregated request statistics using hash fields with TTL

```mermaid
graph TB
subgraph "Application"
A["RateLimiter<br/>config.rs, models.rs"]
B["StatsCollector<br/>stats.rs"]
C["Handlers<br/>handlers.rs"]
end
subgraph "Redis Keyspace"
K1["config:{client_key}<br/>String (JSON)"]
K2["ratelimit:{client_key}<br/>Hash (Token Bucket)"]
K3["ratelimit:{client_key}:window<br/>Sorted Set (Sliding Window)"]
K4["stats:{client_key}<br/>Hash (requests, denied)"]
end
C --> A
C --> B
A --> K1
A --> K2
A --> K3
B --> K4
```

**Diagram sources**
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)

**Section sources**
- [main.rs:20-59](file://src/main.rs#L20-L59)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)

## Core Components
- Configuration store: JSON-serialized client configuration stored as a string under config:{client_key}.
- Token bucket state: Hash under ratelimit:{client_key} storing tokens and last_refill_ts.
- Sliding window timestamps: Sorted set under ratelimit:{client_key}:window storing per-request timestamps.
- Request statistics: Hash under stats:{client_key} with counters requests and denied.

Key naming conventions:
- config:{client_key} — String containing JSON representation of ClientConfig.
- ratelimit:{client_key} — Hash for token bucket state.
- ratelimit:{client_key}:window — Sorted set for sliding window timestamps.
- stats:{client_key} — Hash for aggregated request counts.

Data type summary:
- Strings: JSON payloads for configuration.
- Hashes: Token bucket fields and stats counters.
- Sorted Sets: Timestamp-scored entries for sliding windows.

Relationships:
- Handlers read config from config:{client_key}, then evaluate against either ratelimit:{client_key} or ratelimit:{client_key}:window depending on algorithm.
- Stats are recorded independently under stats:{client_key} after evaluation.

**Section sources**
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [models.rs:10-31](file://src/models.rs#L10-L31)

## Architecture Overview
The evaluation flow reads client configuration, selects an algorithm, and updates the corresponding Redis structure atomically via Lua scripts. Statistics are recorded asynchronously.

```mermaid
sequenceDiagram
participant Client as "Client"
participant Handler as "evaluate handler"
participant Limiter as "RateLimiter"
participant Redis as "Redis"
participant Stats as "StatsCollector"
Client->>Handler : GET /evaluate?client_key=...
Handler->>Limiter : get_config(client_key)
Limiter->>Redis : GET config : {client_key}
Redis-->>Limiter : JSON payload
Limiter-->>Handler : ClientConfig
Handler->>Limiter : evaluate(ClientConfig)
alt Algorithm = TokenBucket
Limiter->>Redis : EVAL token_bucket.lua KEYS[1]=ratelimit : {client_key}
Redis-->>Limiter : {allowed, remaining}
else Algorithm = SlidingWindow
Limiter->>Redis : EVAL sliding_window.lua KEYS[1]=ratelimit : {client_key} : window
Redis-->>Limiter : {allowed, remaining}
end
Limiter-->>Handler : RateLimitResult
Handler->>Stats : record(client_key, allowed)
Stats->>Redis : HINCRBY stats : {client_key} ...
Handler-->>Client : Response + headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:40-94](file://src/rate_limit.rs#L40-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

## Detailed Component Analysis

### Configuration Store: config:{client_key}
- Purpose: Persist per-client rate limiting policy.
- Key pattern: config:{client_key}
- Type: String
- Value: JSON-serialized ClientConfig object
- Fields in JSON:
  - client_key: unique identifier for the client
  - algorithm: one of token_bucket or sliding_window
  - limit: maximum burst or window capacity
  - refill_rate: required when algorithm is token_bucket
  - window_seconds: required when algorithm is sliding_window
- Operations:
  - Save: SET config:{client_key} <json>
  - Load: GET config:{client_key}
- Expiration: None configured; persists until explicitly removed.
- Memory: Proportional to serialized JSON size; typically small.
- Lifecycle: Created/updated via admin endpoint; read during evaluation.

Example commands:
- SET config:example_client {"client_key":"example_client","algorithm":"token_bucket","limit":10,"refill_rate":2}
- GET config:example_client

**Section sources**
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [models.rs:10-31](file://src/models.rs#L10-L31)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)

### Token Bucket State: ratelimit:{client_key}
- Purpose: Track token availability and last refill time for burst control.
- Key pattern: ratelimit:{client_key}
- Type: Hash
- Fields:
  - tokens: current number of available tokens (float-like value stored as integer arithmetic in Lua)
  - last_refill_ts: last update timestamp in milliseconds
- Atomic operations: Implemented in Lua script that reads, refills based on elapsed time, caps at limit, consumes one token if possible, and writes back state.
- Expiration: Fixed TTL of 1500 seconds applied on successful operations to evict idle buckets.
- Memory: Constant-size hash per client; minimal overhead.
- Lifecycle: Initialized on first request; updated on each allowed request; expires if idle beyond TTL.

Example commands:
- HGETALL ratelimit:example_client
- EXPIRE ratelimit:example_client 1500

Lua script inputs:
- KEYS[1] = ratelimit:{client_key}
- ARGV[1] = limit
- ARGV[2] = refill_rate
- ARGV[3] = current_timestamp_ms

Lua script outputs:
- Array: [allowed (1/0), remaining_tokens]

**Section sources**
- [rate_limit.rs:54-75](file://src/rate_limit.rs#L54-L75)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)

### Sliding Window Timestamps: ratelimit:{client_key}:window
- Purpose: Count requests within a rolling time window using timestamps.
- Key pattern: ratelimit:{client_key}:window
- Type: Sorted Set
- Members: Unique identifiers composed of current timestamp and count to ensure uniqueness.
- Scores: Millisecond timestamps used for ordering and pruning.
- Atomic operations: Implemented in Lua script that prunes expired entries, counts current window, adds new entry if under limit, and sets TTL equal to window duration.
- Expiration: PEXPIRE set to window_size_ms so the entire set expires after the window elapses.
- Memory: O(n) where n is number of requests in the current window; bounded by limit.
- Lifecycle: Entries added per allowed request; automatically pruned and expired.

Example commands:
- ZRANGEBYSCORE ratelimit:example_client:window -inf +inf
- ZCARD ratelimit:example_client:window
- PEXPIRE ratelimit:example_client:window 60000

Lua script inputs:
- KEYS[1] = ratelimit:{client_key}:window
- ARGV[1] = limit
- ARGV[2] = window_size_ms
- ARGV[3] = current_timestamp_ms

Lua script outputs:
- Array: [allowed (1/0), remaining_capacity]

**Section sources**
- [rate_limit.rs:76-94](file://src/rate_limit.rs#L76-L94)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Request Statistics: stats:{client_key}
- Purpose: Aggregate total requests and denials per client for reporting.
- Key pattern: stats:{client_key}
- Type: Hash
- Fields:
  - requests: total number of requests
  - denied: total number of denied requests
- Operations:
  - Increment requests: HINCRBY stats:{client_key} requests 1
  - Increment denied: HINCRBY stats:{client_key} denied 1 (only when denied)
  - TTL: EXPIRE stats:{client_key} 3600
- Concurrency: Recorded asynchronously (fire-and-forget) to avoid blocking request path.
- Retrieval: SCAN with MATCH stats:* followed by HGETALL for each key.
- Memory: Constant-size hash per client; short-lived due to TTL.
- Lifecycle: Updated on each evaluation; expires after one hour if not refreshed.

Example commands:
- HINCRBY stats:example_client requests 1
- HINCRBY stats:example_client denied 1
- EXPIRE stats:example_client 3600
- HGETALL stats:example_client

**Section sources**
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)

## Dependency Analysis
The following diagram shows how components depend on Redis keys and scripts:

```mermaid
graph LR
H["handlers.rs"] --> RL["rate_limit.rs"]
RL --> TB["scripts/token_bucket.lua"]
RL --> SW["scripts/sliding_window.lua"]
H --> ST["stats.rs"]
RL --> K_CFG["config:{client_key}"]
RL --> K_TB["ratelimit:{client_key}"]
RL --> K_SW["ratelimit:{client_key}:window"]
ST --> K_STATS["stats:{client_key}"]
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [stats.rs:16-107](file://src/stats.rs#L16-L107)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:20-59](file://src/main.rs#L20-L59)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)

## Performance Considerations
- Atomicity: Both algorithms use Lua scripts to ensure atomic read-modify-write operations, avoiding race conditions and reducing round-trips.
- Memory footprint:
  - Token bucket: constant-size hash per client.
  - Sliding window: linear in number of requests within the window; bounded by limit.
  - Config: small JSON payload per client.
  - Stats: constant-size hash per client with 1-hour TTL.
- Expiration strategies:
  - Token bucket: fixed 1500-second TTL to reclaim idle state.
  - Sliding window: TTL equals window duration to auto-expire old windows.
  - Stats: 3600-second TTL to bound long-term growth.
- Asynchronous recording: Stats are recorded in background tasks to minimize latency impact on request handling.
- Scanning: Stats retrieval uses SCAN with COUNT to avoid blocking the server while enumerating keys.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and checks:
- Missing configuration: If GET config:{client_key} returns nil, evaluation will fail with a “not found” error. Ensure configure_client has been called successfully.
- Validation errors: The handler enforces non-zero limits and required parameters per algorithm; check request payloads.
- Redis connectivity: Health check uses PING; failures indicate pool or network issues.
- Token bucket behavior: Verify HGETALL ratelimit:{client_key} contains tokens and last_refill_ts; confirm EXPIRE is set appropriately.
- Sliding window behavior: Use ZRANGEBYSCORE to inspect timestamps; ensure PEXPIRE aligns with window_seconds.
- Stats discrepancies: Since stats are fire-and-forget, brief inconsistencies may occur; re-check after retries.

Operational commands:
- Health: PING
- Inspect config: GET config:{client_key}
- Inspect token bucket: HGETALL ratelimit:{client_key}
- Inspect sliding window: ZRANGE ratelimit:{client_key}:window 0 -1 WITHSCORES
- Inspect stats: HGETALL stats:{client_key}

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [rate_limit.rs:40-52](file://src/rate_limit.rs#L40-L52)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

## Conclusion
The Redis data model cleanly separates concerns:
- Configuration as JSON strings keyed by client.
- Token bucket state as a compact hash with a fixed TTL.
- Sliding window state as a sorted set of timestamps with window-based TTL.
- Lightweight, short-lived statistics hashes for observability.

This design balances correctness (atomic Lua scripts), performance (minimal memory and TTLs), and operational clarity (predictable key namespaces).

[No sources needed since this section summarizes without analyzing specific files]