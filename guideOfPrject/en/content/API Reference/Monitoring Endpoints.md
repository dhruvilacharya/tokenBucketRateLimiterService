# Monitoring Endpoints

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [handlers.rs](file://src/handlers.rs)
- [stats.rs](file://src/stats.rs)
- [models.rs](file://src/models.rs)
- [config.rs](file://src/config.rs)
- [dashboard.html](file://src/dashboard.html)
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

## Introduction
This document provides detailed API documentation for the monitoring and health check endpoints exposed by the service. It covers:
- Health check endpoint (GET /health): returns service status and instance_id for service discovery.
- Statistics collection endpoint (GET /stats): returns aggregated usage data across all configured clients as a list of ClientStats.
- Dashboard endpoint (GET /dashboard): serves a real-time monitoring interface that polls /stats.

It also includes response schemas, example outputs, integration patterns for orchestration and load balancers, and guidance on caching strategies and performance implications for high-frequency monitoring queries.

## Project Structure
The monitoring endpoints are implemented using an Axum-based HTTP server. The main router registers the three endpoints and shares application state (including Redis pool, rate limiter, stats collector, and instance identifier).

```mermaid
graph TB
subgraph "HTTP Server"
A["Router<br/>Registers /health, /stats, /dashboard"]
B["Handlers<br/>health_check, get_stats, dashboard"]
end
subgraph "Application State"
C["AppState<br/>instance_id, StatsCollector, RateLimiter"]
end
subgraph "Persistence"
D["Redis Pool"]
end
A --> B
B --> C
C --> D
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:71-91](file://src/handlers.rs#L71-L91)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [config.rs:6-24](file://src/config.rs#L6-L24)

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [handlers.rs:71-91](file://src/handlers.rs#L71-L91)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [config.rs:6-24](file://src/config.rs#L6-L24)

## Core Components
- AppState: Holds shared resources including the Redis-backed StatsCollector, RateLimiter, and instance_id used by the health endpoint.
- Handlers: Implement the HTTP endpoints for health checks, statistics retrieval, and serving the dashboard HTML.
- StatsCollector: Collects and aggregates per-client request counts and denial counts in Redis; exposes a method to retrieve all client stats.
- Models: Define the shape of ClientStats returned by GET /stats.

Key responsibilities:
- Health check validates connectivity to Redis and returns instance_id.
- Stats endpoint reads all per-client counters from Redis and returns them as a JSON array.
- Dashboard endpoint serves a static HTML page that periodically polls /stats.

**Section sources**
- [main.rs:14-40](file://src/main.rs#L14-L40)
- [handlers.rs:71-91](file://src/handlers.rs#L71-L91)
- [stats.rs:6-109](file://src/stats.rs#L6-L109)
- [models.rs:33-38](file://src/models.rs#L33-L38)

## Architecture Overview
The monitoring stack is lightweight and relies on Redis for persistence and aggregation. The health endpoint performs a minimal liveness probe against Redis. The stats endpoint scans Redis keys to aggregate per-client metrics. The dashboard is a simple browser UI that polls the stats endpoint.

```mermaid
sequenceDiagram
participant Client as "Client"
participant Router as "Axum Router"
participant Handler as "Handlers"
participant State as "AppState"
participant Stats as "StatsCollector"
participant Redis as "Redis"
Note over Client,Handler : GET /health
Client->>Router : GET /health
Router->>Handler : health_check()
Handler->>State : access limiter.pool()
Handler->>Redis : PING
Redis-->>Handler : OK
Handler-->>Client : {status, instance_id}
Note over Client,Handler : GET /stats
Client->>Router : GET /stats
Router->>Handler : get_stats()
Handler->>State : access stats.get_all_stats()
Handler->>Stats : get_all_stats()
Stats->>Redis : SCAN + HGETALL
Redis-->>Stats : Keys and fields
Stats-->>Handler : Vec<ClientStats>
Handler-->>Client : JSON array
Note over Client,Handler : GET /dashboard
Client->>Router : GET /dashboard
Router->>Handler : dashboard()
Handler-->>Client : HTML
```

**Diagram sources**
- [handlers.rs:71-91](file://src/handlers.rs#L71-L91)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [main.rs:41-47](file://src/main.rs#L41-L47)

## Detailed Component Analysis

### Health Check Endpoint: GET /health
Purpose:
- Liveness probe for orchestrators and load balancers.
- Returns a stable JSON payload with status and instance_id for service discovery.

Request:
- Method: GET
- Path: /health
- Headers: None required

Response:
- Status Code: 200 OK when healthy
- Body: JSON object with fields:
  - status: string indicating health status
  - instance_id: string identifying this process instance

Example Response:
{
  "status": "ok",
  "instance_id": "instance-12345"
}

Error Responses:
- If Redis is unreachable or connection fails, the handler propagates an error which maps to a 5xx response with an error message body.

Integration Patterns:
- Use GET /health at regular intervals (e.g., every 5–10 seconds) for readiness/liveness checks.
- For multi-instance deployments, compare instance_id values to distinguish nodes.

Caching Strategy:
- No caching is applied; each call performs a Redis PING. Keep polling interval reasonable to avoid unnecessary load.

Performance Implications:
- Minimal overhead: one Redis PING per request. Suitable for frequent polling.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [config.rs:44-56](file://src/config.rs#L44-L56)

### Statistics Collection Endpoint: GET /stats
Purpose:
- Provides aggregated usage data across all configured clients.
- Returns a JSON array of ClientStats objects.

Request:
- Method: GET
- Path: /stats
- Headers: None required

Response:
- Status Code: 200 OK
- Body: JSON array of ClientStats entries, where each entry contains:
  - client_key: string identifying the client
  - requests: number of total requests recorded for the client
  - denied: number of denied requests recorded for the client

Example Response:
[
  {
    "client_key": "api-service-a",
    "requests": 1234,
    "denied": 12
  },
  {
    "client_key": "web-client-b",
    "requests": 567,
    "denied": 45
  }
]

Data Source:
- Per-client counters are stored in Redis hashes under keys like stats:<client_key>.
- The endpoint uses SCAN to iterate keys and HGETALL to read fields.

Error Responses:
- On Redis errors or pool issues, the handler returns an appropriate error response with a descriptive message.

Integration Patterns:
- Polling: Clients can poll /stats at intervals suitable for their use case (e.g., every 2–5 seconds).
- Aggregation: Consumers may compute deny rates and other derived metrics locally.

Caching Strategy:
- Consider adding a short-lived cache layer (e.g., in-process or reverse proxy) if polling frequency is high.
- Cache invalidation should be time-based (TTL) rather than event-driven due to fire-and-forget recording.

Performance Implications:
- SCAN iterates keyspace; large numbers of clients increase latency.
- Each key requires an additional HGETALL call.
- High-frequency polling can add pressure to Redis; tune polling intervals accordingly.

**Section sources**
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [models.rs:33-38](file://src/models.rs#L33-L38)

### Dashboard Endpoint: GET /dashboard
Purpose:
- Serves a real-time monitoring interface that displays per-client statistics.

Request:
- Method: GET
- Path: /dashboard
- Headers: None required

Response:
- Status Code: 200 OK
- Body: HTML content of the dashboard page.

Behavior:
- The dashboard loads and then periodically fetches /stats to update the table.
- Displays last updated timestamp and live indicator.

Integration Patterns:
- Accessible via browser for operational monitoring.
- Can be embedded in internal dashboards or proxied through an auth gateway.

Caching Strategy:
- The dashboard itself is static HTML served directly.
- Data refresh is driven by client-side polling of /stats.

Performance Implications:
- The dashboard’s impact is negligible; it only serves static content.
- Actual load comes from the underlying /stats polling.

**Section sources**
- [handlers.rs:89-91](file://src/handlers.rs#L89-L91)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

## Dependency Analysis
The monitoring endpoints depend on shared application state and Redis. The following diagram shows how components interact during monitoring operations.

```mermaid
classDiagram
class AppState {
+limiter
+stats
+instance_id
}
class Handlers {
+health_check()
+get_stats()
+dashboard()
}
class StatsCollector {
+record(client_key, allowed)
+get_all_stats()
}
class Config {
+AppConfig
+AppError
}
class Models {
+ClientStats
}
Handlers --> AppState : "uses"
AppState --> StatsCollector : "contains"
Handlers --> Models : "returns"
Handlers --> Config : "error mapping"
```

**Diagram sources**
- [main.rs:14-40](file://src/main.rs#L14-L40)
- [handlers.rs:71-91](file://src/handlers.rs#L71-L91)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [models.rs:33-38](file://src/models.rs#L33-L38)
- [config.rs:26-56](file://src/config.rs#L26-L56)

**Section sources**
- [main.rs:14-40](file://src/main.rs#L14-L40)
- [handlers.rs:71-91](file://src/handlers.rs#L71-L91)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [models.rs:33-38](file://src/models.rs#L33-L38)
- [config.rs:26-56](file://src/config.rs#L26-L56)

## Performance Considerations
- Health Checks:
  - Each call performs a single Redis PING. Keep polling intervals between 5–10 seconds for most environments.
- Stats Retrieval:
  - Uses SCAN with COUNT to iterate keys and HGETALL to read fields. Latency grows with the number of unique client keys.
  - Consider batching or limiting the scope if you need to segment metrics by namespace.
- Caching Strategies:
  - In-process cache: Maintain a short-lived snapshot of stats refreshed at a fixed cadence (e.g., every 2–5 seconds). Serve cached results to reduce Redis load.
  - Reverse proxy cache: Add a cache layer (e.g., Nginx or Envoy) with TTL for /stats responses. Ensure cache keys are stable and do not leak sensitive information.
  - Stale-while-revalidate: Serve slightly stale stats while refreshing in the background to improve perceived responsiveness.
- Concurrency:
  - Stats recording is fire-and-forget to avoid blocking request paths. This design minimizes latency but means stats may lag slightly behind real-time.
- Scaling:
  - With many instances, consider aggregating stats centrally or sharding by client_key prefix to reduce per-instance Redis load.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common Issues:
- Health Check Failing:
  - Symptom: 5xx response from GET /health.
  - Causes: Redis unreachable, authentication failure, or network issues.
  - Actions: Verify REDIS_URL, ensure Redis is reachable from the service host, and check credentials.
- Stats Endpoint Slow or Timeouts:
  - Symptom: GET /stats takes long or times out.
  - Causes: Large number of client keys causing heavy SCAN/HGETALL workloads.
  - Actions: Reduce polling frequency, implement caching, or partition keys to limit scan scope.
- Missing or Stale Stats:
  - Symptom: Stats not appearing or delayed.
  - Causes: Fire-and-forget recording may drop events under Redis errors; keys expire after a fixed TTL.
  - Actions: Monitor warnings in logs, verify Redis availability, and adjust TTL if necessary.

Error Mapping:
- AppError variants map to specific HTTP statuses:
  - Redis errors -> 500 Internal Server Error
  - Pool errors -> 503 Service Unavailable
  - Not found -> 404 Not Found
  - Validation -> 400 Bad Request
  - Internal -> 500 Internal Server Error

Operational Tips:
- Use instance_id from GET /health to correlate logs and metrics per instance.
- Track deny rates from GET /stats to detect throttling spikes.
- Integrate health checks into orchestrators (Kubernetes liveness/readiness probes) and load balancer health monitors.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)

## Conclusion
The monitoring endpoints provide essential observability primitives:
- GET /health offers a lightweight liveness probe with instance identification.
- GET /stats delivers aggregated per-client usage metrics backed by Redis.
- GET /dashboard presents a user-friendly interface that continuously updates using /stats.

For production use, combine these endpoints with appropriate polling intervals, optional caching layers, and alerting rules based on deny rates and health failures. This approach supports robust service orchestration, load balancer health checks, and operational monitoring without imposing significant overhead.