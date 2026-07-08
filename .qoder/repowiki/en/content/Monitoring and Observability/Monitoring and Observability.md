# Monitoring and Observability

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [handlers.rs](file://src/handlers.rs)
- [stats.rs](file://src/stats.rs)
- [config.rs](file://src/config.rs)
- [models.rs](file://src/models.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [dashboard.html](file://src/dashboard.html)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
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
This document explains the monitoring and observability features of the rate limiter service, focusing on:
- Statistics collection with fire-and-forget recording and non-blocking aggregation via Redis SCAN
- Real-time dashboard for live statistics visualization
- Health check endpoint for service discovery and load balancer integration
- Logging and tracing infrastructure using structured logging
- Metrics export formats compatible with Prometheus and other systems
- Guidance for alerts, custom dashboards, and external tooling integration
- Performance impact analysis and optimization strategies

The system is implemented in Rust with Axum as the HTTP server, Redis for persistence and atomic algorithms, and Tokio for async runtime.

## Project Structure
The monitoring-related code spans several modules:
- Stats collection and aggregation (Redis-backed)
- HTTP endpoints for health checks, stats retrieval, and dashboard rendering
- Structured logging and tracing initialization
- Data models for client configuration and statistics

```mermaid
graph TB
subgraph "HTTP Layer"
H1["/health"]
H2["/stats"]
H3["/dashboard"]
end
subgraph "Application State"
S["AppState"]
SC["StatsCollector"]
RL["RateLimiter"]
end
subgraph "Persistence"
R["Redis"]
end
subgraph "Observability"
LOG["tracing-subscriber"]
end
H1 --> S
H2 --> SC
H3 --> S
S --> SC
S --> RL
SC --> R
RL --> R
LOG -.-> S
```

**Diagram sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [handlers.rs:71-91](file://src/handlers.rs#L71-L91)
- [stats.rs:6-108](file://src/stats.rs#L6-L108)
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- StatsCollector: Records per-client request/denied counts in Redis using a fire-and-forget pattern and aggregates them using SCAN to avoid blocking operations.
- Handlers: Provide /health, /stats, and /dashboard endpoints; integrate with StatsCollector and RateLimiter.
- AppState: Holds shared state including StatsCollector and RateLimiter instances.
- Models: Define ClientStats used by the stats API and dashboard.
- Logging/Tracing: Initialized at startup for structured logs.

Key responsibilities:
- Non-blocking metrics recording that does not delay request handling
- Efficient scanning of all client stats without O(N) blocking scans
- Simple JSON API for consumption by dashboards or external tools
- Health endpoint returning instance identity for service discovery

**Section sources**
- [stats.rs:6-108](file://src/stats.rs#L6-L108)
- [handlers.rs:71-91](file://src/handlers.rs#L71-L91)
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [models.rs:33-38](file://src/models.rs#L33-L38)

## Architecture Overview
The monitoring architecture centers around Redis-backed counters and an in-process aggregator exposed over HTTP.

```mermaid
sequenceDiagram
participant C as "Client"
participant H as "Axum Handler"
participant RL as "RateLimiter"
participant R as "Redis"
participant SC as "StatsCollector"
C->>H : GET /evaluate?client_key=...
H->>RL : evaluate(config)
RL->>R : Lua script execution
R-->>RL : {allowed, remaining, reset}
RL-->>H : RateLimitResult
H->>SC : record(client_key, allowed)
Note over SC,R : Fire-and-forget background task updates counters
H-->>C : Response with headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)

## Detailed Component Analysis

### Statistics Collection System
- Fire-and-forget recording: Each evaluation triggers a background task that increments counters in Redis without blocking the caller. Errors are logged but do not affect response latency.
- Aggregation via SCAN: The get_all_stats method iterates through keys matching a prefix using SCAN with COUNT, fetching each hash with HGETALL and mapping into ClientStats.

Data structures:
- Per-client hash key: "stats:{client_key}" with fields requests and denied
- TTL set on stats keys to auto-expire stale data

Complexity considerations:
- Recording is O(1) per request plus background overhead
- Aggregation is O(K + M), where K is number of matching keys and M is total fields read across those keys

```mermaid
classDiagram
class StatsCollector {
-pool
+new(pool)
+record(client_key, allowed) void
+get_all_stats() Vec~ClientStats~
}
class ClientStats {
+client_key : String
+requests : u64
+denied : u64
}
StatsCollector --> ClientStats : "returns"
```

**Diagram sources**
- [stats.rs:6-108](file://src/stats.rs#L6-L108)
- [models.rs:33-38](file://src/models.rs#L33-L38)

**Section sources**
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [stats.rs:60-108](file://src/stats.rs#L60-L108)
- [models.rs:33-38](file://src/models.rs#L33-L38)

### Real-Time Dashboard Implementation
- The dashboard is served as a static HTML page that polls the /stats endpoint every two seconds and renders a table with per-client totals, allowed, denied, and deny percentage.
- It includes error handling to display a banner when fetch fails and shows a last-updated timestamp.

```mermaid
flowchart TD
Start(["Dashboard Load"]) --> Fetch["Fetch /stats"]
Fetch --> Ok{"HTTP OK?"}
Ok -- No --> ErrorBanner["Show error banner"]
Ok -- Yes --> Render["Render table rows"]
Render --> UpdateTime["Update last updated time"]
UpdateTime --> Wait["Wait 2s"]
Wait --> Fetch
ErrorBanner --> Wait
```

**Diagram sources**
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)
- [handlers.rs:82-91](file://src/handlers.rs#L82-L91)

**Section sources**
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)
- [handlers.rs:89-91](file://src/handlers.rs#L89-L91)

### Health Check Endpoint
- The /health endpoint performs a PING against Redis and returns status and instance_id. This supports readiness/liveness probes and service discovery.

```mermaid
sequenceDiagram
participant LB as "Load Balancer"
participant H as "Handler"
participant R as "Redis"
LB->>H : GET /health
H->>R : PING
R-->>H : PONG
H-->>LB : {"status" : "ok","instance_id" : "..."}
```

**Diagram sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [main.rs:44](file://src/main.rs#L44)

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:6-24](file://src/config.rs#L6-L24)

### Logging and Tracing Infrastructure
- Structured logging is initialized at startup using tracing-subscriber.
- Application lifecycle events (startup, shutdown) are emitted as info-level traces.
- Stats recording failures are warned via tracing.

```mermaid
flowchart TD
Init["Init tracing-subscriber"] --> InfoStart["Log start address and instance_id"]
InfoStart --> Serve["Serve HTTP routes"]
Serve --> Graceful["Graceful shutdown on signal"]
Graceful --> InfoShutdown["Log graceful shutdown"]
```

**Diagram sources**
- [main.rs:20-59](file://src/main.rs#L20-L59)
- [stats.rs:49-55](file://src/stats.rs#L49-L55)

**Section sources**
- [main.rs:20-59](file://src/main.rs#L20-L59)
- [stats.rs:49-55](file://src/stats.rs#L49-L55)

### Metrics Export Formats and Integration
- Current format: JSON array of ClientStats objects returned by /stats.
- To integrate with Prometheus:
  - Option A: Expose a separate /metrics endpoint that serializes counters in Prometheus text exposition format.
  - Option B: Use a sidecar or scrape adapter that translates the existing JSON into Prometheus-compatible metrics.
- For OpenTelemetry:
  - Add tracing exporters (e.g., OTLP) and emit spans around evaluate and stats aggregation paths.
  - Instrument Redis calls if needed for distributed tracing.

[No sources needed since this section provides general guidance]

## Dependency Analysis
Monitoring components depend on:
- Axum for HTTP routing and responses
- deadpool-redis and redis for connection pooling and commands
- tokio for async tasks and signals
- tracing and tracing-subscriber for structured logs

```mermaid
graph LR
AX["axum"] --> HD["handlers.rs"]
DP["deadpool-redis"] --> ST["stats.rs"]
RD["redis"] --> ST
TK["tokio"] --> ST
TR["tracing"] --> MN["main.rs"]
TS["tracing-subscriber"] --> MN
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)
- [main.rs:1-12](file://src/main.rs#L1-L12)
- [handlers.rs:1-11](file://src/handlers.rs#L1-L11)
- [stats.rs:1-4](file://src/stats.rs#L1-L4)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [main.rs:1-12](file://src/main.rs#L1-L12)
- [handlers.rs:1-11](file://src/handlers.rs#L1-L11)
- [stats.rs:1-4](file://src/stats.rs#L1-L4)

## Performance Considerations
- Fire-and-forget recording:
  - Pros: Zero additional latency on hot path
  - Cons: Potential backpressure under high failure rates; ensure Redis pool sizing and retry/backoff policies are adequate
- SCAN-based aggregation:
  - Uses COUNT to batch results; tune COUNT based on expected number of active clients
  - Avoid excessive polling frequency from dashboard or scrapers
- Redis key expiration:
  - Stats keys expire after one hour; consider adjusting TTL based on retention needs
- Lua scripts:
  - Atomic operations minimize contention and reduce round-trips
- Memory footprint:
  - Keep client_key cardinality bounded; otherwise, consider sharding or sampling strategies

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and diagnostics:
- Redis connectivity errors:
  - Health endpoint will fail; verify REDIS_URL and network reachability
  - Pool errors surface as SERVICE_UNAVAILABLE responses
- Stats recording failures:
  - Background tasks log warnings; inspect application logs for Redis errors
  - Ensure EXPIRE and HINCRBY commands succeed
- High latency on /stats:
  - Reduce polling interval or increase SCAN COUNT
  - Monitor Redis latency and memory usage
- Missing client data:
  - Confirm client_key values match between evaluate and stats recording
  - Verify TTL has not expired

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [stats.rs:49-55](file://src/stats.rs#L49-L55)

## Conclusion
The monitoring and observability stack combines lightweight, non-blocking metrics collection with a simple real-time dashboard and robust health checks. The design prioritizes low-latency request handling while providing actionable insights via structured logs and a JSON API suitable for integration with external monitoring systems. With minimal changes, the service can expose Prometheus-compatible metrics and integrate with distributed tracing frameworks.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Configuration and Environment Variables
- REDIS_URL: Redis connection URL
- SERVER_ADDR: Server bind address
- INSTANCE_ID: Unique identifier included in health responses

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [handlers.rs:76-79](file://src/handlers.rs#L76-L79)

### Alerting Guidance
- Based on /stats JSON:
  - Alert when deny_rate exceeds threshold for any client_key
  - Alert when total requests spike beyond baseline
- Based on /health:
  - Alert on repeated failures indicating Redis unavailability
- Recommended thresholds:
  - Deny rate > 20% sustained over 5 minutes
  - Health check failures > 3 within 1 minute

[No sources needed since this section provides general guidance]

### Custom Dashboards
- Use the /stats JSON to build charts in Grafana or similar tools
- Visualize:
  - Total requests per client
  - Allowed vs denied over time
  - Deny rate trends
- Polling strategy:
  - Align refresh intervals with business needs and backend capacity

[No sources needed since this section provides general guidance]

### External Monitoring Integrations
- Prometheus:
  - Implement a /metrics endpoint emitting counters for requests, denied, and derived gauges for deny_rate
- OpenTelemetry:
  - Add tracing spans for evaluate and stats aggregation
  - Export traces to a collector or backend

[No sources needed since this section provides general guidance]