# Health Checks and Service Discovery

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [handlers.rs](file://src/handlers.rs)
- [config.rs](file://src/config.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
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
This document explains the health check and service discovery features implemented in this application, with a focus on the /health endpoint used for liveness and readiness probes. It covers how the endpoint verifies Redis connectivity, how errors are surfaced to orchestrators and load balancers, and how to integrate with Kubernetes, Docker Swarm, and service meshes. It also provides guidance on monitoring alerts, customizing health checks (e.g., Redis), configuring retry policies for dependent services, and distributed system best practices.

## Project Structure
The application is an Axum-based HTTP server that exposes several endpoints, including /health. The health endpoint performs a lightweight dependency check against Redis using a connection pool. Configuration is loaded from environment variables, and error responses follow a consistent JSON format.

```mermaid
graph TB
subgraph "Process"
A["main.rs<br/>Server bootstrap, routes"] --> B["handlers.rs<br/>HTTP handlers"]
B --> C["config.rs<br/>AppConfig, AppError"]
B --> D["rate_limit.rs<br/>Redis-backed limiter"]
B --> E["stats.rs<br/>StatsCollector"]
end
subgraph "External"
F["Redis"]
end
B --> F
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [rate_limit.rs:1-25](file://src/rate_limit.rs#L1-L25)
- [stats.rs:1-13](file://src/stats.rs#L1-L13)

**Section sources**
- [main.rs:20-58](file://src/main.rs#L20-L58)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

## Core Components
- Application state and routing:
  - The server registers /health as a GET route and shares shared state across handlers.
- Health check handler:
  - Acquires a Redis connection from the pool, executes PING, and returns a success response if reachable.
- Error handling:
  - All errors are converted into structured JSON responses with appropriate HTTP status codes.

Key responsibilities:
- Liveness probe: Indicates whether the process is alive and able to reach its dependencies.
- Readiness probe: Can be extended to reflect additional readiness conditions (see Appendices).

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:44-56](file://src/config.rs#L44-L56)

## Architecture Overview
The /health endpoint integrates with Redis via a pooled client. Orchestrators and proxies call /health to determine service health. The current implementation validates Redis connectivity; it does not perform deeper dependency checks or readiness gating beyond Redis availability.

```mermaid
sequenceDiagram
participant Client as "Orchestrator/Proxy"
participant Server as "Axum Router"
participant Handler as "health_check()"
participant Pool as "Redis Connection Pool"
participant Redis as "Redis Server"
Client->>Server : GET /health
Server->>Handler : invoke handler
Handler->>Pool : get()
Pool-->>Handler : connection
Handler->>Redis : PING
Redis-->>Handler : OK
Handler-->>Client : 200 OK + JSON body
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

## Detailed Component Analysis

### /health Endpoint Implementation
- Route registration:
  - The /health GET route is registered during server initialization.
- Handler behavior:
  - Retrieves a connection from the Redis pool.
  - Executes a PING command to verify connectivity.
  - Returns a 200 OK with a JSON body containing a status field and instance identifier when successful.
- Error propagation:
  - Any failure to obtain a connection or execute PING results in an error response with a mapped HTTP status code and a JSON error message.

Response characteristics:
- Success:
  - Status code: 200 OK
  - Body: JSON object with fields indicating overall status and instance identity.
- Failure:
  - Status code: depends on error type (see AppError mapping below).
  - Body: JSON object with an error message.

```mermaid
flowchart TD
Start(["GET /health"]) --> GetConn["Acquire Redis connection from pool"]
GetConn --> ConnOK{"Connection acquired?"}
ConnOK --> |No| MapErr["Map error to AppError"]
ConnOK --> |Yes| Ping["Execute PING"]
Ping --> PingOK{"PING succeeded?"}
PingOK --> |No| MapErr
PingOK --> |Yes| OkResp["Return 200 OK with JSON {status, instance_id}"]
MapErr --> ErrResp["Return mapped status + JSON {error}"]
OkResp --> End(["Done"])
ErrResp --> End
```

**Diagram sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:44-56](file://src/config.rs#L44-L56)

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:44-56](file://src/config.rs#L44-L56)

### Error Handling and Status Codes
The application maps internal errors to HTTP status codes and JSON bodies consistently:
- Redis errors: 500 Internal Server Error
- Pool errors: 503 Service Unavailable
- Not found: 404 Not Found
- Validation errors: 400 Bad Request
- Internal errors: 500 Internal Server Error

This mapping ensures that orchestrators can interpret failures correctly. For example, a 503 indicates transient unavailability (e.g., pool exhaustion), while 500 indicates unrecoverable issues.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)

### Integration with Load Balancers and Proxies
- Health-aware load balancers (e.g., HAProxy, Nginx upstream health checks) can poll /health to remove unhealthy instances from rotation.
- Use short intervals and timeouts to avoid unnecessary load on the service.
- Ensure the health endpoint remains lightweight; the current implementation only checks Redis connectivity.

[No sources needed since this section provides general guidance]

### Integration with Container Orchestration Systems
- Kubernetes:
  - Configure livenessProbe and readinessProbe to call GET /health.
  - Set initialDelaySeconds, periodSeconds, timeoutSeconds, and failureThreshold according to your startup time and expected latency.
  - Optionally differentiate liveness vs readiness by extending the endpoint logic (see Appendices).
- Docker Swarm:
  - Use healthcheck directives to periodically call /health.
  - Tune interval, timeout, retries, and start period.

[No sources needed since this section provides general guidance]

### Integration with Service Meshes
- Sidecar proxies (e.g., Envoy/Istio) can use HTTP health checks to manage traffic.
- Ensure the mesh’s health checker targets /health and interprets non-2xx responses as unhealthy.
- Combine with circuit breakers and retries at the mesh layer for resilience.

[No sources needed since this section provides general guidance]

### Health Check Response Formats and Semantics
- Success response:
  - HTTP 200 OK
  - JSON body includes a status field and instance identifier.
- Failure response:
  - HTTP status varies based on error type (see Error Handling and Status Codes).
  - JSON body includes an error message.

Best practice:
- Keep the response minimal and deterministic.
- Include instance identity to aid multi-instance observability.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:44-56](file://src/config.rs#L44-L56)

### Dependency Health Verification
Current verification:
- Redis connectivity via PING through the connection pool.

Recommendations:
- Add optional query parameters to control depth (e.g., ?deep=true) to run more extensive checks without impacting default liveness semantics.
- Consider separate endpoints for liveness (process-alive) and readiness (dependencies ready) if you need distinct behaviors.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

### Monitoring Alerts Based on Health Check Failures
- Alert on consecutive failures over a sliding window to reduce flapping.
- Correlate failures with Redis metrics (latency, errors) and application logs.
- Track per-instance health using the instance_id included in the response.

[No sources needed since this section provides general guidance]

### Custom Health Checks for Redis Connectivity
To tailor Redis checks:
- Verify authentication and permissions by executing a small write/read operation.
- Measure latency thresholds and fail fast if Redis is slow.
- Implement a “deep” mode that runs multiple operations and aggregates results.

[No sources needed since this section provides general guidance]

### Configuring Retry Policies for Dependent Services
- At the application level:
  - Use exponential backoff and jitter for retries when acquiring connections or invoking dependencies.
  - Limit maximum retries and set timeouts to prevent cascading failures.
- At the orchestration/mesh level:
  - Configure retry budgets and backoff strategies in load balancers or sidecars.
  - Use circuit breakers to isolate failing dependencies.

[No sources needed since this section provides general guidance]

### Best Practices for Distributed System Health Monitoring
- Separate concerns:
  - Liveness: Is the process alive?
  - Readiness: Is the service ready to serve traffic?
- Keep health checks idempotent and fast.
- Avoid heavy I/O in liveness checks; prefer lightweight dependency pings.
- Instrument health checks with tracing and metrics.
- Use unique instance identifiers for multi-instance environments.

[No sources needed since this section provides general guidance]

## Dependency Analysis
The health check path depends on:
- Axum router and handler infrastructure
- Redis connection pool
- Error mapping utilities

```mermaid
graph LR
R["main.rs<br/>Router setup"] --> H["handlers.rs<br/>health_check"]
H --> P["rate_limit.rs<br/>pool accessor"]
H --> C["config.rs<br/>AppError mapping"]
H --> X["stats.rs<br/>not used in /health"]
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [rate_limit.rs:1-25](file://src/rate_limit.rs#L1-L25)
- [config.rs:44-56](file://src/config.rs#L44-L56)
- [stats.rs:1-13](file://src/stats.rs#L1-L13)

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:44-56](file://src/config.rs#L44-L56)
- [rate_limit.rs:1-25](file://src/rate_limit.rs#L1-L25)
- [stats.rs:1-13](file://src/stats.rs#L1-L13)

## Performance Considerations
- The /health endpoint acquires a connection from the pool and executes a single PING, which is efficient.
- Avoid adding expensive operations to liveness checks to prevent false negatives under load.
- Tune pool size and timeouts to ensure health checks do not starve normal requests.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common symptoms and resolutions:
- 503 Service Unavailable on /health:
  - Likely due to pool errors (e.g., pool exhausted or misconfigured Redis URL).
  - Check pool configuration and Redis availability.
- 500 Internal Server Error on /health:
  - Likely due to Redis errors (network/auth/command failures).
  - Validate Redis connectivity and credentials.
- Flapping health status:
  - Increase failure thresholds and stabilize intervals.
  - Add jitter to retry/backoff policies.

Operational tips:
- Inspect logs around health check invocations.
- Correlate with Redis metrics and network latency.
- Use instance_id in responses to pinpoint failing nodes.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)

## Conclusion
The /health endpoint provides a simple and effective liveness probe by verifying Redis connectivity. Its error mapping ensures clear signals to orchestrators and proxies. To support advanced scenarios, consider extending the endpoint to include readiness checks, deep dependency validation, and richer metadata while keeping the default path lightweight.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Extending /health for Readiness and Deep Checks
- Introduce optional query parameters (e.g., ?mode=readiness&deep=true).
- In readiness mode, validate additional dependencies (e.g., database, external APIs).
- In deep mode, measure latency and aggregate multiple checks.
- Return structured metadata such as dependency statuses and latencies.

[No sources needed since this section proposes enhancements]

### Example Orchestration Snippets (Conceptual)
- Kubernetes liveness/readiness probes:
  - Configure HTTP GET /health with appropriate timing parameters.
- Docker Swarm healthcheck:
  - Define CMD to curl /health with retries and timeouts.

[No sources needed since this section provides conceptual guidance]

### Metrics and Tracing
- Emit counters for health check invocations and outcomes.
- Record latency histograms for dependency calls within health checks.
- Attach instance_id to traces for cross-service correlation.

[No sources needed since this section provides conceptual guidance]