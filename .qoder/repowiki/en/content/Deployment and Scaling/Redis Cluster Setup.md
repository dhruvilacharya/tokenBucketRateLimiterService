# Redis Cluster Setup

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
- [handlers.rs](file://src/handlers.rs)
- [Cargo.toml](file://Cargo.toml)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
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
This document provides a comprehensive guide to setting up and operating a high-availability Redis cluster for the application in this repository. It covers:
- Redis cluster topologies (master-slave replication, sharding)
- Connection pool configuration and failover handling
- Redis Sentinel setup for automatic failover and health monitoring
- Data persistence strategies, backup procedures, and disaster recovery
- Performance tuning guidelines and troubleshooting common issues

The application uses a single Redis endpoint via environment configuration and a connection pool. The guidance below explains how to evolve that setup to a resilient, distributed Redis cluster while preserving the existing client behavior.

## Project Structure
The application is an Axum-based service with rate limiting implemented using Redis-backed Lua scripts. Key integration points:
- Configuration reads a single Redis URL from the environment
- A deadpool-redis pool is created at startup and shared across components
- Rate limiting logic executes Lua scripts atomically on Redis
- Health checks perform a simple PING against Redis

```mermaid
graph TB
subgraph "Application"
A_main["main.rs<br/>Startup, pool creation"]
A_config["config.rs<br/>REDIS_URL env"]
A_handlers["handlers.rs<br/>HTTP endpoints"]
A_rate["rate_limit.rs<br/>Lua scripts execution"]
A_stats["stats.rs<br/>Stats recording and SCAN"]
end
subgraph "Redis Layer"
R_pool["deadpool-redis Pool"]
R_endpoint["Single Redis Endpoint<br/>(Cluster or Sentinel)"]
end
A_main --> A_config
A_main --> R_pool
A_handlers --> A_rate
A_handlers --> A_stats
A_rate --> R_pool
A_stats --> R_pool
R_pool --> R_endpoint
```

**Diagram sources**
- [main.rs:20-59](file://src/main.rs#L20-L59)
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [handlers.rs:42-86](file://src/handlers.rs#L42-L86)
- [rate_limit.rs:17-68](file://src/rate_limit.rs#L17-L68)
- [stats.rs:10-108](file://src/stats.rs#L10-L108)

**Section sources**
- [main.rs:20-59](file://src/main.rs#L20-L59)
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [handlers.rs:42-86](file://src/handlers.rs#L42-L86)
- [rate_limit.rs:17-68](file://src/rate_limit.rs#L17-L68)
- [stats.rs:10-108](file://src/stats.rs#L10-L108)

## Core Components
- Configuration: Reads REDIS_URL from environment; defaults to a local single-node endpoint.
- Application state: Holds a shared deadpool-redis Pool used by both rate limiter and stats collector.
- Rate limiter: Executes Lua scripts for token bucket and sliding window algorithms.
- Stats collector: Records counters asynchronously and scans keys for reporting.
- Health check: Performs a PING to validate connectivity.

Key implementation references:
- Environment-driven Redis URL and error mapping
- Pool creation and sharing
- Lua script invocation and key patterns
- Asynchronous stats recording and SCAN usage

**Section sources**
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [main.rs:30-39](file://src/main.rs#L30-L39)
- [rate_limit.rs:17-68](file://src/rate_limit.rs#L17-L68)
- [stats.rs:10-108](file://src/stats.rs#L10-L108)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

## Architecture Overview
At runtime, the application connects to a single logical Redis endpoint provided by the environment. That endpoint can be backed by:
- A standalone Redis instance
- A Redis Cluster (sharded across multiple nodes)
- A Redis Sentinel-managed master-replica topology

The client code does not change between these options because it uses a single URL and a connection pool. Failover and routing are handled by the underlying Redis layer (cluster or sentinel).

```mermaid
sequenceDiagram
participant Client as "Axum App"
participant Pool as "deadpool-redis Pool"
participant Redis as "Redis Endpoint"
Client->>Pool : Acquire connection
Pool-->>Client : Connection handle
Client->>Redis : Execute Lua / HINCRBY / SCAN / PING
Redis-->>Client : Result
Client-->>Pool : Return connection
```

**Diagram sources**
- [main.rs:30-39](file://src/main.rs#L30-L39)
- [rate_limit.rs:54-68](file://src/rate_limit.rs#L54-L68)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

## Detailed Component Analysis

### Redis Topology Options
- Standalone Redis: Simplest option; suitable for development or low-throughput workloads.
- Master-Replica with Sentinel: Provides automatic failover to a replica if the master fails. Clients connect to the sentinel-managed virtual IP or hostname.
- Redis Cluster: Provides horizontal scaling via sharding across multiple masters with replicas. Clients connect to any node; the server redirects requests to the correct shard.

Operational implications for this app:
- All operations are key-addressed and atomic (Lua scripts), which are compatible with both Sentinel and Cluster.
- SCAN and hash operations used by stats are supported in both topologies.
- No multi-key transactions are used, so cross-shard consistency concerns do not apply.

[No sources needed since this section provides conceptual guidance]

### Connection Pool Configuration and Failover Handling
- The application creates a deadpool-redis pool from a single URL.
- For Sentinel: Point REDIS_URL to the sentinel endpoint; the driver resolves the current master automatically.
- For Cluster: Point REDIS_URL to any cluster node; the driver handles redirection and slot mapping.
- Failover behavior:
  - Sentinel: On master failure, sentinel promotes a replica; clients reconnect through sentinel without code changes.
  - Cluster: On node failure, slots are remapped; the driver retries and routes to the new owner.

Configuration reference:
- REDIS_URL environment variable consumed by the application
- Pool creation using deadpool-redis

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [main.rs:30-39](file://src/main.rs#L30-L39)

### Redis Sentinel Setup for Automatic Failover
Recommended steps:
- Deploy one master and two or more replicas.
- Configure Sentinel instances to monitor the master and define quorum and failover parameters.
- Expose a sentinel endpoint (hostname or VIP) and set REDIS_URL to point to it.
- Validate failover by stopping the master and confirming the application continues to operate.

Health verification:
- Use the application’s /health endpoint to verify connectivity after failover.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

### Monitoring Cluster Health
- Application-level:
  - /health performs a PING to Redis and returns status and instance_id.
- Operational-level:
  - Monitor Sentinel events and logs for failovers.
  - Monitor Redis metrics (latency, throughput, memory, connected clients).
  - Track application metrics such as request latency and error rates.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

### Data Persistence Strategies
- Append-only file (AOF): Strong durability; consider fsync policies based on acceptable data loss tolerance.
- Snapshotting (RDB): Periodic snapshots for fast restarts and backups; tune frequency to balance performance and recovery time.
- Hybrid approach: Enable both AOF and RDB for robustness.

Recommendations:
- Prefer AOF with everysec fsync for balanced durability and performance.
- Keep RDB snapshots for quick restores and offsite backups.

[No sources needed since this section provides general guidance]

### Backup Procedures
- Regularly copy RDB files and AOF files to secure offsite storage.
- Automate backups with retention policies and integrity checks.
- Test restore procedures periodically to ensure recoverability.

[No sources needed since this section provides general guidance]

### Disaster Recovery Plans
- Define RTO/RPO targets aligned with business needs.
- Maintain runbooks for:
  - Node failures (automatic failover with Sentinel/Cluster)
  - Data corruption recovery from last known good snapshot
  - Full cluster rebuild from backups
- Practice drills regularly.

[No sources needed since this section provides general guidance]

### Performance Tuning Guidelines
- Network and I/O:
  - Place Redis close to application servers to minimize latency.
  - Tune OS network buffers and TCP keepalive settings.
- Memory:
  - Set appropriate maxmemory and eviction policy (e.g., volatile-lru/allkeys-lru) depending on workload.
- Persistence:
  - Adjust AOF fsync and RDB save intervals to meet performance goals.
- Keys and TTLs:
  - Ensure TTLs are reasonable to avoid large datasets and hot keys.
- Connection pooling:
  - Size the pool according to concurrency and Redis capacity.
  - Monitor pool utilization and adjust timeouts.

[No sources needed since this section provides general guidance]

### Troubleshooting Common Cluster Issues
- Connectivity errors:
  - Verify REDIS_URL and DNS resolution.
  - Check firewall rules and TLS if enabled.
- High latency:
  - Inspect Redis slowlog and server metrics.
  - Review Lua script complexity and key sizes.
- Hot keys:
  - Identify frequently accessed keys and consider partitioning or caching strategies.
- Memory pressure:
  - Monitor memory usage and eviction; adjust maxmemory and TTLs.
- Failover anomalies:
  - Review Sentinel logs and quorum configuration.
  - Confirm client reconnection behavior and retry policies.

[No sources needed since this section provides general guidance]

## Dependency Analysis
The application depends on:
- axum for HTTP serving
- tokio for async runtime
- redis crate with tokio-comp and connection-manager features
- deadpool-redis for connection pooling
- serde/serde_json for serialization
- tracing/tracing-subscriber for logging
- dotenvy for environment loading
- chrono for timestamps used in Lua scripts

```mermaid
graph LR
Cargo["Cargo.toml"]
Main["main.rs"]
Config["config.rs"]
Handlers["handlers.rs"]
Rate["rate_limit.rs"]
Stats["stats.rs"]
LuaTB["token_bucket.lua"]
LuaSW["sliding_window.lua"]
Cargo --> Main
Main --> Config
Main --> Rate
Main --> Stats
Handlers --> Rate
Handlers --> Stats
Rate --> LuaTB
Rate --> LuaSW
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [main.rs:1-18](file://src/main.rs#L1-L18)
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [handlers.rs:1-12](file://src/handlers.rs#L1-L12)
- [rate_limit.rs:1-25](file://src/rate_limit.rs#L1-L25)
- [stats.rs:1-13](file://src/stats.rs#L1-L13)
- [token_bucket.lua:1-8](file://src/scripts/token_bucket.lua#L1-L8)
- [sliding_window.lua:1-8](file://src/scripts/sliding_window.lua#L1-L8)

**Section sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [main.rs:1-18](file://src/main.rs#L1-L18)
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [handlers.rs:1-12](file://src/handlers.rs#L1-L12)
- [rate_limit.rs:1-25](file://src/rate_limit.rs#L1-L25)
- [stats.rs:1-13](file://src/stats.rs#L1-L13)
- [token_bucket.lua:1-8](file://src/scripts/token_bucket.lua#L1-L8)
- [sliding_window.lua:1-8](file://src/scripts/sliding_window.lua#L1-L8)

## Performance Considerations
- Use a dedicated Redis cluster sized for peak load and headroom.
- Prefer AOF with everysec fsync for durability with acceptable overhead.
- Keep Lua scripts small and efficient; they execute atomically and block other commands.
- Avoid scanning large key spaces during peak hours; schedule heavy scans off-peak or use incremental approaches.
- Monitor pool saturation and adjust pool size and timeouts.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
- Health check:
  - Call /health to confirm Redis connectivity and get instance_id.
- Error responses:
  - Redis and pool errors are mapped to HTTP status codes for visibility.
- Logging:
  - Use tracing to capture operational context around Redis calls.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:44-56](file://src/config.rs#L44-L56)
- [main.rs:22-29](file://src/main.rs#L22-L29)

## Conclusion
By configuring REDIS_URL to point to either a Sentinel-managed endpoint or a Redis Cluster node, the application gains high availability and scalability without code changes. Combine proper persistence, backups, and monitoring to achieve robust operation. Tune performance and troubleshoot proactively using the application’s health endpoint and operational metrics.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Appendix A: Key Patterns Used in the Application
- Atomic rate limiting via Lua scripts
- Hash-based counters with expiration
- Non-blocking statistics collection using SCAN
- Health verification via PING

References:
- Token bucket script
- Sliding window script
- Stats recording and retrieval
- Health check

**Section sources**
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)
- [sliding_window.lua:10-39](file://src/scripts/sliding_window.lua#L10-L39)
- [stats.rs:16-108](file://src/stats.rs#L16-L108)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)