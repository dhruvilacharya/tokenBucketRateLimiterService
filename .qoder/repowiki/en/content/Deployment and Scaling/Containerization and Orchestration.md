# Containerization and Orchestration

<cite>
**Referenced Files in This Document**
- [Cargo.toml](file://Cargo.toml)
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [handlers.rs](file://src/handlers.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
- [models.rs](file://src/models.rs)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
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
This document provides comprehensive guidance for containerizing and orchestrating the rate limiting service. It covers Docker best practices with optimized multi-stage builds, minimal base images, and security hardening; Kubernetes deployment manifests including Deployments, Services, ConfigMaps, and Secrets; horizontal pod autoscaling based on CPU/memory metrics and custom metrics from the /stats endpoint; Helm chart templates for reusable deployments across environments; resource limits; liveness/readiness probes; and rolling update strategies for zero-downtime deployments.

The application is a Rust-based HTTP service using Axum, Redis-backed atomic Lua scripts for token bucket and sliding window algorithms, and exposes endpoints for configuration, evaluation, health checks, stats, and a dashboard.

## Project Structure
The repository contains a Rust application with clear separation of concerns:
- Application entrypoint and routing setup
- Configuration loading from environment variables
- HTTP handlers for API endpoints
- Rate limiting logic backed by Redis Lua scripts
- Stats collection and retrieval
- Data models for requests and responses
- Build configuration and dependencies

```mermaid
graph TB
A["Application Entry<br/>src/main.rs"] --> B["HTTP Handlers<br/>src/handlers.rs"]
A --> C["Configuration<br/>src/config.rs"]
A --> D["Rate Limiter<br/>src/rate_limit.rs"]
A --> E["Stats Collector<br/>src/stats.rs"]
D --> F["Token Bucket Script<br/>src/scripts/token_bucket.lua"]
D --> G["Sliding Window Script<br/>src/scripts/sliding_window.lua"]
B --> H["Models<br/>src/models.rs"]
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [main.rs:1-67](file://src/main.rs#L1-L67)

## Core Components
- Application entrypoint initializes tracing, loads configuration, creates a Redis connection pool, constructs shared state (rate limiter and stats collector), registers routes, binds to a TCP listener, and serves requests with graceful shutdown.
- Configuration reads environment variables for Redis URL, server address, and instance ID, providing defaults when not set.
- HTTP handlers implement:
  - Client configuration via POST /admin/config
  - Rate limit evaluation via GET /evaluate
  - Health check via GET /health
  - Stats retrieval via GET /stats
  - Dashboard via GET /dashboard
- Rate limiter persists client configurations and evaluates requests using Redis Lua scripts for atomic operations.
- Stats collector records request/deny counts asynchronously and retrieves aggregated stats using SCAN.
- Models define algorithm types, client configuration, evaluation parameters, results, and stats structures.

Key runtime characteristics:
- Exposes ports based on SERVER_ADDR defaulting to 0.0.0.0:8080
- Uses Redis as the backing store for both rate limiting state and statistics
- Provides a health endpoint suitable for liveness/readiness probes
- Provides a stats endpoint suitable for custom metrics scraping

**Section sources**
- [main.rs:14-58](file://src/main.rs#L14-L58)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [rate_limit.rs:6-96](file://src/rate_limit.rs#L6-L96)
- [stats.rs:6-109](file://src/stats.rs#L6-L109)
- [models.rs:1-39](file://src/models.rs#L1-L39)

## Architecture Overview
The service follows a simple microservice architecture:
- Clients call /evaluate to determine whether a request should be allowed or denied.
- The service consults Redis to atomically evaluate the configured algorithm (token bucket or sliding window).
- The service returns appropriate HTTP status codes and headers indicating remaining capacity and reset time.
- A separate /stats endpoint aggregates per-client request and denial counts.
- A /health endpoint performs a Redis PING to verify connectivity.

```mermaid
sequenceDiagram
participant Client as "Client"
participant Service as "Axum Server<br/>src/main.rs"
participant Handler as "Handlers<br/>src/handlers.rs"
participant Limiter as "RateLimiter<br/>src/rate_limit.rs"
participant Redis as "Redis"
Client->>Service : GET /evaluate?client_key=...
Service->>Handler : evaluate(params)
Handler->>Limiter : get_config(client_key)
Limiter->>Redis : GET config : {client_key}
Redis-->>Limiter : JSON config
Limiter-->>Handler : ClientConfig
Handler->>Limiter : evaluate(config)
Limiter->>Redis : Invoke Lua script (token bucket or sliding window)
Redis-->>Limiter : {allowed, remaining, reset}
Limiter-->>Handler : RateLimitResult
Handler->>Handler : record stats (fire-and-forget)
Handler-->>Client : 200/429 + headers
```

**Diagram sources**
- [main.rs:41-58](file://src/main.rs#L41-L58)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:40-94](file://src/rate_limit.rs#L40-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

## Detailed Component Analysis

### Docker Image Construction
Recommended approach:
- Use a multi-stage build:
  - Builder stage: install Rust toolchain, compile release binary with LTO enabled and single codegen unit for smaller binaries.
  - Runtime stage: use a minimal distroless or Alpine image, copy only the compiled binary and any required CA certificates.
- Security hardening:
  - Run as non-root user inside the container.
  - Set filesystem to read-only where possible.
  - Drop unnecessary capabilities and restrict seccomp profiles at runtime.
- Environment exposure:
  - EXPOSE port 8080 (or the value of SERVER_ADDR).
  - Provide HEALTHCHECK that calls /health.
- Entrypoint:
  - Use exec form to ensure proper signal handling for graceful shutdown.

Best practices aligned with this project:
- Leverage the release profile optimizations defined in the build configuration.
- Ensure the binary listens on 0.0.0.0:8080 by default if SERVER_ADDR is not provided.

**Section sources**
- [Cargo.toml:19-22](file://Cargo.toml#L19-L22)
- [config.rs:16-23](file://src/config.rs#L16-L23)
- [main.rs:49-58](file://src/main.rs#L49-L58)

### Kubernetes Deployment
Recommended resources:
- Deployment:
  - Replicas: start with 2–3 for high availability.
  - Strategy: RollingUpdate with maxUnavailable and maxSurge tuned for zero downtime.
  - Probes:
    - Liveness: GET /health
    - Readiness: GET /health
  - Resources:
    - Requests/Limits for CPU and memory sized according to expected load.
  - Environment variables:
    - REDIS_URL: reference from Secret or ConfigMap.
    - SERVER_ADDR: typically 0.0.0.0:8080.
    - INSTANCE_ID: unique per replica (e.g., Pod name).
- Service:
  - Type ClusterIP exposing port 8080.
- ConfigMap:
  - Non-sensitive settings such as logging level or feature flags.
- Secret:
  - Sensitive values like REDIS_URL if it includes credentials.

Rolling updates:
- Use RollingUpdate strategy with conservative rollout parameters to maintain availability.
- Validate readiness before traffic is routed to new pods.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:16-23](file://src/config.rs#L16-L23)

### Horizontal Pod Autoscaler (HPA)
Two approaches:
- Metrics-based scaling:
  - Scale on CPU utilization and/or memory usage.
  - Configure target average CPU utilization and memory requests/limits accordingly.
- Custom metrics-based scaling:
  - Scrape /stats to derive custom metrics (e.g., total requests, denial ratio).
  - Implement a metrics adapter (e.g., Prometheus Adapter) to expose these as custom metrics for HPA.
  - Define metric rules mapping /stats fields to custom metric names used by HPA.

Considerations:
- Tune scale-up/scale-down policies to avoid flapping.
- Ensure Redis latency does not become a bottleneck under load.

[No sources needed since this section provides general guidance]

### Helm Chart Templates
Provide a reusable Helm chart with values for different environments:
- Values:
  - replicas, resources.requests/limits, autoscaling.enabled/targetCPU, customMetrics.enabled/endpoints.
  - env.redis.url, env.server.addr, env.instance_id.source (pod metadata).
  - ingress.enabled, service.type.
- Templates:
  - Deployment with environment variables sourced from values or secrets.
  - Service for internal access.
  - ConfigMap for non-sensitive configuration.
  - Secret for sensitive configuration.
  - HPA for CPU/memory and optional custom metrics.
  - Optional Ingress for external access.

Environment-specific overrides:
- Use Helm values files per environment (dev, staging, prod).
- Inject environment-specific secrets via sealed-secrets or external secret managers.

[No sources needed since this section provides general guidance]

### Resource Limits and Probes
- Resource limits:
  - Set CPU and memory requests/limits based on observed usage patterns.
  - Start with small limits and increase after load testing.
- Liveness probe:
  - Endpoint: GET /health
  - Initial delay and period tuned to allow startup and Redis connectivity.
- Readiness probe:
  - Endpoint: GET /health
  - Ensures traffic is only sent to healthy pods.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

### Rolling Update Strategy
- Strategy type: RollingUpdate
- Parameters:
  - maxUnavailable: 25% or 1
  - maxSurge: 25% or 1
- PreStop hook:
  - Optional sleep to drain connections gracefully.
- PostStart hook:
  - Optional warm-up steps if necessary.

[No sources needed since this section provides general guidance]

## Dependency Analysis
External dependencies and integration points:
- Redis:
  - Used for storing client configurations, rate limiting state, and stats.
  - Connection pooling via deadpool-redis.
- HTTP framework:
  - Axum handles routing and request processing.
- Async runtime:
  - Tokio powers async I/O and concurrency.
- Serialization:
  - serde and serde_json for model serialization/deserialization.
- Time utilities:
  - chrono for timestamps used in Lua scripts.
- Logging/tracing:
  - tracing and tracing-subscriber for structured logs.

```mermaid
graph LR
App["App Binary<br/>Rust/Axum/Tokio"] --> Redis["Redis"]
App --> Routes["Routes<br/>/evaluate, /health, /stats, /admin/config, /dashboard"]
App --> Scripts["Lua Scripts<br/>token_bucket.lua, sliding_window.lua"]
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [main.rs:41-58](file://src/main.rs#L41-L58)
- [rate_limit.rs:17-25](file://src/rate_limit.rs#L17-L25)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [main.rs:41-58](file://src/main.rs#L41-L58)

## Performance Considerations
- Redis performance:
  - Keep Lua scripts atomic to minimize contention.
  - Use SCAN for stats aggregation to avoid blocking.
- Connection pooling:
  - Ensure adequate pool size for concurrent requests.
- Binary optimization:
  - Release profile uses LTO and single codegen unit for smaller, faster binaries.
- Observability:
  - Structured logs via tracing for debugging and monitoring.
- Scaling:
  - Horizontal scaling behind a load balancer; tune HPA thresholds based on CPU/memory and custom metrics.

**Section sources**
- [stats.rs:60-109](file://src/stats.rs#L60-L109)
- [Cargo.toml:19-22](file://Cargo.toml#L19-L22)

## Troubleshooting Guide
Common issues and resolutions:
- Redis connectivity failures:
  - Verify REDIS_URL and network policies.
  - Check /health endpoint; failure indicates Redis unreachability.
- Misconfigured client keys:
  - Ensure client_key exists in configuration before evaluating.
  - Validation errors are returned for invalid configurations.
- High denial rates:
  - Review client configurations and adjust limits/refill rates or window sizes.
- Stats not updating:
  - Stats recording is fire-and-forget; transient Redis errors are logged but do not block requests.
- Graceful shutdown:
  - Ensure SIGTERM handling allows in-flight requests to complete.

Operational tips:
- Monitor /health for liveness/readiness.
- Use /stats to identify hot clients and potential misconfigurations.
- Enable structured logging and correlate traces with instance IDs.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [main.rs:61-66](file://src/main.rs#L61-L66)

## Conclusion
By following the recommended Docker and Kubernetes practices outlined here, you can deploy the rate limiting service securely, efficiently, and reliably. Multi-stage builds produce minimal images, while Kubernetes manifests and Helm charts enable consistent deployments across environments. Proper resource limits, probes, and rolling updates ensure zero-downtime releases. For advanced scaling, integrate custom metrics from /stats to drive autoscaling decisions.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Endpoints Summary
- POST /admin/config: Configure client rate limiting rules.
- GET /evaluate: Evaluate a request against configured rules.
- GET /health: Health check for liveness/readiness.
- GET /stats: Retrieve aggregated request and denial counts.
- GET /dashboard: Serve the embedded dashboard UI.

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)

### Environment Variables
- REDIS_URL: Redis connection URL.
- SERVER_ADDR: Address and port to bind (default 0.0.0.0:8080).
- INSTANCE_ID: Unique identifier for the running instance.

**Section sources**
- [config.rs:16-23](file://src/config.rs#L16-L23)

### Data Flow for Stats Collection
```mermaid
flowchart TD
Start(["Evaluate Request"]) --> Record["Record Stats (fire-and-forget)"]
Record --> GetConn["Get Redis Connection"]
GetConn --> Incr["HINCRBY requests (+1)<br/>HINCRBY denied (+1 if denied)"]
Incr --> Expire["EXPIRE key (TTL)"]
Expire --> Done(["Done"])
```

**Diagram sources**
- [stats.rs:15-58](file://src/stats.rs#L15-L58)