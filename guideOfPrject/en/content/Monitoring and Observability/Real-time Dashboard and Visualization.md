# Real-time Dashboard and Visualization

<cite>
**Referenced Files in This Document**
- [dashboard.html](file://src/dashboard.html)
- [handlers.rs](file://src/handlers.rs)
- [stats.rs](file://src/stats.rs)
- [main.rs](file://src/main.rs)
- [models.rs](file://src/models.rs)
- [config.rs](file://src/config.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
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
This document explains the real-time monitoring dashboard for the rate limiter service. It covers how the HTML dashboard displays live statistics, client usage patterns, and rate limiting effectiveness metrics. It also documents the integration between the dashboard UI and the /stats API endpoint, the responsive design, real-time update mechanism, customization options, filtering by client key, export capabilities, embedding guidance, and how to create custom visualization components.

## Project Structure
The project is a Rust-based HTTP server using Axum with Redis-backed rate limiting and stats collection. The dashboard is served as a static HTML page that polls an API endpoint for live data.

```mermaid
graph TB
subgraph "Server"
A["main.rs<br/>Routes & App State"] --> B["handlers.rs<br/>HTTP handlers"]
B --> C["stats.rs<br/>StatsCollector"]
B --> D["rate_limit.rs<br/>RateLimiter"]
C --> E["Redis (deadpool-redis)"]
D --> E
end
subgraph "Client"
F["dashboard.html<br/>UI + polling"] --> G["/stats API"]
end
G --> B
B --> C
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:82-91](file://src/handlers.rs#L82-L91)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)

## Core Components
- Dashboard UI: Serves a single-page HTML dashboard that renders per-client request counts, allowed/denied totals, and deny percentage. It polls the /stats endpoint every few seconds to refresh data.
- Stats API (/stats): Returns a JSON array of per-client statistics collected in Redis.
- Stats Collector: Records request and denial counters asynchronously in Redis and reads them via SCAN for non-blocking enumeration.
- Rate Limiter Integration: Each evaluation increments counters based on whether the request was allowed or denied.

Key responsibilities:
- UI rendering and real-time updates
- Data retrieval from Redis
- Asynchronous recording of metrics without blocking request paths
- Error handling and user feedback

**Section sources**
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)
- [handlers.rs:82-91](file://src/handlers.rs#L82-L91)
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)

## Architecture Overview
The dashboard fetches live data from the server’s /stats endpoint. The server aggregates per-client metrics stored in Redis and returns them as JSON. The UI updates the table and timestamp automatically.

```mermaid
sequenceDiagram
participant Browser as "Browser"
participant UI as "dashboard.html"
participant Server as "Axum Server"
participant Handler as "handlers : : get_stats"
participant Stats as "StatsCollector"
participant Redis as "Redis"
Browser->>UI : Open /dashboard
UI->>Server : GET /stats (every N ms)
Server->>Handler : Route to get_stats()
Handler->>Stats : get_all_stats()
Stats->>Redis : SCAN "stats : *"
Redis-->>Stats : Keys
Stats->>Redis : HGETALL per key
Redis-->>Stats : {requests, denied}
Stats-->>Handler : Vec<ClientStats>
Handler-->>UI : JSON array
UI->>UI : Render table + timestamp
```

**Diagram sources**
- [handlers.rs:82-91](file://src/handlers.rs#L82-L91)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

## Detailed Component Analysis

### Dashboard UI (dashboard.html)
- Live badge and last-updated timestamp indicate connection status and refresh time.
- Displays a table with columns: Client Key, Total Requests, Allowed, Denied, Deny Rate.
- Uses periodic polling to refresh data and shows an error banner when fetching fails.
- Responsive layout uses CSS variables and flexbox; dark theme with monospace font.

Real-time update mechanism:
- Polls /stats at a fixed interval.
- On success, renders rows and updates the timestamp.
- On failure, shows an error banner.

Customization options:
- Adjust POLL_INTERVAL_MS to change refresh frequency.
- Modify CSS styles for colors, fonts, spacing, and layout.
- Extend the table with additional columns by updating render logic.

Filtering by client key:
- Currently not implemented. You can add a text input and filter the rendered rows client-side before insertion into the DOM.

Export functionality:
- Not implemented. You can add a button to serialize the current dataset to CSV or JSON and trigger a download.

Embedding in external systems:
- Serve the dashboard under /dashboard and embed it via iframe or integrate its content into your app shell.
- Ensure CORS is configured if loading from a different origin.

Creating custom visualization components:
- Replace the table with chart libraries (e.g., Chart.js, D3) by modifying the render function.
- Keep the polling loop intact and feed new data into your chart instances.

**Section sources**
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)

### Stats API Endpoint (/stats)
- Route definition serves the handler that collects and returns all client stats.
- Response format is a JSON array of objects with fields: client_key, requests, denied.

Data model:
- ClientStats includes client_key, requests, denied.

Error handling:
- Errors are converted to appropriate HTTP responses with JSON bodies.

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:82-91](file://src/handlers.rs#L82-L91)
- [models.rs:33-38](file://src/models.rs#L33-L38)
- [config.rs:44-56](file://src/config.rs#L44-L56)

### Stats Collector (stats.rs)
- record(client_key, allowed): Fire-and-forget async increment of requests and optionally denied counters in Redis hash keys named stats:{client_key}. Also sets TTL to expire stale entries.
- get_all_stats(): Scans Redis for all stats:* keys and retrieves their fields to build a list of ClientStats.

Complexity considerations:
- record is O(1) per call and non-blocking due to tokio spawn.
- get_all_stats uses SCAN with COUNT to avoid blocking the server while enumerating keys.

Optimization opportunities:
- Batch HINCRBY operations where possible.
- Use pipeline for multiple commands during read.
- Tune SCAN COUNT based on expected number of clients.

**Section sources**
- [stats.rs:15-58](file://src/stats.rs#L15-L58)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)

### Rate Limiting Integration
- evaluate handler records stats after evaluating the rate limit decision.
- StatsCollector.record is invoked with the client_key and result.allowed flag.

Flow:
- Request arrives -> evaluate config -> compute allowance -> record stats -> return response.

**Section sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)

### Rate Limit Algorithms (Lua Scripts)
- Token Bucket: Maintains tokens and refill over time; allows up to burst capacity.
- Sliding Window: Tracks timestamps within a window and enforces limits.

These scripts influence allowed/denied outcomes which drive the stats recorded by the collector.

**Section sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Dependency Analysis
High-level dependencies relevant to the dashboard:
- Axum routes expose /dashboard and /stats.
- Handlers depend on AppState containing StatsCollector and RateLimiter.
- StatsCollector depends on Redis via deadpool-redis.
- UI depends on /stats JSON schema.

```mermaid
graph LR
UI["dashboard.html"] --> |fetch| API["/stats"]
API --> Handler["handlers::get_stats"]
Handler --> Stats["StatsCollector.get_all_stats"]
Stats --> Redis["Redis SCAN/HGETALL"]
Handler --> Models["models::ClientStats"]
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:82-91](file://src/handlers.rs#L82-L91)
- [stats.rs:60-107](file://src/stats.rs#L60-L107)
- [models.rs:33-38](file://src/models.rs#L33-L38)

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [models.rs:1-39](file://src/models.rs#L1-L39)

## Performance Considerations
- Polling interval: The default interval balances freshness and load. Increase it to reduce server pressure.
- Redis SCAN: Using SCAN avoids blocking the server; tune COUNT to match expected client cardinality.
- Asynchronous recording: Stats are recorded fire-and-forget to minimize latency impact on request paths.
- Memory and TTL: Stats keys have TTL to prevent unbounded growth.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and resolutions:
- Dashboard shows “Failed to fetch stats”:
  - Verify /stats is reachable and returns JSON.
  - Check network connectivity and CORS if embedded cross-origin.
- No client data displayed:
  - Ensure evaluate calls are made so stats are recorded.
  - Confirm Redis is running and accessible.
- Stale or missing stats:
  - Check Redis key expiration settings and ensure keys are being set.
- High latency on /stats:
  - Reduce number of clients or tune SCAN COUNT.
  - Consider batching or caching strategies if necessary.

Operational checks:
- Health endpoint confirms Redis connectivity and instance identity.
- Logs include warnings for failed Redis operations in stats recording.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [stats.rs:49-57](file://src/stats.rs#L49-L57)
- [config.rs:44-56](file://src/config.rs#L44-L56)

## Conclusion
The dashboard provides a simple yet effective view of rate limiting effectiveness across clients. It integrates cleanly with the backend via a lightweight JSON API and leverages Redis for scalable, low-latency metrics collection. With minimal changes, you can extend the UI with advanced visualizations, filtering, and export features tailored to your operational needs.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### API Reference: /stats
- Method: GET
- Path: /stats
- Response: JSON array of ClientStats objects
  - Fields:
    - client_key: string
    - requests: integer
    - denied: integer
- Status codes:
  - 200 OK on success
  - Other codes on errors (see AppError mapping)

**Section sources**
- [handlers.rs:82-91](file://src/handlers.rs#L82-L91)
- [models.rs:33-38](file://src/models.rs#L33-L38)
- [config.rs:44-56](file://src/config.rs#L44-L56)

### Configuration Options
- Environment variables:
  - REDIS_URL: Redis connection URL
  - SERVER_ADDR: Server bind address
  - INSTANCE_ID: Unique instance identifier
- Defaults are applied if environment variables are not set.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)

### Dependencies
- Axum for HTTP routing and handlers
- Redis and deadpool-redis for connection pooling and Lua script execution
- Serde for serialization/deserialization
- Tracing for logging

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)