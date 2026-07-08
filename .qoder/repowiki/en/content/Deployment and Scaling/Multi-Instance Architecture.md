# Multi-Instance Architecture

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [handlers.rs](file://src/handlers.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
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
9. [Conclusion](#conclusion)
10. [Appendices](#appendices)

## Introduction
This document explains how to deploy multiple instances of the rate limiting service for horizontal scaling. The service is designed to be stateless at the application layer and uses a shared Redis backend to maintain consistent rate limit state across all instances. It covers load balancing strategies using reverse proxies (Nginx, HAProxy), instance discovery via health checks (/health), session affinity considerations, request routing strategies, capacity planning guidelines, multi-instance configuration examples, and monitoring approaches for distributed deployments.

## Project Structure
The project is an Axum-based HTTP service with:
- Stateless web handlers exposing REST endpoints
- A shared Redis-backed rate limiter using Lua scripts for atomic operations
- Stats collection persisted to Redis
- Configuration loaded from environment variables
- Health check endpoint for readiness/liveness probing
- Dashboard and load test utilities

```mermaid
graph TB
Client["Client"] --> LB["Reverse Proxy<br/>Nginx/HAProxy"]
LB --> InstA["Instance A<br/>:8080"]
LB --> InstB["Instance B<br/>:8081"]
InstA --> Redis["Shared Redis"]
InstB --> Redis
InstA -.-> Dash["Dashboard /stats"]
InstB -.-> Dash
```

**Diagram sources**
- [main.rs:41-58](file://src/main.rs#L41-L58)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [rate_limit.rs:17-25](file://src/rate_limit.rs#L17-L25)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- Stateless HTTP server: Axum router exposes endpoints including /evaluate, /admin/config, /health, /stats, /dashboard.
- Shared state: All mutable state (rate limits, client configs, stats) is stored in Redis; application processes hold no in-process persistent state.
- Rate limiting algorithms: Token bucket and sliding window implemented as Redis Lua scripts executed atomically.
- Health check: /health verifies Redis connectivity and returns instance identity.
- Stats: Fire-and-forget counters recorded in Redis; aggregated via SCAN.

Key design implications for horizontal scaling:
- Multiple identical instances can run behind a load balancer without coordination.
- Consistency is guaranteed by Redis-backed atomic Lua scripts.
- Instance identity is exposed via /health for discovery and orchestration.

**Section sources**
- [main.rs:41-58](file://src/main.rs#L41-L58)
- [handlers.rs:13-69](file://src/handlers.rs#L13-L69)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

## Architecture Overview
The system follows a classic stateless microservice pattern backed by a centralized data store.

```mermaid
sequenceDiagram
participant C as "Client"
participant LB as "Load Balancer"
participant S as "Rate Limiter Service"
participant R as "Redis"
C->>LB : GET /evaluate?client_key=...
LB->>S : Route to any healthy instance
S->>R : Execute Lua script (atomic)
R-->>S : {allowed, remaining, reset}
S-->>LB : Response + headers
LB-->>C : Final response
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Stateless Design and Shared State
- Application state is minimal and transient:
  - In-memory references to shared Redis pool and stats collector.
  - Instance ID used for observability and discovery.
- All durable state resides in Redis:
  - Client configurations under keys like config:{client_key}.
  - Rate limit state under ratelimit:{client_key} or ratelimit:{client_key}:window.
  - Aggregated stats under stats:{client_key}.

Implications:
- Any number of instances can share the same Redis cluster.
- No sticky sessions required for correctness.
- Failover is straightforward: restart or replace instances without data loss.

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)

### Health Check and Instance Discovery
- /health performs a PING against Redis and returns status plus instance_id.
- Useful for:
  - Liveness probes (container orchestrators).
  - Readiness checks (ensure Redis connectivity).
  - Service registry entries (e.g., Consul, etcd, Kubernetes Endpoints).

Discovery patterns:
- Static list of instances configured in the load balancer.
- Dynamic registration via service mesh or registry that scrapes /health.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [main.rs:44-47](file://src/main.rs#L44-L47)

### Load Balancing Strategies
Recommended strategies:
- Round-robin or least-connections across healthy instances.
- Prefer weighted distribution if instances differ in capacity.
- Use health checks to remove unhealthy nodes automatically.

Nginx example concepts:
- Upstream block with multiple servers and health checks.
- Keepalive connections to reduce overhead.
- Optional per-client hashing only if you need deterministic routing (not required for correctness).

HAProxy example concepts:
- Backend with multiple servers and option httpchk.
- stick-tables for connection tracking if needed.
- Retry on errors and failover behavior.

Session Affinity Considerations:
- Not required for rate limiting correctness because state is in Redis.
- May be considered only for debugging or local development convenience.

Request Routing Strategies:
- Simple round-robin is sufficient.
- If you must route by tenant or key, use consistent hashing at the proxy layer while ensuring Redis keys are stable.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [main.rs:41-58](file://src/main.rs#L41-L58)

### Capacity Planning Guidelines
Estimate based on:
- Request throughput per instance (CPU-bound due to async I/O and Lua execution).
- Redis latency and throughput (Lua scripts are single-key operations).
- Network bandwidth between instances and Redis.

Guidelines:
- Start with one instance per CPU core and measure p95 latency.
- Scale out horizontally until target latency and error rates are met.
- Monitor Redis memory usage and eviction policies; ensure adequate TTLs and key sizes.
- Size Redis cluster for peak QPS and memory footprint of active clients.

[No sources needed since this section provides general guidance]

### Monitoring Approaches for Distributed Deployments
- Centralized metrics:
  - Expose Prometheus-compatible metrics (optional enhancement) or scrape /stats periodically.
  - Aggregate logs from all instances into a central log store.
- Health and readiness:
  - Use /health for liveness/readiness probes.
- Observability:
  - Include instance_id in logs and traces for correlation.
- Dashboard:
  - Built-in dashboard reads /stats and displays per-client request/denied counts.

**Section sources**
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)

### Multi-Instance Configuration Examples
Environment variables per instance:
- REDIS_URL: Shared Redis URL (same across instances).
- SERVER_ADDR: Unique bind address/port per instance (e.g., 0.0.0.0:8080, 0.0.0.0:8081).
- INSTANCE_ID: Unique identifier per process (e.g., instance-1, instance-2).

Example deployment patterns:
- Docker Compose:
  - Define multiple service replicas with different ports and shared Redis.
- Kubernetes:
  - Deployment with replicas > 1.
  - Service to expose a stable endpoint.
  - Probes using /health.
  - HorizontalPodAutoscaler targeting CPU or custom metrics.

Load testing across instances:
- The provided k6 script supports multiple BASE_URLS and validates health and responses across instances.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [main.rs:24-39](file://src/main.rs#L24-L39)
- [load_test.js:23-58](file://load_test.js#L23-L58)

## Dependency Analysis
High-level dependencies:
- HTTP framework: Axum
- Async runtime: Tokio
- Redis client and pooling: redis, deadpool-redis
- Serialization: serde, serde_json
- Time: chrono
- Logging/tracing: tracing, tracing-subscriber
- Error handling: thiserror

```mermaid
graph LR
Main["main.rs"] --> Handlers["handlers.rs"]
Main --> Config["config.rs"]
Main --> RateLimit["rate_limit.rs"]
Main --> Stats["stats.rs"]
RateLimit --> ScriptsTB["scripts/token_bucket.lua"]
RateLimit --> ScriptsSW["scripts/sliding_window.lua"]
Handlers --> Models["models.rs"]
Stats --> Models
```

**Diagram sources**
- [main.rs:1-12](file://src/main.rs#L1-L12)
- [handlers.rs:1-12](file://src/handlers.rs#L1-L12)
- [rate_limit.rs:1-10](file://src/rate_limit.rs#L1-L10)
- [stats.rs:1-8](file://src/stats.rs#L1-L8)
- [models.rs:1-8](file://src/models.rs#L1-L8)

**Section sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

## Performance Considerations
- Atomicity: Lua scripts execute atomically in Redis, avoiding race conditions across instances.
- Key locality: Each client’s state is isolated by key, minimizing lock contention.
- Connection pooling: deadpool-redis reduces connection overhead.
- Fire-and-forget stats: Non-blocking recording avoids impacting latency.
- TTL management: Keys have appropriate TTLs to prevent unbounded growth.

Optimization tips:
- Tune Redis maxmemory and eviction policy.
- Co-locate instances close to Redis to minimize network latency.
- Use keepalive in reverse proxies to reduce TCP handshake costs.
- Monitor Redis slowlog and adjust Lua script parameters if needed.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and resolutions:
- Redis connectivity failures:
  - Symptoms: /health fails, 503 responses.
  - Actions: Verify REDIS_URL, network ACLs, Redis availability.
- Misconfigured client settings:
  - Symptoms: Validation errors when configuring clients.
  - Actions: Ensure algorithm-specific fields are present and positive.
- High latency:
  - Symptoms: Elevated p95/p99 latencies.
  - Actions: Check Redis performance, scale out instances, review Lua script parameters.
- Missing stats:
  - Symptoms: /stats shows incomplete data.
  - Actions: Confirm fire-and-forget recording is not blocked; verify SCAN pagination.

Operational checks:
- Validate /health returns ok and instance_id.
- Inspect /stats for recent activity.
- Review logs for AppError variants and warnings.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

## Conclusion
The rate limiter is inherently stateless at the application layer and leverages a shared Redis backend to provide strong consistency across multiple instances. This design enables simple horizontal scaling behind a reverse proxy with round-robin or least-connections routing. Health checks facilitate robust discovery and orchestration. With proper capacity planning and monitoring, the system scales predictably and remains resilient to instance failures.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### API Endpoints Summary
- POST /admin/config: Configure client rate limits.
- GET /evaluate?client_key=: Evaluate whether a request is allowed.
- GET /health: Health check returning status and instance_id.
- GET /stats: Aggregated stats per client.
- GET /dashboard: HTML dashboard reading /stats.

Headers returned by /evaluate:
- X-RateLimit-Limit
- X-RateLimit-Remaining
- X-RateLimit-Reset

Status codes:
- 200 OK when allowed
- 429 Too Many Requests when denied

**Section sources**
- [handlers.rs:13-69](file://src/handlers.rs#L13-L69)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [handlers.rs:89-91](file://src/handlers.rs#L89-L91)

### Data Model Overview
- AlgorithmType: token_bucket, sliding_window
- ClientConfig: client_key, algorithm, limit, optional window_seconds/refill_rate
- EvaluateParams: client_key
- RateLimitResult: allowed, remaining, reset
- ClientStats: client_key, requests, denied

**Section sources**
- [models.rs:1-39](file://src/models.rs#L1-L39)

### Lua Script Behavior
- Token Bucket:
  - Maintains tokens and last refill timestamp.
  - Refills proportionally to elapsed time.
  - Caps tokens at limit.
- Sliding Window:
  - Uses sorted set with timestamps as scores.
  - Removes expired entries and counts within window.
  - Adds new entry if under limit.

**Section sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Load Testing Across Instances
- The k6 script supports multiple instances via BASE_URLS.
- Validates health and evaluates responses across instances.
- Confirms rate limiting behavior and stats capture.

**Section sources**
- [load_test.js:23-58](file://load_test.js#L23-L58)
- [load_test.js:89-107](file://load_test.js#L89-L107)
- [load_test.js:109-142](file://load_test.js#L109-L142)