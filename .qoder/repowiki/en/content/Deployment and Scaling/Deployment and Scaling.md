# Deployment and Scaling

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [handlers.rs](file://src/handlers.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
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
This document provides deployment and scaling guidance for the rate limiting service. It covers single-instance deployments, multi-instance architecture with horizontal scaling, Redis cluster setup for high availability and data distribution, containerization best practices, Kubernetes deployment patterns, environment-specific configuration, resource requirements, profiling and tuning, disaster recovery, backup strategies, monitoring, and scaling guidelines based on throughput and latency targets.

The service is a Rust application built with Axum and Tokio, using Redis (with Lua scripts) as the shared state backend for distributed rate limiting and statistics collection.

## Project Structure
At runtime, the service exposes HTTP endpoints to configure clients, evaluate rate limits, return health and stats, and serve a dashboard. Shared state and algorithm logic are implemented via Redis Lua scripts for atomicity across instances.

```mermaid
graph TB
subgraph "Service Process"
A["main.rs<br/>App bootstrap"] --> B["handlers.rs<br/>HTTP routes"]
A --> C["rate_limit.rs<br/>RateLimiter"]
A --> D["stats.rs<br/>StatsCollector"]
A --> E["config.rs<br/>AppConfig"]
C --> F["scripts/token_bucket.lua"]
C --> G["scripts/sliding_window.lua"]
D --> H["Redis Pool"]
C --> H
B --> C
B --> D
end
I["Redis Cluster/Node"] --- H
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- Application bootstrap and routing: Initializes tracing, loads configuration, creates a Redis connection pool, constructs shared state, registers routes, binds TCP listener, and handles graceful shutdown.
- Configuration: Reads environment variables for Redis URL, server address, and instance ID; maps errors to HTTP responses.
- Rate limiter: Executes Lua scripts atomically against Redis for token bucket and sliding window algorithms; persists client configs and evaluates requests.
- Stats collector: Records request/denied counts per client asynchronously and exposes aggregated stats via SCAN.
- Models: Defines algorithm types, client configuration, evaluation parameters, results, and stats structures.

Key responsibilities and interactions:
- Handlers call into RateLimiter and StatsCollector.
- RateLimiter uses a Redis pool and Lua scripts for consistent behavior across multiple instances.
- StatsCollector writes counters to Redis without blocking request paths.

**Section sources**
- [main.rs:14-59](file://src/main.rs#L14-L59)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [rate_limit.rs:6-96](file://src/rate_limit.rs#L6-L96)
- [stats.rs:6-109](file://src/stats.rs#L6-L109)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [models.rs:1-39](file://src/models.rs#L1-L39)

## Architecture Overview
The service is designed for horizontal scalability by sharing all mutable state in Redis. Each process is stateless except for its local connection pool and in-memory caches for Lua scripts.

```mermaid
sequenceDiagram
participant Client as "Client"
participant LB as "Load Balancer"
participant Svc as "Rate Limiter Service"
participant RL as "RateLimiter"
participant ST as "StatsCollector"
participant R as "Redis"
Client->>LB : GET /evaluate?client_key=...
LB->>Svc : Route to instance
Svc->>RL : get_config(client_key)
RL->>R : GET config : {client_key}
R-->>RL : JSON config
Svc->>RL : evaluate(config)
RL->>R : Execute Lua script (atomic)
R-->>RL : {allowed, remaining, reset}
Svc->>ST : record(client_key, allowed)
ST->>R : HINCRBY + EXPIRE (async)
Svc-->>Client : 200 or 429 + headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:40-94](file://src/rate_limit.rs#L40-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Single Instance Deployment
- Run one process bound to SERVER_ADDR, configured with REDIS_URL pointing to a single Redis node or managed endpoint.
- INSTANCE_ID defaults to a generated value if not provided; set it explicitly for observability.
- Health checks validate connectivity to Redis and return instance_id.

Operational notes:
- Use a process supervisor or container orchestrator to restart on failure.
- Ensure the process has sufficient file descriptors and memory for the Redis connection pool.

**Section sources**
- [main.rs:21-59](file://src/main.rs#L21-L59)
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

### Multi-Instance Architecture and Load Balancing
- The service is stateless between instances; all state resides in Redis.
- Deploy multiple instances behind a load balancer (TCP or HTTP). Round-robin or least-connections policies work well.
- Each instance must have access to the same Redis cluster so that rate limit keys and client configurations are globally visible.

Scaling considerations:
- Scale out horizontally by adding more instances.
- Tune the Redis connection pool size per instance based on CPU cores and expected concurrency.
- Use sticky sessions only if you add local caching; otherwise, no affinity is needed.

**Section sources**
- [main.rs:31-47](file://src/main.rs#L31-L47)
- [rate_limit.rs:17-25](file://src/rate_limit.rs#L17-L25)
- [load_test.js:23-32](file://load_test.js#L23-L32)

### Redis Cluster Setup for High Availability and Data Distribution
- Use a managed Redis service or self-managed Redis Cluster with sharding and replication.
- Configure REDIS_URL to point to the cluster endpoint. The driver supports connection management features required for clusters.
- Ensure network ACLs allow traffic from service instances to Redis nodes.
- For failover, rely on Redis Cluster’s automatic slot migration and replica promotion.

Data layout:
- Client configuration stored under keys like config:{client_key}.
- Token bucket state stored under ratelimit:{client_key}.
- Sliding window state stored under ratelimit:{client_key}:window.
- Stats stored under stats:{client_key} hashes with TTL.

**Section sources**
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)
- [sliding_window.lua:10-38](file://src/scripts/sliding_window.lua#L10-L38)

### Containerization Guidelines (Docker Best Practices)
- Build a minimal production image using a multi-stage build: compile in a builder stage, run in a small runtime image.
- Set non-root user inside the container.
- Expose only the necessary port defined by SERVER_ADDR.
- Provide environment variables via orchestration (not baked into images): REDIS_URL, SERVER_ADDR, INSTANCE_ID.
- Enable structured logging compatible with log aggregation systems.
- Add healthcheck commands that hit /health.

Recommended container lifecycle:
- Graceful shutdown handled by the application; ensure orchestrator sends SIGTERM and waits appropriately.

**Section sources**
- [main.rs:21-59](file://src/main.rs#L21-L59)
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [Cargo.toml:19-22](file://Cargo.toml#L19-L22)

### Kubernetes Deployment Manifests
- Deploy as a Deployment with replicas scaled according to load.
- Use a Service to expose the app internally; optionally an Ingress or external LoadBalancer for public access.
- Configure readiness/liveness probes using /health.
- Mount secrets and ConfigMaps for REDIS_URL and other settings.
- Set resource requests/limits aligned with performance targets.
- Use HorizontalPodAutoscaler targeting CPU utilization or custom metrics (e.g., requests per second).

Example manifest references:
- Deployment, Service, Ingress, HPA manifests should be created alongside this repository.

[No sources needed since this section provides general guidance]

### Environment-Specific Configuration
- Development:
  - REDIS_URL points to a local Redis instance.
  - SERVER_ADDR set to loopback or container port mapping.
  - Optional: enable verbose tracing.
- Staging:
  - REDIS_URL points to a staging Redis cluster.
  - Enable structured logs and metrics export if integrated.
  - Use dedicated INSTANCE_ID prefix for traceability.
- Production:
  - REDIS_URL points to a production Redis Cluster.
  - SERVER_ADDR bound to internal interface exposed by the platform.
  - INSTANCE_ID unique per pod/process.
  - Apply resource quotas and autoscaling policies.

Environment variables used by the service:
- REDIS_URL: Redis connection string (supports cluster endpoints).
- SERVER_ADDR: Address to bind (e.g., 0.0.0.0:8080).
- INSTANCE_ID: Unique identifier for the running instance.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [main.rs:24-29](file://src/main.rs#L24-L29)

### Resource Requirements, Profiling, and Performance Tuning
- CPU:
  - The service is async and IO-bound; scale instances rather than over-provisioning CPU per instance.
  - Start with 1–2 vCPU per instance and adjust based on observed CPU utilization.
- Memory:
  - Allocate enough heap for the application and Redis connection pool buffers.
  - Monitor RSS and GC pressure; tune pool sizes accordingly.
- Redis connection pool:
  - Size proportional to concurrent evaluations; typical starting point equals number of CPU cores multiplied by a factor reflecting average latency and target QPS.
- Lua scripts:
  - Keep scripts efficient; they execute atomically on Redis and impact overall throughput.
- Observability:
  - Use tracing for request-level logs.
  - Export metrics from the /stats endpoint and integrate with Prometheus/Grafana.

Profiling recommendations:
- Use Rust profiling tools (perf, flamegraphs) to identify hotspots.
- Profile Redis latency and throughput separately to isolate bottlenecks.

**Section sources**
- [Cargo.toml:19-22](file://Cargo.toml#L19-L22)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

### Disaster Recovery and Backup Strategies
- Redis backups:
  - Enable periodic snapshots (RDB) and/or append-only file (AOF) depending on durability needs.
  - Back up both data and configuration (cluster topology, ACLs).
- Failover:
  - For managed Redis, rely on provider failover procedures.
  - For self-managed clusters, test automatic slot migration and replica promotion.
- Service recovery:
  - Instances are stateless; redeploy or restart pods after failures.
  - Validate /health before accepting traffic.
- Data consistency:
  - Client configs and rate limit state are stored in Redis; ensure backups cover these key prefixes.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)

### Monitoring Setup for Production
- Health checks:
  - Implement liveness/readiness probes hitting /health.
- Metrics:
  - Poll /stats periodically and aggregate across instances.
  - Track allowed vs denied rates, latency percentiles, and error rates.
- Logging:
  - Centralize structured logs with correlation IDs where applicable.
- Alerting:
  - Alert on elevated 429 rates, increased latency, Redis errors, and unhealthy instances.

**Section sources**
- [handlers.rs:71-87](file://src/handlers.rs#L71-L87)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)

### Scaling Guidelines Based on Throughput and Latency
- Target latency:
  - Evaluate p95 latency including Redis round-trip; tune pool size and instance count to meet SLAs.
- Target throughput:
  - Measure baseline QPS per instance; scale horizontally until capacity meets demand.
- Burst handling:
  - Token bucket allows bursts up to limit; sliding window enforces fixed windows. Choose algorithm based on workload characteristics.
- Capacity planning:
  - Estimate Redis operations per request (configuration fetch, Lua execution, stats increment).
  - Ensure Redis cluster can handle peak ops/sec with headroom.

Validation:
- Use the included k6 load test to simulate burst and sustained loads across multiple instances.

**Section sources**
- [load_test.js:9-21](file://load_test.js#L9-L21)
- [load_test.js:89-107](file://load_test.js#L89-L107)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)

## Dependency Analysis
External dependencies and their roles:
- axum: HTTP framework and routing.
- tokio: Async runtime.
- redis and deadpool-redis: Redis client and connection pooling.
- serde/serde_json: Serialization for configs and payloads.
- chrono: Time utilities for timestamps.
- dotenvy: Environment variable loading.
- tracing/tracing-subscriber: Structured logging.
- thiserror: Error type definitions.

Build-time optimizations:
- LTO and reduced codegen units enabled for release builds.

```mermaid
graph LR
App["Application (Axum/Tokio)"] --> DepAxum["axum"]
App --> DepTokio["tokio"]
App --> DepRedis["redis + deadpool-redis"]
App --> DepSerde["serde + serde_json"]
App --> DepTime["chrono"]
App --> DepEnv["dotenvy"]
App --> DepLog["tracing + tracing-subscriber"]
App --> DepErr["thiserror"]
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Performance Considerations
- Prefer horizontal scaling over vertical scaling for IO-bound services.
- Tune Redis connection pool size to match CPU cores and latency targets.
- Keep Lua scripts minimal and deterministic to reduce Redis contention.
- Avoid synchronous calls in hot paths; the stats recording is already fire-and-forget.
- Use efficient serialization and avoid unnecessary allocations.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and resolutions:
- Redis connectivity failures:
  - Verify REDIS_URL and network ACLs.
  - Check /health response for instance status and Redis reachability.
- Validation errors:
  - Ensure algorithm-specific fields are present and positive (refill_rate for token bucket, window_seconds for sliding window).
- Too many requests:
  - Review client configuration and adjust limits or refill rates.
- Stats not updating:
  - Confirm SCAN-based retrieval works and TTLs are appropriate.

Error mapping:
- Redis and pool errors map to 5xx/503 responses.
- Validation errors map to 400.
- Not found errors map to 404.

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

## Conclusion
The rate limiting service is designed for horizontal scalability with a stateless application layer and Redis-backed shared state. By deploying multiple instances behind a load balancer and configuring a resilient Redis Cluster, you can achieve high availability and predictable latency. Follow the containerization and Kubernetes guidelines, apply environment-specific configurations, and use the provided load tests and monitoring endpoints to validate performance and reliability at scale.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### API Endpoints Summary
- POST /admin/config: Create or update client configuration.
- GET /evaluate?client_key=: Evaluate rate limit for a client.
- GET /health: Health check returning status and instance_id.
- GET /stats: Retrieve aggregated stats across clients.
- GET /dashboard: Serve static dashboard page.

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)

### Load Testing
- Use the provided k6 script to validate behavior across single and multiple instances.
- Configure BASE_URLS to distribute load across instances.

**Section sources**
- [load_test.js:23-32](file://load_test.js#L23-L32)
- [load_test.js:89-107](file://load_test.js#L89-L107)