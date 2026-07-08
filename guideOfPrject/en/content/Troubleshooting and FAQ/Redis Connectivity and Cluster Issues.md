# Redis Connectivity and Cluster Issues

<cite>
**Referenced Files in This Document**
- [Cargo.toml](file://Cargo.toml)
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [handlers.rs](file://src/handlers.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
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
This document provides comprehensive troubleshooting guidance for Redis connectivity and cluster-related problems as they relate to this application. It covers network connectivity (firewall, DNS, SSL/TLS), authentication and permissions, connection pooling behavior, timeouts and retries, circuit breaker patterns, data consistency and replication lag, and failover scenarios with recovery procedures. The content is grounded in the actual code paths used by the application to connect to Redis and execute rate limiting and statistics operations.

## Project Structure
The application is a Rust service using Axum, deadpool-redis for connection pooling, and the redis crate for commands and Lua script execution. Redis configuration is provided via an environment variable URL, and the pool is created at startup. Health checks exercise a PING command through the pooled connection. Rate limiting uses two Lua scripts executed atomically on Redis keys. Statistics are recorded asynchronously and read via SCAN.

```mermaid
graph TB
subgraph "Application"
A_main["main.rs<br/>App bootstrap"]
A_config["config.rs<br/>Config + error mapping"]
A_handlers["handlers.rs<br/>HTTP endpoints"]
A_rate["rate_limit.rs<br/>Rate limiter"]
A_stats["stats.rs<br/>Stats collector"]
end
subgraph "Redis Layer"
R_pool["deadpool-redis Pool"]
R_client["redis client"]
R_scripts["Lua scripts<br/>token_bucket.lua / sliding_window.lua"]
end
A_main --> A_config
A_main --> A_rate
A_main --> A_stats
A_handlers --> A_rate
A_handlers --> A_stats
A_rate --> R_pool
A_stats --> R_pool
R_pool --> R_client
R_client --> R_scripts
```

**Diagram sources**
- [main.rs:20-58](file://src/main.rs#L20-L58)
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [handlers.rs:42-86](file://src/handlers.rs#L42-L86)
- [rate_limit.rs:17-95](file://src/rate_limit.rs#L17-L95)
- [stats.rs:10-108](file://src/stats.rs#L10-L108)

**Section sources**
- [Cargo.toml:6-11](file://Cargo.toml#L6-L11)
- [main.rs:20-58](file://src/main.rs#L20-L58)
- [config.rs:12-24](file://src/config.rs#L12-L24)

## Core Components
- Configuration and error mapping:
  - Reads REDIS_URL from environment; defaults to local Redis if not set.
  - Maps Redis and pool errors into HTTP responses.
- Connection pool creation:
  - Uses deadpool-redis Config::from_url with Tokio runtime.
- Health check:
  - Executes PING over a pooled connection.
- Rate limiting:
  - Saves/loads client configs to Redis hashes.
  - Evaluates token bucket or sliding window algorithms via Lua scripts.
- Stats collection:
  - Asynchronously increments counters and sets TTLs.
  - Scans stats keys and aggregates results.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [main.rs:31-39](file://src/main.rs#L31-L39)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [rate_limit.rs:27-95](file://src/rate_limit.rs#L27-L95)
- [stats.rs:15-108](file://src/stats.rs#L15-L108)

## Architecture Overview
The application initializes a shared Redis connection pool and exposes HTTP endpoints that use it for configuration persistence, rate limit evaluation, and metrics recording. Health checks validate connectivity by sending PING.

```mermaid
sequenceDiagram
participant Client as "Client"
participant Axum as "Axum Router"
participant Handler as "handlers.rs"
participant Limiter as "rate_limit.rs"
participant Stats as "stats.rs"
participant Pool as "deadpool-redis Pool"
participant Redis as "Redis Server"
Client->>Axum : GET /health
Axum->>Handler : health_check()
Handler->>Pool : get()
Pool-->>Handler : conn
Handler->>Redis : PING
Redis-->>Handler : OK
Handler-->>Client : {status : "ok"}
Client->>Axum : GET /evaluate?client_key=...
Axum->>Handler : evaluate()
Handler->>Limiter : get_config(client_key)
Limiter->>Pool : get()
Pool-->>Limiter : conn
Limiter->>Redis : GET config : {client_key}
Redis-->>Limiter : JSON
Handler->>Limiter : evaluate(config)
Limiter->>Pool : get()
Pool-->>Limiter : conn
Limiter->>Redis : EVAL token_bucket.lua / sliding_window.lua
Redis-->>Limiter : {allowed, remaining, reset}
Handler->>Stats : record(client_key, allowed)
Stats->>Pool : get() (async)
Pool-->>Stats : conn
Stats->>Redis : HINCRBY stats : {client_key} ... EXPIRE
Handler-->>Client : 200/429 + headers
```

**Diagram sources**
- [handlers.rs:42-86](file://src/handlers.rs#L42-L86)
- [rate_limit.rs:40-95](file://src/rate_limit.rs#L40-L95)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [main.rs:31-39](file://src/main.rs#L31-L39)

## Detailed Component Analysis

### Configuration and Error Handling
- Environment-driven Redis URL:
  - If REDIS_URL is missing, defaults to a local instance.
- Error mapping:
  - Redis and pool errors map to specific HTTP status codes for easier diagnosis.

Operational implications:
- Misconfigured REDIS_URL leads to immediate pool creation failure or runtime connection failures.
- Pool errors surface as SERVICE_UNAVAILABLE, while Redis protocol errors become INTERNAL_SERVER_ERROR.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [config.rs:26-56](file://src/config.rs#L26-L56)

### Connection Pool Initialization
- Pool creation uses deadpool-redis Config::from_url with Tokio runtime.
- Any failure during pool creation aborts startup.

Operational implications:
- Invalid URLs, unreachable hosts, or TLS misconfiguration will prevent the service from starting.
- Ensure the URL scheme matches the target deployment (e.g., redis:// vs rediss://).

**Section sources**
- [main.rs:31-39](file://src/main.rs#L31-L39)
- [Cargo.toml:9-10](file://Cargo.toml#L9-L10)

### Health Check Endpoint
- Sends PING over a pooled connection to verify reachability.

Operational implications:
- Useful for liveness probes and quick connectivity validation.
- Failures indicate pool exhaustion, network issues, or server unavailability.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

### Rate Limiting Logic
- Persists client configuration under config:{client_key}.
- Evaluates either:
  - Token Bucket: atomic Lua script updates tokens and last refill timestamp.
  - Sliding Window: atomic Lua script maintains a sorted set within a time window.

Operational implications:
- Key naming conventions must be consistent across clients.
- Lua scripts rely on correct key existence and TTL behaviors.

**Section sources**
- [rate_limit.rs:27-95](file://src/rate_limit.rs#L27-L95)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Statistics Collection
- Fire-and-forget recording:
  - Increments requests/denied counters and sets a 1-hour TTL per client.
- Aggregation:
  - Uses SCAN to enumerate stats:* keys and HGETALL to read fields.

Operational implications:
- SCAN performance depends on dataset size and COUNT parameter.
- TTL ensures automatic cleanup but may cause transient gaps after restarts.

**Section sources**
- [stats.rs:15-108](file://src/stats.rs#L15-L108)

## Dependency Analysis
External dependencies relevant to Redis integration:
- redis crate: low-level client and Lua scripting support.
- deadpool-redis: async connection pool with configurable backends.
- tokio: async runtime required by the pool.

```mermaid
graph LR
App["Application Code"] --> DP["deadpool-redis"]
App --> RC["redis crate"]
DP --> RC
RC --> Tokio["tokio runtime"]
```

**Diagram sources**
- [Cargo.toml:6-11](file://Cargo.toml#L6-L11)

**Section sources**
- [Cargo.toml:6-11](file://Cargo.toml#L6-L11)

## Performance Considerations
- Lua scripts run atomically and minimize round-trips, improving throughput and correctness.
- SCAN-based stats aggregation should use appropriate COUNT values to balance memory and CPU usage.
- Fire-and-forget stats recording avoids blocking request paths but can lose data if the process terminates unexpectedly.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide

### Network Connectivity Issues
Symptoms:
- Startup fails when creating the pool.
- Health check returns errors.
- Requests intermittently fail with pool or Redis errors.

Checklist:
- Verify REDIS_URL format and host resolution:
  - Confirm hostname resolves correctly and port is open.
  - For IPv6 or custom ports, ensure the URL reflects the target endpoint.
- Firewall rules:
  - Ensure egress from the application host to the Redis host/port is allowed.
  - Validate any intermediate proxies or load balancers forward traffic correctly.
- DNS resolution:
  - Test DNS resolution from the application host.
  - Use short-lived caches or static entries if DNS flapping occurs.
- SSL/TLS:
  - If connecting to a TLS-enabled Redis, ensure the URL scheme indicates secure mode and that certificates are trusted by the OS/runtime.
  - Validate certificate validity and chain.

Diagnostic commands:
- From the application host:
  - ping <redis-host>
  - telnet <redis-host> <port> or nc -zv <redis-host> <port>
  - curl http://localhost:<app-port>/health (to test app-side connectivity)

Log analysis techniques:
- Look for pool creation failures and connection refused messages at startup.
- Monitor for repeated “failed to get Redis connection” warnings in stats recording.
- Correlate spikes in 5xx responses with pool exhaustion or network blips.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [main.rs:31-39](file://src/main.rs#L31-L39)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [stats.rs:49-57](file://src/stats.rs#L49-L57)

### Authentication Failures and Permission Issues
Symptoms:
- Immediate authentication errors on first command.
- Intermittent permission denied errors.

Checklist:
- Credentials:
  - Ensure REDIS_URL includes correct username/password if required by the server.
  - Validate credentials against the Redis server configuration.
- ACLs and permissions:
  - Confirm the user has access to keys used by the app (config:*, ratelimit:*, stats:*).
  - Ensure no ACL changes block HINCRBY, ZADD, SCAN, or other commands used by the app.
- Database selection:
  - If using non-default DB numbers, include them in the URL.

Diagnostics:
- Execute AUTH and ACL WHOAMI from the same host/network where the app runs.
- Run SET/GET/HINCRBY/ZADD/SCAN on the exact keys used by the app.

Recovery:
- Rotate credentials safely and update REDIS_URL without downtime by rolling deployments.
- Temporarily grant broader permissions for testing, then tighten ACLs.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [stats.rs:25-44](file://src/stats.rs#L25-L44)

### Connection Pool Exhaustion and Timeouts
Symptoms:
- Increased latency or timeouts on requests.
- Errors indicating pool cannot provide connections.

Checklist:
- Pool sizing:
  - Ensure the pool max size accommodates concurrent request volume.
  - Tune idle timeout and min size based on workload characteristics.
- Command latency:
  - Investigate slow Redis instances or heavy Lua scripts.
- Backpressure:
  - Add retry with exponential backoff for transient errors.
  - Implement circuit breaker logic to fail fast when Redis is down.

Diagnostics:
- Observe pool utilization metrics (if instrumented).
- Profile request latency distribution and correlate with Redis latency.

Recovery:
- Scale out application instances and adjust pool sizes accordingly.
- Reduce burstiness or add client-side queuing.

Note: The current code does not implement explicit retry or circuit breaker logic; consider adding these around critical Redis calls.

**Section sources**
- [main.rs:31-39](file://src/main.rs#L31-L39)
- [handlers.rs:42-86](file://src/handlers.rs#L42-L86)
- [rate_limit.rs:54-95](file://src/rate_limit.rs#L54-L95)

### Timeout Configurations and Retry Policies
Current state:
- No explicit timeout configuration is present in the application code.
- No built-in retry policy is implemented.

Recommendations:
- Configure connection and command timeouts in the pool/client settings.
- Wrap critical operations with retry logic using exponential backoff and jitter.
- Add circuit breaker thresholds to avoid cascading failures.

Implementation pointers:
- Apply retries around save_config, get_config, evaluate, and stats recording.
- Use distinct timeouts for reads vs writes.

**Section sources**
- [rate_limit.rs:27-95](file://src/rate_limit.rs#L27-L95)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

### Circuit Breaker Patterns
Purpose:
- Prevent overload and reduce tail latency when Redis is degraded.

Guidance:
- Track recent error rates and latencies.
- Open the circuit after exceeding thresholds; half-open to probe recovery.
- Return graceful degradation (e.g., deny or cache fallback) when the circuit is open.

Integration points:
- Around evaluate and stats recording to protect hot paths.

[No sources needed since this section provides general guidance]

### Data Consistency, Replication Lag, and Failover Scenarios
Observations:
- The app uses single-node semantics; there is no explicit handling for Redis Cluster or Sentinel routing.
- Keys are written and read synchronously within request flows, except stats which are fire-and-forget.

Consistency considerations:
- In a replicated setup, reads may see stale data due to replication lag.
- During failover, brief unavailability is expected; resilience requires retries and circuit breaking.

Cluster topology notes:
- If deploying behind Redis Cluster or Sentinel, ensure the URL and client features match the topology.
- For multi-master setups, confirm key hashing and slot assignments align with your design.

Recovery procedures:
- On failover, expect transient errors; retries with backoff help recover.
- Validate key presence post-failover and reinitialize if necessary.

**Section sources**
- [rate_limit.rs:27-95](file://src/rate_limit.rs#L27-L95)
- [stats.rs:15-108](file://src/stats.rs#L15-L108)

### Diagnostic Commands and Log Analysis Techniques
Useful commands:
- Connectivity:
  - PING to verify reachability.
  - INFO server and INFO replication to inspect server state and replica lag.
- Key inspection:
  - EXISTS config:{client_key}, GET config:{client_key}
  - TYPE ratelimit:{client_key}, HGETALL ratelimit:{client_key}
  - ZCARD ratelimit:{client_key}:window
  - SCAN 0 MATCH stats:* COUNT 100
  - HGETALL stats:{client_key}
- Performance:
  - SLOWLOG GET to identify slow commands.
  - LATENCY DOCTOR for latency spikes.

Log analysis:
- Filter for “Redis error”, “Pool error”, and “failed to get Redis connection”.
- Correlate error bursts with deployment events or infrastructure incidents.
- Track health check success/failure rates over time.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [stats.rs:67-108](file://src/stats.rs#L67-L108)

## Conclusion
This application relies on a single Redis instance via a pooled connection, executing rate limiting through Lua scripts and collecting stats asynchronously. Most operational issues stem from network connectivity, authentication/ACLs, and pool capacity. To improve resilience, introduce explicit timeouts, retries with backoff, and circuit breaker patterns. When scaling to Redis Cluster or Sentinel, ensure the URL and client features match the topology and account for replication lag and failover behavior.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Key Naming Conventions Used by the Application
- config:{client_key} — stores client rate limit configuration.
- ratelimit:{client_key} — token bucket state.
- ratelimit:{client_key}:window — sliding window state.
- stats:{client_key} — aggregated request/denied counters.

**Section sources**
- [rate_limit.rs:27-95](file://src/rate_limit.rs#L27-L95)
- [stats.rs:15-108](file://src/stats.rs#L15-L108)