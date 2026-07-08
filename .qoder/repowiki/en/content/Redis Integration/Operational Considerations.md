# Operational Considerations

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [Cargo.toml](file://Cargo.toml)
- [load_test.js](file://load_test.js)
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
This document provides operational guidance for deploying and maintaining the Redis-backed rate limiter application. It focuses on:
- Redis cluster setup for horizontal scaling
- Replication strategies for high availability
- Failover handling procedures
- Monitoring approaches (memory usage, slow queries, connection pool metrics)
- Backup and recovery procedures with data persistence configuration (RDB/AOF)
- Capacity planning guidelines
- Security considerations (authentication, network isolation, access control)
- Disaster recovery procedures and migration strategies for upgrades and schema changes

The application uses a single shared Redis instance via a connection pool to implement distributed rate limiting using Lua scripts and hash/sorted set structures.

## Project Structure
The project is an Axum-based HTTP service that:
- Configures a Redis connection pool from environment variables
- Exposes endpoints to configure clients, evaluate rate limits, check health, and retrieve stats
- Uses Lua scripts for atomic rate-limiting logic
- Records per-client statistics asynchronously

```mermaid
graph TB
subgraph "Application"
A_main["main.rs"]
A_config["config.rs"]
A_handlers["handlers.rs"]
A_rate["rate_limit.rs"]
A_stats["stats.rs"]
A_models["models.rs"]
A_scripts_tb["scripts/token_bucket.lua"]
A_scripts_sw["scripts/sliding_window.lua"]
end
subgraph "Redis"
R_pool["Connection Pool<br/>(deadpool-redis)"]
R_data["Keyspace:<br/>config:*<br/>ratelimit:*<br/>stats:*"]
end
A_main --> A_config
A_main --> A_rate
A_main --> A_stats
A_handlers --> A_rate
A_handlers --> A_stats
A_rate --> R_pool
A_stats --> R_pool
R_pool --> R_data
A_rate --> A_scripts_tb
A_rate --> A_scripts_sw
```

**Diagram sources**
- [main.rs:14-58](file://src/main.rs#L14-L58)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [handlers.rs:13-87](file://src/handlers.rs#L13-L87)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:14-58](file://src/main.rs#L14-L58)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [handlers.rs:13-87](file://src/handlers.rs#L13-L87)
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

## Core Components
- Configuration and error mapping:
  - Reads REDIS_URL, SERVER_ADDR, INSTANCE_ID from environment
  - Maps Redis/pool errors to HTTP responses
- Application state:
  - Holds shared RateLimiter and StatsCollector instances backed by a Redis connection pool
- Rate limiting:
  - Stores client configs under config:* keys
  - Evaluates requests using Lua scripts for token bucket or sliding window algorithms
  - Returns standard rate limit headers
- Statistics collection:
  - Asynchronously increments counters in stats:* hashes with TTL
  - Scans and aggregates stats across all clients

Key responsibilities and interactions are implemented in the following files:
- [config.rs](file://src/config.rs)
- [main.rs](file://src/main.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)

**Section sources**
- [config.rs:6-56](file://src/config.rs#L6-L56)
- [main.rs:14-58](file://src/main.rs#L14-L58)
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [stats.rs:15-108](file://src/stats.rs#L15-L108)
- [handlers.rs:13-87](file://src/handlers.rs#L13-L87)
- [models.rs:1-39](file://src/models.rs#L1-L39)

## Architecture Overview
The system follows a simple request flow:
- Client calls /evaluate with a client_key
- The handler retrieves the client’s configuration from Redis
- The rate limiter executes the appropriate Lua script atomically against Redis
- The stats collector records request/deny counts asynchronously
- Health checks validate connectivity to Redis

```mermaid
sequenceDiagram
participant C as "Client"
participant H as "handlers.rs"
participant RL as "rate_limit.rs"
participant ST as "stats.rs"
participant RP as "deadpool-redis Pool"
participant RD as "Redis"
C->>H : GET /evaluate?client_key=...
H->>RL : get_config(client_key)
RL->>RP : acquire connection
RP-->>RD : GET config : {client_key}
RD-->>RP : JSON config
RP-->>RL : config
RL->>RP : invoke Lua script (token_bucket or sliding_window)
RP-->>RD : KEYS[1] + ARGV[...]
RD-->>RP : {allowed, remaining}
RP-->>RL : result
RL-->>H : RateLimitResult
H->>ST : record(client_key, allowed)
ST->>RP : async HINCRBY + EXPIRE
RP-->>RD : stats : * updates
H-->>C : Response with X-RateLimit-* headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:40-94](file://src/rate_limit.rs#L40-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)
- [sliding_window.lua:10-38](file://src/scripts/sliding_window.lua#L10-L38)

## Detailed Component Analysis

### Redis Connection and Pooling
- The application constructs a deadpool-redis pool from REDIS_URL and runs it with Tokio runtime.
- All Redis operations go through this pool, ensuring efficient reuse of connections.
- Health endpoint performs a PING to verify connectivity.

Operational implications:
- Ensure REDIS_URL points to a reliable endpoint (single node, sentinel, or cluster URL depending on deployment).
- Tune pool size based on concurrency and latency targets.
- Monitor pool acquisition failures and map them to service unavailability responses.

**Section sources**
- [main.rs:31-39](file://src/main.rs#L31-L39)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [Cargo.toml:9-10](file://Cargo.toml#L9-L10)

### Rate Limiting Logic
- Client configurations are stored under config:* keys as JSON.
- Evaluation uses one of two Lua scripts:
  - Token bucket: maintains tokens and last refill timestamp in a hash; caps at limit; sets fixed TTL for idle eviction.
  - Sliding window: maintains a sorted set of timestamps within a window; cleans up expired entries; sets TTL equal to window duration.
- Results include allowed flag, remaining capacity, and reset time.

Operational implications:
- Key naming conventions:
  - config:{client_key}
  - ratelimit:{client_key} (token bucket)
  - ratelimit:{client_key}:window (sliding window)
- TTLs:
  - Token bucket key TTL is fixed in the Lua script.
  - Sliding window key TTL equals the configured window duration.
- Atomicity:
  - Lua scripts ensure consistent reads/writes without race conditions.

**Section sources**
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)
- [sliding_window.lua:10-38](file://src/scripts/sliding_window.lua#L10-L38)

### Statistics Collection
- Asynchronous recording:
  - Increments requests and denied counters in stats:{client_key} hashes.
  - Applies a 1-hour TTL to auto-expire stale stats.
- Aggregation:
  - Uses SCAN with COUNT to iterate over stats:* keys non-blockingly.
  - Retrieves fields via HGETALL and parses into structured results.

Operational implications:
- SCAN pattern avoids blocking the server during large scans.
- Fire-and-forget recording reduces latency impact on hot paths.
- Ensure monitoring tools can query /stats or directly read stats:* keys.

**Section sources**
- [stats.rs:15-108](file://src/stats.rs#L15-L108)
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)

### API Endpoints and Error Handling
- /admin/config: validates inputs and persists client configuration.
- /evaluate: evaluates rate limit and returns headers.
- /health: verifies Redis connectivity and returns instance ID.
- /stats: returns aggregated stats.
- Errors are mapped to HTTP status codes including internal server errors and service unavailable when Redis pool fails.

Operational implications:
- Use /health for readiness/liveness probes.
- Treat SERVICE_UNAVAILABLE responses as signals to back off or route away from unhealthy instances.

**Section sources**
- [handlers.rs:13-87](file://src/handlers.rs#L13-L87)
- [config.rs:26-56](file://src/config.rs#L26-L56)

### Data Model and Keyspace
- Models define algorithm types, client configuration, evaluation parameters, results, and stats.
- Keyspaces used:
  - config:* — client configuration
  - ratelimit:* — token bucket state
  - ratelimit:*:window — sliding window state
  - stats:* — per-client counters

```mermaid
erDiagram
CLIENT_CONFIG {
string client_key PK
enum algorithm
int limit
int window_seconds
int refill_rate
}
RATELIMIT_TOKEN_BUCKET {
string key PK
float tokens
long last_refill_ts
}
RATELIMIT_SLIDING_WINDOW {
string key PK
score timestamp
}
STATS_CLIENT {
string key PK
int requests
int denied
}
CLIENT_CONFIG ||--o{ RATELIMIT_TOKEN_BUCKET : "drives"
CLIENT_CONFIG ||--o{ RATELIMIT_SLIDING_WINDOW : "drives"
CLIENT_CONFIG ||--o{ STATS_CLIENT : "tracked_by"
```

**Diagram sources**
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [stats.rs:15-108](file://src/stats.rs#L15-L108)

## Dependency Analysis
External dependencies relevant to Redis operations:
- redis crate with tokio-comp and connection-manager features
- deadpool-redis for connection pooling
- axum for HTTP routing and response handling
- tracing for observability

```mermaid
graph LR
Cargo["Cargo.toml"]
Main["main.rs"]
Config["config.rs"]
Handlers["handlers.rs"]
Rate["rate_limit.rs"]
Stats["stats.rs"]
ScriptsTB["scripts/token_bucket.lua"]
ScriptsSW["scripts/sliding_window.lua"]
Cargo --> Main
Main --> Config
Main --> Rate
Main --> Stats
Handlers --> Rate
Handlers --> Stats
Rate --> ScriptsTB
Rate --> ScriptsSW
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [main.rs:1-12](file://src/main.rs#L1-L12)
- [handlers.rs:1-12](file://src/handlers.rs#L1-L12)
- [rate_limit.rs:1-10](file://src/rate_limit.rs#L1-L10)
- [stats.rs:1-5](file://src/stats.rs#L1-L5)

**Section sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [main.rs:1-12](file://src/main.rs#L1-L12)

## Performance Considerations
- Connection pooling:
  - Ensure pool size matches expected concurrency to avoid contention.
  - Monitor pool acquisition latency and failure rates.
- Lua script efficiency:
  - Token bucket uses integer arithmetic and capped tokens to minimize CPU usage.
  - Sliding window periodically prunes old entries; keep window durations reasonable.
- Non-blocking scans:
  - Stats aggregation uses SCAN with COUNT to avoid blocking the server.
- TTL management:
  - Proper TTLs prevent memory growth from stale keys.
- Observability:
  - Enable Redis slowlog and monitor latency.
  - Track application-level metrics such as allowed vs denied requests.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and diagnostics:
- Redis connectivity failures:
  - Check REDIS_URL and network reachability.
  - Use /health to confirm PING success.
- Pool exhaustion:
  - Observe SERVICE_UNAVAILABLE responses and pool error logs.
  - Increase pool size or reduce concurrent load.
- High memory usage:
  - Inspect keyspace sizes for config:*, ratelimit:*, stats:*.
  - Verify TTLs are applied correctly.
- Slow queries:
  - Enable Redis slowlog and analyze top commands.
  - Review Lua script execution times and key patterns.
- Incorrect rate limiting behavior:
  - Validate client configuration and algorithm-specific parameters.
  - Confirm key names and TTLs match expectations.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

## Conclusion
The application implements robust, distributed rate limiting using Redis with atomic Lua scripts and a connection pool. Operational excellence depends on proper Redis configuration (cluster/sentinel), monitoring, backup/recovery, security hardening, and careful capacity planning. The provided sections outline best practices and actionable steps to deploy and maintain the system reliably.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Redis Cluster Setup for Horizontal Scaling
- Choose a deployment model:
  - Single-node for development/testing
  - Sentinel for HA with automatic failover
  - Cluster for sharding and horizontal scaling
- Configure REDIS_URL accordingly:
  - Single-node: redis://host:port
  - Sentinel: use sentinel-aware URL format supported by your driver
  - Cluster: use cluster-aware URL format supported by your driver
- Validate connectivity and topology:
  - Use /health to confirm basic connectivity
  - Run load tests across multiple instances to verify distribution

[No sources needed since this section provides general guidance]

### Replication Strategies for High Availability
- Master-replica replication:
  - Promote replicas to master upon failure
  - Ensure write amplification and lag are monitored
- Sentinel-managed failover:
  - Configure quorum and failover timeouts
  - Test failover scenarios regularly
- Cluster mode:
  - Distribute keys across slots
  - Monitor slot coverage and rebalancing

[No sources needed since this section provides general guidance]

### Failover Handling Procedures
- Pre-failover:
  - Ensure health checks detect degraded nodes
  - Route traffic away from failing instances
- During failover:
  - Expect transient errors; implement retries with backoff
  - Monitor pool acquisition failures
- Post-failover:
  - Rejoin failed nodes as replicas or new masters
  - Validate data consistency and key TTLs

[No sources needed since this section provides general guidance]

### Monitoring Approaches
- Memory usage tracking:
  - Monitor total memory, fragmentation ratio, and key space growth
  - Alert on thresholds for memory pressure
- Slow query analysis:
  - Enable slowlog and track top commands
  - Investigate Lua script performance and large scans
- Connection pool metrics:
  - Track pool size, active connections, wait times, and errors
  - Correlate with application latency and error rates

[No sources needed since this section provides general guidance]

### Backup and Recovery Procedures
- Persistence options:
  - RDB snapshots for point-in-time backups
  - AOF for durability with configurable fsync policies
- Backup strategy:
  - Schedule periodic RDB dumps
  - Retain AOF logs for incremental recovery
- Recovery process:
  - Stop writes if necessary
  - Restore latest RDB and replay AOF
  - Validate data integrity and restart services

[No sources needed since this section provides general guidance]

### Data Persistence Configuration (RDB/AOF)
- RDB:
  - Configure save intervals and compression
  - Store snapshots off-node for disaster recovery
- AOF:
  - Choose fsync policy (everysec recommended)
  - Periodically rewrite AOF to reduce size
- Mixed mode:
  - Combine RDB and AOF for balanced durability and performance

[No sources needed since this section provides general guidance]

### Capacity Planning Guidelines
- Estimate key count and size:
  - config:* (small)
  - ratelimit:* (moderate, depends on active clients)
  - stats:* (grows with unique clients; TTL helps)
- Throughput and latency targets:
  - Size Redis CPU/memory based on Lua script load and scan frequency
  - Plan pool size relative to application concurrency
- Growth projections:
  - Monitor memory and key counts over time
  - Scale horizontally (cluster) or vertically (larger instances) as needed

[No sources needed since this section provides general guidance]

### Security Considerations
- Authentication:
  - Enable Redis AUTH and secure credentials
  - Use TLS for encryption in transit where supported
- Network isolation:
  - Restrict access via firewall rules and VPC peering
  - Avoid exposing Redis to public networks
- Access control:
  - Apply ACLs to limit command exposure
  - Separate environments with distinct Redis instances or namespaces

[No sources needed since this section provides general guidance]

### Disaster Recovery Procedures
- Define RTO/RPO targets aligned with business needs
- Automate backups and restore drills
- Maintain runbooks for failover and recovery
- Validate recovery with smoke tests and data checks

[No sources needed since this section provides general guidance]

### Migration Strategies for Upgrades and Schema Changes
- Redis version upgrades:
  - Perform rolling upgrades with sentinel or cluster support
  - Test compatibility of Lua scripts and commands
- Schema changes:
  - Introduce backward-compatible migrations
  - Use feature flags to transition clients gradually
  - Clean up legacy keys after migration completes

[No sources needed since this section provides general guidance]

### Load Testing and Distributed Mode Validation
- Use the provided k6 script to simulate burst traffic and verify rate limiting behavior
- Support multiple instance URLs for distributed testing
- Validate health checks, rate limit headers, and stats recording

**Section sources**
- [load_test.js:1-143](file://load_test.js#L1-L143)