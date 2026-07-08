# Troubleshooting and FAQ

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [stats.rs](file://src/stats.rs)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [dashboard.html](file://src/dashboard.html)
- [load_test.js](file://load_test.js)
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
9. [Monitoring and Alerting Setup](#monitoring-and-alerting-setup)
10. [Debugging Workflows for Production Incidents](#debugging-workflows-for-production-incidents)
11. [Frequently Asked Questions](#frequently-asked-questions)
12. [Security, Access Control, and Audit Logging](#security-access-control-and-audit-logging)
13. [Conclusion](#conclusion)

## Introduction
This document provides comprehensive troubleshooting guidance and frequently asked questions for the rate limiter service. It focuses on diagnosing and resolving performance issues (high latency, memory leaks, Redis connection exhaustion), configuration errors (invalid client settings, algorithm mismatches, rate limit misconfigurations), Redis connectivity problems (network, authentication, cluster topology), monitoring and alerting setup, production debugging workflows, and security considerations including access control and audit logging.

## Project Structure
The project is a Rust-based HTTP service using Axum with Redis-backed distributed rate limiting. Key modules:
- main.rs: Application bootstrap, routing, graceful shutdown, and dependency wiring
- config.rs: Environment-driven configuration and error mapping
- handlers.rs: HTTP endpoints for configuration, evaluation, health, stats, and dashboard
- models.rs: Data structures for algorithms, client configs, and stats
- rate_limit.rs: Core rate limiting logic with Lua scripts executed atomically in Redis
- stats.rs: Fire-and-forget statistics recording and retrieval via SCAN
- scripts/*.lua: Atomic Lua implementations for token bucket and sliding window algorithms
- dashboard.html: Built-in web UI to visualize per-client stats
- load_test.js: k6 script for functional and performance validation
- Cargo.toml: Dependencies and build profile

```mermaid
graph TB
subgraph "Service"
A["main.rs"] --> B["handlers.rs"]
A --> C["rate_limit.rs"]
A --> D["stats.rs"]
A --> E["config.rs"]
B --> C
B --> D
C --> F["scripts/token_bucket.lua"]
C --> G["scripts/sliding_window.lua"]
B --> H["dashboard.html"]
end
subgraph "External"
I["Redis (via deadpool-redis)"]
end
C --> I
D --> I
B --> I
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- Configuration and Error Mapping: Loads environment variables for Redis URL, server address, and instance ID; maps application errors to HTTP responses.
- Rate Limiter: Stores and retrieves client configurations in Redis; evaluates requests using either Token Bucket or Sliding Window algorithms via atomic Lua scripts.
- Handlers: Expose endpoints for configuring clients, evaluating requests, health checks, stats retrieval, and serving the dashboard.
- Stats Collector: Records request counts and denial counts per client in Redis using fire-and-forget tasks; exposes aggregated stats via SCAN.
- Lua Scripts: Implement deterministic, atomic rate limiting logic in Redis to avoid race conditions.

Key responsibilities and interactions are wired in the application entrypoint and shared via Arc<AppState>.

**Section sources**
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Architecture Overview
The service uses a stateless HTTP layer backed by a shared Redis pool. Each request triggers:
- Client configuration lookup from Redis
- Algorithm-specific evaluation via Lua script
- Optional stats recording (fire-and-forget)
- Response headers indicating limits, remaining, and reset time

```mermaid
sequenceDiagram
participant Client as "Client"
participant App as "Axum Router"
participant Handler as "evaluate handler"
participant RL as "RateLimiter"
participant Redis as "Redis Pool"
participant Script as "Lua Script"
Client->>App : GET /evaluate?client_key=...
App->>Handler : invoke evaluate()
Handler->>RL : get_config(client_key)
RL->>Redis : GET config : {client_key}
Redis-->>RL : JSON config
Handler->>RL : evaluate(config)
RL->>Script : invoke token_bucket or sliding_window
Script->>Redis : atomic operations
Redis-->>Script : {allowed, remaining}
Script-->>RL : result
RL-->>Handler : RateLimitResult
Handler->>Stats : record(client_key, allowed)
Handler-->>Client : 200/429 + X-RateLimit-* headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

## Detailed Component Analysis

### Configuration and Error Handling
- Environment variables: REDIS_URL, SERVER_ADDR, INSTANCE_ID with sensible defaults.
- Error types include Redis, Pool, NotFound, Validation, Internal; mapped to appropriate HTTP status codes.

Common pitfalls:
- Missing or malformed REDIS_URL leads to connection failures.
- Invalid server address prevents binding.
- Misconfigured instance_id may complicate multi-instance observability.

Resolution strategies:
- Validate environment at startup and log values.
- Use explicit error messages returned by AppError mapping.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [config.rs:26-56](file://src/config.rs#L26-L56)

### Rate Limiting Logic
- Client configuration persistence and retrieval use Redis hashes under keys like config:{client_key}.
- Evaluation selects algorithm based on config.algorithm:
  - Token Bucket: uses refill_rate and limit; returns allowed, remaining, reset.
  - Sliding Window: uses window_seconds and limit; returns allowed, remaining, reset.
- Both algorithms execute atomic Lua scripts to ensure correctness under concurrency.

Validation rules enforced by the configure endpoint:
- limit must be > 0
- For token_bucket: refill_rate required and > 0
- For sliding_window: window_seconds required and > 0

**Section sources**
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Statistics Collection
- Record operation is fire-and-forget: spawns async task to increment counters in Redis and set TTL.
- Retrieval uses SCAN to iterate over stats:* keys and aggregate into ClientStats.

Potential issues:
- High volume of background tasks if many clients generate frequent updates.
- SCAN can be CPU-intensive on large datasets; tune COUNT parameter.

**Section sources**
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [stats.rs:61-108](file://src/stats.rs#L61-L108)

### Health Check and Dashboard
- Health endpoint performs a PING against Redis and returns instance_id.
- Dashboard polls /stats every 2 seconds and renders deny rates per client.

Operational tips:
- Use health endpoint for readiness/liveness probes.
- Monitor dashboard for spikes in deny rates.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

## Dependency Analysis
The service depends on:
- axum for HTTP routing and middleware
- tokio for async runtime
- redis and deadpool-redis for connection pooling and async execution
- serde/serde_json for serialization
- chrono for timestamps
- dotenvy for environment loading
- tracing/tracing-subscriber for structured logs
- thiserror for error handling

Build optimizations enable LTO and single codegen unit for release builds.

```mermaid
graph LR
Main["main.rs"] --> Axum["axum"]
Main --> Tokio["tokio"]
Main --> Config["config.rs"]
Main --> Handlers["handlers.rs"]
Main --> RL["rate_limit.rs"]
Main --> Stats["stats.rs"]
RL --> Redis["redis + deadpool-redis"]
Stats --> Redis
RL --> LuaTB["token_bucket.lua"]
RL --> LuaSW["sliding_window.lua"]
Handlers --> Dash["dashboard.html"]
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Performance Considerations
- Latency hotspots:
  - Redis round-trips dominate latency; ensure low-latency network paths and adequate Redis capacity.
  - Lua script execution is atomic but still incurs Redis overhead; keep keys small and avoid excessive data per key.
- Memory usage:
  - Token Bucket stores tokens and last_refill_ts per client; consider idle key eviction TTLs.
  - Sliding Window stores one sorted set member per request within the window; high QPS can grow memory quickly.
- Connection pool sizing:
  - Tune deadpool-redis pool size to match expected concurrency and Redis maxclients.
- Stats collection:
  - Fire-and-forget reduces request latency but can accumulate background tasks; monitor worker queue depth.
- Build optimizations:
  - Release profile enables LTO and reduced codegen units for better performance.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide

### High Latency
Symptoms:
- Elevated p95/p99 latencies on /evaluate
- Timeouts on health checks

Diagnostic steps:
- Verify Redis latency and throughput metrics; check for slow queries.
- Inspect pool utilization and wait times; confirm pool size matches load.
- Confirm Lua scripts are not performing heavy operations beyond necessary increments and scans.
- Check network path between service and Redis for packet loss or jitter.

Resolution strategies:
- Increase Redis resources or move to a lower-latency deployment.
- Adjust deadpool-redis pool size and timeouts.
- Reduce window sizes for sliding window to limit memory growth.
- Profile application threads and Redis command durations.

**Section sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:61-108](file://src/stats.rs#L61-L108)

### Memory Leaks
Symptoms:
- Gradual increase in process memory usage
- OOM events under sustained load

Diagnostic steps:
- Identify whether sliding window keys are growing unbounded due to long windows or high QPS.
- Check Redis key expiration behavior; verify TTLs are applied correctly.
- Review stats key TTLs and ensure they expire after intended retention.

Resolution strategies:
- Shorten sliding window duration or cap maximum entries per key.
- Ensure TTLs are set consistently in Lua scripts and stats recording.
- Periodically purge stale keys or migrate to a more memory-efficient structure.

**Section sources**
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

### Redis Connection Exhaustion
Symptoms:
- Errors indicating pool exhaustion or connection failures
- Health checks failing intermittently

Diagnostic steps:
- Compare active connections to Redis maxclients.
- Inspect pool configuration and leak indicators (connections not returned).
- Look for blocking operations that hold connections longer than necessary.

Resolution strategies:
- Increase deadpool-redis pool size and Redis maxclients.
- Ensure all async operations return connections promptly.
- Add circuit breakers or backoff for failed Redis calls.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

### Configuration Errors
Invalid client settings:
- limit must be greater than zero
- token_bucket requires refill_rate > 0
- sliding_window requires window_seconds > 0

Algorithm mismatches:
- Using token_bucket without refill_rate or sliding_window without window_seconds will fail validation.

Rate limit misconfigurations:
- Extremely high limits or very short windows can cause unexpected behavior or resource pressure.

Resolution strategies:
- Enforce validation at configuration time and provide clear error messages.
- Provide default safe values where applicable.
- Log configuration changes with instance_id for traceability.

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [models.rs:10-19](file://src/models.rs#L10-L19)

### Redis Connectivity Issues
Network problems:
- DNS resolution failures or unreachable hosts
- Firewall rules blocking ports

Authentication failures:
- Incorrect password or ACL permissions
- TLS misconfiguration when using secure URLs

Cluster topology issues:
- Mismatched cluster mode vs standalone configuration
- Routing errors or slot coverage problems

Diagnostic steps:
- Use health endpoint to validate connectivity.
- Test direct Redis CLI connectivity from the host.
- Inspect REDIS_URL format and features enabled.

Resolution strategies:
- Correct REDIS_URL and credentials.
- Align Redis deployment mode with client configuration.
- Ensure proper TLS and ACL policies.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

### Monitoring and Alerting Setup
Built-in capabilities:
- Health endpoint for liveness/readiness
- Stats endpoint for per-client request/deny counts
- Dashboard UI polling /stats every 2 seconds

Recommended additions:
- Export Prometheus metrics for latency percentiles, error rates, and Redis pool utilization.
- Configure alerts for:
  - Deny rate exceeding thresholds
  - Health check failures
  - Redis latency spikes
  - Pool exhaustion warnings

**Section sources**
- [handlers.rs:82-92](file://src/handlers.rs#L82-L92)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

### Debugging Workflows for Production Incidents
Log analysis:
- Enable structured logging via tracing-subscriber; correlate logs with instance_id.
- Filter logs by error types (Redis, Pool, Validation, Internal).

Metric investigation:
- Use /stats to identify clients with high deny rates.
- Cross-reference with load test results to validate expected behavior.

Performance profiling:
- Capture profiles during load tests using k6 and analyze p95/p99 latencies.
- Investigate Redis slow logs and key patterns.

Incident response checklist:
- Verify health endpoint
- Check recent configuration changes
- Inspect Redis connectivity and capacity
- Review deny rate trends and affected clients
- Roll back problematic configurations if needed

**Section sources**
- [main.rs:20-59](file://src/main.rs#L20-L59)
- [handlers.rs:71-87](file://src/handlers.rs#L71-L87)
- [load_test.js:1-143](file://load_test.js#L1-L143)

## Frequently Asked Questions

Q: How do I choose between token bucket and sliding window?
A:
- Token bucket is suitable for bursty traffic with smooth refill over time.
- Sliding window enforces strict limits within fixed windows and is useful for compliance or billing windows.

Q: What happens if I set an extremely high limit?
A:
- The service will allow more requests; ensure Redis capacity and memory can handle increased key growth, especially for sliding window.

Q: Why am I seeing 429 Too Many Requests?
A:
- The client has exceeded its configured limit. Check X-RateLimit-Remaining and X-RateLimit-Reset headers and adjust configuration accordingly.

Q: How does the service scale horizontally?
A:
- State is stored in Redis; multiple instances share the same configuration and counters. Ensure consistent Redis connectivity and identical configurations across instances.

Q: Can I change limits dynamically?
A:
- Yes, POST to /admin/config with updated parameters. Changes take effect on subsequent evaluations.

Q: How are stats collected and retained?
A:
- Stats are recorded asynchronously and expire after a fixed TTL. Use /stats to retrieve current aggregates.

Q: What should I do if the dashboard shows no data?
A:
- Ensure requests have been made and stats recording succeeded. Check Redis for stats:* keys and verify TTLs.

Q: How do I validate my setup before production?
A:
- Run the provided k6 load test to exercise both algorithms and verify health and stats endpoints.

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [stats.rs:61-108](file://src/stats.rs#L61-L108)
- [load_test.js:34-87](file://load_test.js#L34-L87)

## Security, Access Control, and Audit Logging
Current implementation:
- No built-in authentication or authorization for endpoints
- Structured logging available via tracing-subscriber

Recommendations:
- Add authentication middleware to protect /admin/config and other sensitive endpoints.
- Implement role-based access control for configuration changes.
- Enable audit logging for configuration updates and critical operations.
- Restrict dashboard access to internal networks or require authentication.
- Use TLS for Redis connections and enforce strong credentials.
- Apply least privilege principles for Redis ACLs.

Compliance considerations:
- Retain audit logs securely and define retention policies.
- Ensure logs do not contain sensitive data.
- Provide mechanisms for log export and review.

[No sources needed since this section provides general guidance]

## Conclusion
This guide consolidates diagnostic procedures, performance tuning advice, and operational best practices for the rate limiter service. By leveraging health checks, stats, and dashboards alongside robust logging and alerting, teams can proactively detect and resolve issues. Proper configuration validation, Redis capacity planning, and security hardening are essential for reliable, scalable operation.