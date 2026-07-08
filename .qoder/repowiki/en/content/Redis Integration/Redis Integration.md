# Redis Integration

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [models.rs](file://src/models.rs)
- [handlers.rs](file://src/handlers.rs)
- [stats.rs](file://src/stats.rs)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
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
This document explains the Redis integration for the rate limiting service. It covers the data model and keyspace design, Lua-based atomic algorithms (token bucket and sliding window), connection pooling via Deadpool-Redis, configuration persistence, statistics collection, and operational guidance including cluster setup considerations, replication and failover strategies, performance optimization techniques, troubleshooting, and migration practices.

## Project Structure
The application is a Rust service built with Axum that uses Redis as the backing store for:
- Client configuration
- Rate limit state
- Sliding window counters
- Aggregated client statistics

```mermaid
graph TB
subgraph "Service"
A["main.rs<br/>App bootstrap"]
B["handlers.rs<br/>HTTP endpoints"]
C["rate_limit.rs<br/>RateLimiter"]
D["stats.rs<br/>StatsCollector"]
E["config.rs<br/>Config & errors"]
F["models.rs<br/>Data models"]
end
subgraph "Redis"
R1["Keyspace<br/>config:*<br/>ratelimit:*<br/>ratelimit:*:window<br/>stats:*"]
R2["Lua Scripts<br/>token_bucket.lua<br/>sliding_window.lua"]
end
A --> B
B --> C
B --> D
C --> R1
C --> R2
D --> R1
E -.-> A
F -.-> B
F -.-> C
```

**Diagram sources**
- [main.rs:20-59](file://src/main.rs#L20-L59)
- [handlers.rs:13-69](file://src/handlers.rs#L13-L69)
- [rate_limit.rs:6-95](file://src/rate_limit.rs#L6-L95)
- [stats.rs:6-108](file://src/stats.rs#L6-L108)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:20-59](file://src/main.rs#L20-L59)
- [handlers.rs:13-69](file://src/handlers.rs#L13-L69)
- [rate_limit.rs:6-95](file://src/rate_limit.rs#L6-L95)
- [stats.rs:6-108](file://src/stats.rs#L6-L108)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Core Components
- RateLimiter: Encapsulates Redis pool access and executes Lua scripts for token bucket and sliding window algorithms. Persists and retrieves client configuration from Redis strings.
- StatsCollector: Records per-client request/denied counts using Redis hashes and provides non-blocking aggregation via SCAN.
- Handlers: Expose HTTP endpoints to configure clients, evaluate limits, retrieve stats, and health check.
- Models: Define algorithm types, client configuration, evaluation parameters, results, and stats structures.
- Configuration: Loads Redis URL and server settings from environment variables; defines error mapping to HTTP responses.

Key responsibilities:
- Keyspace organization and TTL policies
- Atomic operations via Lua scripts
- Connection pooling and async execution
- Error handling and response mapping

**Section sources**
- [rate_limit.rs:6-95](file://src/rate_limit.rs#L6-L95)
- [stats.rs:6-108](file://src/stats.rs#L6-L108)
- [handlers.rs:13-69](file://src/handlers.rs#L13-L69)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:6-24](file://src/config.rs#L6-L24)

## Architecture Overview
The service initializes a Deadpool-Redis pool at startup and shares it across components. HTTP handlers fetch client configuration from Redis, then call into the RateLimiter which runs Lua scripts atomically against Redis. Statistics are recorded asynchronously without blocking request paths.

```mermaid
sequenceDiagram
participant Client as "Client"
participant API as "Axum Router"
participant Handler as "handlers.evaluate"
participant Limiter as "RateLimiter"
participant Pool as "Deadpool Pool"
participant Redis as "Redis Server"
participant Script as "Lua Script"
Client->>API : GET /evaluate?client_key=...
API->>Handler : invoke evaluate()
Handler->>Limiter : get_config(client_key)
Limiter->>Pool : get()
Pool-->>Limiter : conn
Limiter->>Redis : GET config : {client_key}
Redis-->>Limiter : JSON config
Limiter-->>Handler : ClientConfig
Handler->>Limiter : evaluate(ClientConfig)
Limiter->>Pool : get()
Pool-->>Limiter : conn
alt TokenBucket
Limiter->>Script : token_bucket.lua(KEYS[1], ARGV[limit, refill_rate, now_ms])
else SlidingWindow
Limiter->>Script : sliding_window.lua(KEYS[1], ARGV[limit, window_ms, now_ms])
end
Script-->>Limiter : {allowed, remaining}
Limiter-->>Handler : RateLimitResult
Handler->>Limiter : record stats (fire-and-forget)
Handler-->>Client : Response + X-RateLimit-* headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Data Model and Keyspace Design
- Configuration storage
  - Key pattern: config:{client_key}
  - Type: string
  - Value: JSON-serialized ClientConfig
  - TTL: not explicitly set by save/get; consider setting TTL if needed
- Rate limit state
  - Token Bucket
    - Key pattern: ratelimit:{client_key}
    - Type: hash
    - Fields: tokens, last_refill_ts
    - TTL: fixed expiration after updates
  - Sliding Window
    - Key pattern: ratelimit:{client_key}:window
    - Type: sorted set
    - Members: unique identifiers composed of timestamp and count
    - Scores: current timestamp in milliseconds
    - TTL: equals window duration in milliseconds
- Statistics
  - Key pattern: stats:{client_key}
  - Type: hash
  - Fields: requests, denied
  - TTL: one hour

```mermaid
erDiagram
CONFIG {
string key PK
json value
}
TOKEN_BUCKET {
string key PK
number tokens
number last_refill_ts
}
SLIDING_WINDOW {
string key PK
float score
string member
}
STATS {
string key PK
number requests
number denied
}
```

**Diagram sources**
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [token_bucket.lua:15-47](file://src/scripts/token_bucket.lua#L15-L47)
- [sliding_window.lua:10-38](file://src/scripts/sliding_window.lua#L10-L38)

**Section sources**
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [token_bucket.lua:15-47](file://src/scripts/token_bucket.lua#L15-L47)
- [sliding_window.lua:10-38](file://src/scripts/sliding_window.lua#L10-L38)

### Lua Script Implementation: Token Bucket
- Purpose: Atomically read and update token bucket state, cap tokens at burst limit, consume one token if available, and persist updated state with TTL.
- Inputs:
  - KEYS[1]: bucket key
  - ARGV[1]: limit (burst capacity)
  - ARGV[2]: refill_rate (tokens per second)
  - ARGV[3]: current_timestamp_ms
- State fields:
  - tokens: current token count
  - last_refill_ts: last update timestamp
- Output:
  - allowed flag and remaining tokens

```mermaid
flowchart TD
Start(["Entry"]) --> ReadState["Read 'tokens' and 'last_refill_ts' from hash"]
ReadState --> InitCheck{"Initialized?"}
InitCheck --> |No| Init["Set tokens = limit<br/>last_refill_ts = now_ms"]
InitCheck --> |Yes| CalcElapsed["elapsed_ms = now_ms - last_refill_ts"]
Init --> CalcElapsed
CalcElapsed --> Refill["new_tokens = tokens + elapsed_ms * refill_rate / 1000"]
Refill --> Cap["Cap new_tokens at limit"]
Cap --> Consume{"new_tokens >= 1?"}
Consume --> |Yes| Dec["new_tokens = new_tokens - 1"]
Dec --> Persist["HSET tokens, last_refill_ts<br/>EXPIRE key"]
Persist --> ReturnAllow["Return {1, new_tokens}"]
Consume --> |No| ReturnDeny["Return {0, 0}"]
```

**Diagram sources**
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)

**Section sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [rate_limit.rs:59-75](file://src/rate_limit.rs#L59-L75)

### Lua Script Implementation: Sliding Window
- Purpose: Implement a precise sliding window counter using a sorted set where members represent individual requests and scores are timestamps.
- Inputs:
  - KEYS[1]: window key
  - ARGV[1]: limit (max requests in window)
  - ARGV[2]: window_size_ms
  - ARGV[3]: current_timestamp_ms
- Behavior:
  - Remove expired entries outside the window
  - Count remaining entries
  - If under limit, add a new entry and set TTL equal to window size
  - Return allowed flag and remaining capacity

```mermaid
flowchart TD
Start(["Entry"]) --> ComputeStart["window_start = now_ms - window_size_ms"]
ComputeStart --> Trim["ZREMRANGEBYSCORE key -inf window_start"]
Trim --> Count["count = ZCARD key"]
Count --> Check{"count < limit?"}
Check --> |Yes| AddMember["member = now_ms:count<br/>ZADD key now_ms member"]
AddMember --> SetTTL["PEXPIRE key window_size_ms"]
SetTTL --> ReturnAllow["Return {1, limit - count - 1}"]
Check --> |No| ReturnDeny["Return {0, 0}"]
```

**Diagram sources**
- [sliding_window.lua:10-38](file://src/scripts/sliding_window.lua#L10-L38)

**Section sources**
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [rate_limit.rs:76-93](file://src/rate_limit.rs#L76-L93)

### Connection Pooling with Deadpool-Redis
- Initialization: The pool is created from a Redis URL configured via environment variables and shared across the application using Arc.
- Usage: Each operation acquires a connection from the pool, performs Redis commands or invokes Lua scripts, and returns the connection automatically.
- Runtime: Uses Tokio runtime for async I/O.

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
+save_config(config)
+get_config(client_key)
+evaluate(config)
+pool()
}
class StatsCollector {
-pool : Pool
+new(pool)
+record(client_key, allowed)
+get_all_stats()
}
class Config {
+redis_url : String
+server_addr : String
+instance_id : String
}
AppState --> RateLimiter : "holds"
AppState --> StatsCollector : "holds"
RateLimiter --> Config : "uses AppError"
StatsCollector --> Config : "uses AppError"
```

**Diagram sources**
- [main.rs:14-39](file://src/main.rs#L14-L39)
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [config.rs:6-24](file://src/config.rs#L6-L24)

**Section sources**
- [main.rs:31-39](file://src/main.rs#L31-L39)
- [rate_limit.rs:12-25](file://src/rate_limit.rs#L12-L25)
- [stats.rs:10-13](file://src/stats.rs#L10-L13)
- [config.rs:12-24](file://src/config.rs#L12-L24)

### Configuration Persistence and Retrieval
- Save: Serializes ClientConfig to JSON and stores under config:{client_key}.
- Get: Retrieves JSON and deserializes; returns not found error when missing.
- Validation: Enforced at handler layer before saving.

```mermaid
sequenceDiagram
participant H as "handlers.configure_client"
participant L as "RateLimiter.save_config"
participant P as "Pool"
participant R as "Redis"
H->>L : save_config(ClientConfig)
L->>P : get()
P-->>L : conn
L->>R : SET config : {client_key} JSON
R-->>L : OK
L-->>H : Ok(())
```

**Diagram sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [models.rs:10-19](file://src/models.rs#L10-L19)

### Statistics Collection
- Recording: Fire-and-forget increments requests and optionally denied counters in stats:{client_key} hash; sets one-hour TTL.
- Reading: Non-blocking SCAN over stats:* keys, followed by HGETALL per key to aggregate results.

```mermaid
sequenceDiagram
participant H as "handlers.evaluate"
participant S as "StatsCollector.record"
participant T as "tokio : : spawn"
participant P as "Pool"
participant R as "Redis"
H->>S : record(client_key, allowed)
S->>T : spawn background task
T->>P : get()
P-->>T : conn
T->>R : HINCRBY stats : {client_key} requests 1
alt denied
T->>R : HINCRBY stats : {client_key} denied 1
end
T->>R : EXPIRE stats : {client_key} 3600
```

**Diagram sources**
- [handlers.rs:49-49](file://src/handlers.rs#L49-L49)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

**Section sources**
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [stats.rs:61-107](file://src/stats.rs#L61-L107)

## Dependency Analysis
External dependencies relevant to Redis integration:
- redis crate with tokio-comp and connection-manager features
- deadpool-redis for connection pooling
- serde/serde_json for configuration serialization
- chrono for timestamps
- dotenvy for environment loading

```mermaid
graph LR
Cargo["Cargo.toml"]
Main["main.rs"]
RL["rate_limit.rs"]
ST["stats.rs"]
HD["handlers.rs"]
CFG["config.rs"]
MOD["models.rs"]
LUA1["token_bucket.lua"]
LUA2["sliding_window.lua"]
Cargo --> Main
Main --> RL
Main --> ST
Main --> HD
RL --> LUA1
RL --> LUA2
RL --> CFG
ST --> CFG
HD --> MOD
HD --> RL
HD --> ST
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [main.rs:1-18](file://src/main.rs#L1-L18)
- [rate_limit.rs:1-10](file://src/rate_limit.rs#L1-L10)
- [stats.rs:1-5](file://src/stats.rs#L1-L5)
- [handlers.rs:1-12](file://src/handlers.rs#L1-L12)
- [config.rs:1-10](file://src/config.rs#L1-L10)
- [models.rs:1-8](file://src/models.rs#L1-L8)
- [token_bucket.lua:1-9](file://src/scripts/token_bucket.lua#L1-L9)
- [sliding_window.lua:1-9](file://src/scripts/sliding_window.lua#L1-L9)

**Section sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [main.rs:1-18](file://src/main.rs#L1-L18)

## Performance Considerations
- Atomicity and latency
  - Use Lua scripts to perform multi-step operations atomically on the server side, reducing round-trips and race conditions.
- Connection pooling
  - Deadpool-Redis minimizes connection overhead and reuses connections across tasks. Ensure pool sizing matches expected concurrency.
- Memory optimization
  - Token bucket: Fixed TTL on idle keys avoids unbounded growth.
  - Sliding window: PEXPIRE aligned with window duration ensures timely cleanup.
  - Stats: One-hour TTL prevents long-lived accumulation.
- Pipeline usage
  - For batch writes (e.g., bulk stats recording), consider pipelining multiple commands to reduce network overhead.
- Time synchronization
  - All scripts rely on millisecond timestamps provided by the caller. Ensure consistent time sources across instances.
- Key patterns and scanning
  - Avoid heavy use of KEYS; use SCAN for enumeration as implemented in stats retrieval.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
- Connection timeouts and pool exhaustion
  - Symptoms: ServiceUnavailable or internal errors during Redis operations.
  - Actions: Verify REDIS_URL, ensure Redis is reachable, tune pool size and timeouts, monitor pool acquisition metrics.
- Memory usage monitoring
  - Inspect memory consumption of keyspaces:
    - config:* (JSON payloads)
    - ratelimit:* (hashes)
    - ratelimit:*:window (sorted sets)
    - stats:* (hashes)
  - Validate TTLs are applied as expected and adjust based on workload.
- Data persistence configuration
  - Confirm Redis persistence strategy (AOF/RDB) aligns with durability requirements.
  - For high-throughput scenarios, consider disabling or tuning persistence to reduce write amplification.
- Lua script behavior
  - Verify arguments passed to scripts match expected types and ranges.
  - Check for integer arithmetic implications in refill calculations.
- Health checks
  - Use the health endpoint to validate connectivity and instance identity.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [stats.rs:49-57](file://src/stats.rs#L49-L57)

## Conclusion
The rate limiter integrates tightly with Redis through well-defined keyspace conventions, Lua-based atomic algorithms, and efficient connection pooling. The design balances correctness, performance, and observability while providing clear extension points for future enhancements such as pipeline optimizations and advanced clustering configurations.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Redis Cluster Setup Considerations
- Key hashing and slot distribution
  - Ensure consistent hashing so that all keys for a given client remain co-located when possible.
- Failover handling
  - Configure sentinel or cluster-aware clients to handle node failures transparently.
- Replication
  - Prefer synchronous replication for critical configuration reads if consistency is required; otherwise accept eventual consistency for rate limit decisions.
- Partitioning
  - Monitor hotspots on frequently accessed client keys; consider sharding strategies if necessary.

[No sources needed since this section provides general guidance]

### Migration Guides for Redis Upgrades and Schema Changes
- Version compatibility
  - Verify Redis command availability (e.g., PEXPIRE, ZREMRANGEBYSCORE) in target versions.
- Backward-compatible schema changes
  - Introduce versioned keys or fields and support legacy formats during transition.
- Rolling upgrades
  - Deploy new code alongside old, allow dual-read/write periods, then retire legacy keys.
- Data migration scripts
  - Provide offline tools to transform existing keys to new formats safely.

[No sources needed since this section provides general guidance]