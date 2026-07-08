# Testing and Quality Assurance

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [config.rs](file://src/config.rs)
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
9. [Conclusion](#conclusion)
10. [Appendices](#appendices)

## Introduction
This document defines the testing and quality assurance strategy for a distributed rate limiting service built with Rust and Axum, backed by Redis. It covers unit testing strategies for core components (algorithms, configuration validation, error handling), integration tests for Redis interactions, end-to-end API tests, load testing using K6, best practices for distributed systems, CI/CD pipelines, performance regression testing, capacity planning, realistic test data creation, and mocking external dependencies.

The service exposes endpoints to configure client rate limits, evaluate requests against configured policies, report health, and collect per-client statistics. Rate limiting logic is implemented via Lua scripts executed atomically in Redis for both token bucket and sliding window algorithms.

## Project Structure
The project is organized into modules:
- Application entrypoint and routing setup
- Configuration and error modeling
- HTTP handlers for admin, evaluation, health, stats, and dashboard
- Core rate limiter implementation using Redis Lua scripts
- Statistics collector with fire-and-forget recording
- Lua scripts implementing atomic algorithms
- Load test script for K6
- Build manifest defining dependencies and release profile

```mermaid
graph TB
subgraph "Application"
A["main.rs"]
B["handlers.rs"]
C["config.rs"]
D["models.rs"]
E["stats.rs"]
F["rate_limit.rs"]
end
subgraph "Redis Layer"
G["token_bucket.lua"]
H["sliding_window.lua"]
end
subgraph "UI"
I["dashboard.html"]
end
subgraph "Testing"
J["load_test.js"]
end
A --> B
A --> F
A --> E
B --> F
B --> E
F --> G
F --> H
B --> I
J --> A
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)
- [load_test.js:1-143](file://load_test.js#L1-L143)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- AppState holds shared state including the rate limiter, stats collector, and instance identifier.
- AppConfig reads environment variables for Redis URL, server address, and instance ID.
- AppError models typed errors and maps them to HTTP responses.
- Handlers implement REST endpoints for configuration, evaluation, health, stats, and dashboard.
- RateLimiter encapsulates algorithm execution via Redis Lua scripts and config persistence/retrieval.
- StatsCollector records request/deny counts asynchronously and provides aggregated stats via SCAN.
- Lua scripts implement atomic token bucket and sliding window algorithms.
- Dashboard HTML renders live stats from the /stats endpoint.

Key responsibilities:
- Validation and configuration management
- Atomic rate limit decisions
- Asynchronous metrics collection
- Health checks and observability

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [config.rs:6-57](file://src/config.rs#L6-L57)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [rate_limit.rs:6-96](file://src/rate_limit.rs#L6-L96)
- [stats.rs:6-109](file://src/stats.rs#L6-L109)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [dashboard.html:1-163](file://src/dashboard.html#L1-L163)

## Architecture Overview
The system follows a layered architecture:
- HTTP layer (Axum) routes requests to handlers
- Business logic layer (RateLimiter, StatsCollector) interacts with Redis
- Persistence layer (Redis) stores configs, rate limit state, and stats
- Observability layer includes structured logging and a web dashboard

```mermaid
sequenceDiagram
participant Client as "Client"
participant Axum as "Axum Router"
participant Handler as "Handlers"
participant Limiter as "RateLimiter"
participant Stats as "StatsCollector"
participant Redis as "Redis"
Client->>Axum : GET /evaluate?client_key=...
Axum->>Handler : evaluate(params)
Handler->>Limiter : get_config(client_key)
Limiter->>Redis : GET config : {client_key}
Redis-->>Limiter : ClientConfig JSON
Limiter-->>Handler : ClientConfig
Handler->>Limiter : evaluate(ClientConfig)
Limiter->>Redis : Execute Lua (Token Bucket or Sliding Window)
Redis-->>Limiter : {allowed, remaining, reset}
Limiter-->>Handler : RateLimitResult
Handler->>Stats : record(client_key, allowed)
Stats->>Redis : HINCRBY stats : {client_key} ...
Handler-->>Client : 200/429 + headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:40-94](file://src/rate_limit.rs#L40-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Unit Testing Strategy

#### Configuration and Error Handling
- Validate that AppConfig loads defaults when environment variables are missing and overrides when provided.
- Verify AppError mapping to correct HTTP status codes and JSON bodies for each variant.
- Test edge cases such as invalid URLs or malformed instances.

Recommended tests:
- Environment variable precedence and default values
- Error response shape and status code mapping
- Missing required fields in configuration payloads

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)
- [config.rs:26-57](file://src/config.rs#L26-L57)

#### Rate Limiting Algorithms
- Token bucket:
  - Ensure tokens refill proportionally to elapsed time and cap at limit.
  - Verify initial state initialization and TTL behavior.
  - Confirm atomicity guarantees via Lua script execution.
- Sliding window:
  - Validate window cleanup and count accuracy.
  - Check TTL expiration aligned with window duration.
  - Confirm unique member generation prevents duplicates.

Recommended tests:
- Boundary conditions (limit reached, zero tokens, exact refill timing)
- Time-based behaviors using deterministic timestamps
- Concurrency safety under parallel calls to the same key

**Section sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

#### Configuration Validation in Handlers
- Enforce positive limits and algorithm-specific parameters:
  - Token bucket requires refill_rate > 0
  - Sliding window requires window_seconds > 0
- Return appropriate validation errors for invalid inputs.

Recommended tests:
- Valid configurations accepted and persisted
- Invalid configurations rejected with descriptive messages
- Mixed algorithm scenarios across multiple clients

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)

#### Error Handling and Response Mapping
- Map Redis and pool errors to internal/server unavailable responses.
- Ensure NotFound returns proper status and message.
- Validate JSON body structure for error responses.

Recommended tests:
- Simulated Redis failures and connection pool exhaustion
- Non-existent client keys
- Malformed JSON payloads

**Section sources**
- [config.rs:26-57](file://src/config.rs#L26-L57)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)

#### Stats Collector Behavior
- Fire-and-forget recording should not block request paths.
- Aggregation via SCAN must handle large datasets without blocking.
- Expiration of stats keys should be respected.

Recommended tests:
- Async recording reliability under high throughput
- SCAN pagination correctness and completeness
- Expired key behavior and recovery

**Section sources**
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [stats.rs:61-109](file://src/stats.rs#L61-L109)

### Integration Testing Approach

#### Redis Interactions
- Use an embedded or test Redis instance isolated from production.
- Seed test data for client configurations and pre-populate rate limit states.
- Assert Redis keys and hashes after operations (configs, ratelimit keys, stats).

Suggested patterns:
- Setup/teardown hooks to clear keyspace between tests
- Deterministic time injection for Lua scripts where possible
- Connection pool size constraints to simulate resource pressure

**Section sources**
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [stats.rs:61-109](file://src/stats.rs#L61-L109)

#### End-to-End API Testing
- Exercise full flows: configure client, evaluate requests, check headers, verify stats.
- Validate response headers X-RateLimit-Limit, X-RateLimit-Remaining, X-RateLimit-Reset.
- Confirm health endpoint returns instance_id and status ok.

Suggested patterns:
- Sequential scenario tests covering happy path and error paths
- Parallel request bursts to validate concurrency and consistency
- Assertions on deny rates and header presence

**Section sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)

### Load Testing Framework Using K6

#### Script Overview
- Configures two clients: token bucket and sliding window.
- Performs burst testing with constant VUs over a fixed duration.
- Validates health across multiple instances and round-robin distribution.
- Records custom metrics for allowed and denied requests.
- Verifies stats endpoint captures recorded data.

Key features:
- Scenario definition with thresholds for latency and failure rate
- Distributed mode support via comma-separated BASE_URLS
- Summary reporting with stdout JSON output

```mermaid
flowchart TD
Start(["K6 setup()"]) --> HealthCheck["GET /health on primary"]
HealthCheck --> MultiInstance{"Multiple instances?"}
MultiInstance --> |Yes| HealthAll["GET /health on all instances"]
MultiInstance --> |No| ConfigureClients["POST /admin/config (token bucket)"]
HealthAll --> ConfigureClients
ConfigureClients --> ConfigureSW["POST /admin/config (sliding window)"]
ConfigureSW --> DefaultLoop["default(): GET /evaluate?client_key=test_client"]
DefaultLoop --> CheckHeaders["Validate 200/429 and headers"]
CheckHeaders --> RecordMetrics["Increment allowed/denied counters"]
RecordMetrics --> HandleSummary["handleSummary(): aggregate and print results"]
HandleSummary --> End(["Exit"])
```

**Diagram sources**
- [load_test.js:34-87](file://load_test.js#L34-L87)
- [load_test.js:89-107](file://load_test.js#L89-L107)
- [load_test.js:109-143](file://load_test.js#L109-L143)

#### Test Scenario Creation
- Define scenarios for burst, ramp-up, and steady-state traffic.
- Introduce mixed algorithms by configuring both token bucket and sliding window clients.
- Use multiple instances to distribute load and verify consistent behavior.

#### Performance Benchmarking
- Set thresholds for p95 latency and zero failure rate.
- Monitor custom metrics for allowed vs denied ratios.
- Compare results across different limits and refill/window settings.

#### Result Analysis
- Inspect summary output for total requests, allowed, denied, and effective rate limit adherence.
- Cross-check stats endpoint for recorded counts per client.
- Identify anomalies such as excessive denials or unexpected latency spikes.

**Section sources**
- [load_test.js:9-21](file://load_test.js#L9-L21)
- [load_test.js:23-32](file://load_test.js#L23-L32)
- [load_test.js:34-87](file://load_test.js#L34-L87)
- [load_test.js:89-107](file://load_test.js#L89-L107)
- [load_test.js:109-143](file://load_test.js#L109-L143)

### Best Practices for Distributed Systems Testing

#### Concurrent Request Simulation
- Use K6 VUs to simulate concurrent users hitting the same client key.
- Validate atomicity of Lua scripts under contention.
- Ensure no race conditions in token consumption or window counting.

#### Redis Stress Testing
- Increase VU count and duration to stress Redis connections and memory.
- Observe TTL behavior and eviction policies.
- Measure impact of SCAN queries on overall latency.

#### Consistency Across Instances
- Round-robin requests across instances to ensure shared Redis state consistency.
- Verify identical rate limit outcomes regardless of instance handling the request.

[No sources needed since this section provides general guidance]

### Continuous Integration and Automated Pipelines

#### Pipeline Stages
- Lint and format checks
- Compile and run unit tests
- Spin up Redis and run integration tests
- Execute K6 load tests with thresholds
- Publish artifacts and test reports

#### Quality Gates
- Fail on threshold breaches (latency, failure rate)
- Require minimum coverage for critical modules
- Block merges if Redis connectivity or Lua script execution fails

#### Artifacts and Reporting
- Store K6 JSON summaries and dashboards
- Archive logs for failed runs
- Track trends in latency and denial rates over time

[No sources needed since this section provides general guidance]

### Performance Regression Testing and Capacity Planning

#### Regression Testing
- Baseline performance with known workloads and limits.
- Re-run benchmarks after changes; alert on regressions beyond tolerance.
- Include mixed algorithm tests to detect cross-feature impacts.

#### Capacity Planning
- Determine max sustainable VUs before p95 latency exceeds thresholds.
- Model Redis CPU/memory usage under peak load.
- Plan horizontal scaling based on observed per-instance throughput.

[No sources needed since this section provides general guidance]

### Realistic Test Data and Mocking External Dependencies

#### Realistic Test Data
- Generate diverse client keys with varied limits and algorithms.
- Pre-seed Redis with historical stats and active rate limit keys.
- Create edge-case configurations (minimal limits, large windows, high refill rates).

#### Mocking External Dependencies
- For unit tests, mock Redis pool and Lua script invocations to isolate logic.
- For handler tests, stub RateLimiter and StatsCollector interfaces.
- For integration tests, use a real Redis instance but control dataset and TTLs.

[No sources needed since this section provides general guidance]

## Dependency Analysis

```mermaid
classDiagram
class AppState {
+limiter : Arc~RateLimiter~
+stats : Arc~StatsCollector~
+instance_id : String
}
class RateLimiter {
-pool : Pool
-token_bucket_script : Script
-sliding_window_script : Script
+new(pool)
+save_config(config)
+get_config(client_key)
+evaluate(config)
+pool()
}
class StatsCollector {
-pool : Pool
+new(pool)
+record(client_key, allowed)
+get_all_stats()
}
class Handlers {
+configure_client()
+evaluate()
+health_check()
+get_stats()
+dashboard()
}
class Models {
<<enum>> AlgorithmType
<<struct>> ClientConfig
<<struct>> EvaluateParams
<<struct>> RateLimitResult
<<struct>> ClientStats
}
class Config {
<<struct>> AppConfig
<<enum>> AppError
}
AppState --> RateLimiter : "uses"
AppState --> StatsCollector : "uses"
Handlers --> RateLimiter : "calls"
Handlers --> StatsCollector : "records"
Handlers --> Models : "serializes/deserializes"
RateLimiter --> Models : "consumes"
StatsCollector --> Models : "produces"
Config --> Handlers : "error mapping"
```

**Diagram sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [rate_limit.rs:6-96](file://src/rate_limit.rs#L6-L96)
- [stats.rs:6-109](file://src/stats.rs#L6-L109)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:6-57](file://src/config.rs#L6-L57)

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [rate_limit.rs:6-96](file://src/rate_limit.rs#L6-L96)
- [stats.rs:6-109](file://src/stats.rs#L6-L109)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [config.rs:6-57](file://src/config.rs#L6-L57)

## Performance Considerations
- Prefer Lua scripts for atomic operations to avoid race conditions and reduce network round-trips.
- Tune Redis connection pool sizes to match expected concurrency.
- Monitor SCAN performance and consider partitioning stats keys if datasets grow large.
- Use PEXPIRE and EXPIRE judiciously to balance memory usage and data freshness.
- Profile release builds with optimized profiles to capture true production performance.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide

Common issues and diagnostics:
- Redis connectivity failures:
  - Health endpoint uses PING to verify connectivity; failures indicate pool or Redis issues.
  - AppError maps Redis and pool errors to appropriate HTTP statuses.
- Misconfigured clients:
  - Validation errors return BAD_REQUEST with descriptive messages.
  - Ensure algorithm-specific parameters are present and positive.
- Stats not appearing:
  - Stats recording is asynchronous; allow brief delay before querying /stats.
  - Verify SCAN matches and key expiration policies.

Operational tips:
- Enable structured logging to trace request flows and Lua script invocations.
- Use the dashboard to monitor real-time stats and identify anomalies.
- In distributed mode, confirm round-robin distribution and consistent Redis state.

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [config.rs:26-57](file://src/config.rs#L26-L57)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [dashboard.html:116-160](file://src/dashboard.html#L116-L160)

## Conclusion
A robust QA strategy for this rate limiting service combines targeted unit tests, comprehensive integration tests against Redis, end-to-end API validations, and rigorous load testing with K6. By enforcing quality gates in CI, monitoring performance regressions, and planning capacity based on empirical benchmarks, teams can maintain reliable, scalable rate limiting behavior across distributed deployments.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### API Reference for Testing
- POST /admin/config
  - Purpose: Configure client rate limiting policy
  - Inputs: ClientConfig JSON
  - Outputs: Status OK or validation error
- GET /evaluate
  - Purpose: Evaluate request against configured policy
  - Query params: client_key
  - Outputs: 200 or 429 with rate limit headers
- GET /health
  - Purpose: Health check
  - Outputs: Status ok and instance_id
- GET /stats
  - Purpose: Retrieve aggregated stats
  - Outputs: Array of ClientStats
- GET /dashboard
  - Purpose: Serve dashboard UI
  - Outputs: HTML page

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [handlers.rs:89-92](file://src/handlers.rs#L89-L92)

### K6 Configuration Notes
- Scenarios: constant-vus with defined VUs and duration
- Thresholds: p95 latency and zero failure rate
- Distributed mode: BASE_URLS environment variable supports multiple instances
- Custom metrics: allowed_requests, denied_requests
- Summary: stdout JSON for automation and analysis

**Section sources**
- [load_test.js:9-21](file://load_test.js#L9-L21)
- [load_test.js:23-32](file://load_test.js#L23-L32)
- [load_test.js:109-143](file://load_test.js#L109-L143)