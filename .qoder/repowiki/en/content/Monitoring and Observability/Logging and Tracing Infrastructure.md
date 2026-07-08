# Logging and Tracing Infrastructure

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [Cargo.toml](file://Cargo.toml)
- [handlers.rs](file://src/handlers.rs)
- [config.rs](file://src/config.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
- [models.rs](file://src/models.rs)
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
This document describes the logging and tracing infrastructure implemented with the Rust tracing framework. It explains how structured logs are emitted, where warnings are used for degraded operations, and how to extend the system with trace context propagation across async operations and distributed requests. It also provides guidance on log aggregation, rotation strategies, and integration with external systems such as ELK or CloudWatch, along with examples of custom loggers and performance considerations for production.

## Project Structure
The application is an Axum-based HTTP service that uses tracing for logging and tracing-subscriber for formatting output. The current implementation initializes a default console subscriber and emits info-level logs at startup and shutdown, plus warning-level logs when background stats recording fails.

```mermaid
graph TB
A["src/main.rs"] --> B["src/handlers.rs"]
A --> C["src/config.rs"]
A --> D["src/rate_limit.rs"]
A --> E["src/stats.rs"]
D --> F["src/scripts/token_bucket.lua"]
D --> G["src/scripts/sliding_window.lua"]
E --> H["Redis (external)"]
B --> I["Axum Router"]
I --> J["HTTP Endpoints"]
```

**Diagram sources**
- [main.rs:20-58](file://src/main.rs#L20-L58)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)

**Section sources**
- [main.rs:20-58](file://src/main.rs#L20-L58)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- Tracing initialization: The application initializes the default console subscriber early in main, enabling structured logs via the tracing macros.
- Info-level logs: Startup and graceful shutdown emit info-level messages with contextual fields like server address and instance identifier.
- Warning-level logs: Background stats recording uses warn-level logs to report Redis connection and command failures without blocking request paths.
- Error handling: Application errors are modeled and converted into HTTP responses; these can be enriched with tracing events for consistent error context.

Key usage points:
- Subscriber initialization and startup/shutdown info logs
- Warning logs for non-fatal background failures

**Section sources**
- [main.rs:21-29](file://src/main.rs#L21-L29)
- [main.rs:52-66](file://src/main.rs#L52-L66)
- [stats.rs:49-55](file://src/stats.rs#L49-L55)
- [config.rs:26-56](file://src/config.rs#L26-L56)

## Architecture Overview
At runtime, the tracing subsystem is initialized once and then used throughout the process. Logs flow from business logic and background tasks to the configured subscriber. Currently, the subscriber writes to stdout/stderr in a human-readable format.

```mermaid
sequenceDiagram
participant Main as "main.rs"
participant Sub as "tracing-subscriber"
participant Handler as "handlers.rs"
participant Limiter as "rate_limit.rs"
participant Stats as "stats.rs"
participant Redis as "Redis"
Main->>Sub : Initialize fmt subscriber
Main->>Main : Load config and create services
Main->>Sub : Emit info("Starting...")
Main->>Handler : Serve HTTP routes
Handler->>Limiter : Evaluate rate limit
Limiter->>Redis : Execute Lua scripts
Handler-->>Main : Response
Stats->>Stats : Spawn background task
Stats->>Redis : Increment counters
Stats->>Sub : Emit warn on failure
Main->>Sub : Emit info("Shutting down...")
```

**Diagram sources**
- [main.rs:21-58](file://src/main.rs#L21-L58)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

## Detailed Component Analysis

### Tracing Initialization and Lifecycle Logging
- Subscriber setup: The default console formatter is initialized at process start.
- Startup logging: An info event includes server address and instance ID for easy identification in multi-instance deployments.
- Graceful shutdown: An info event signals shutdown completion.

Recommendations:
- Add structured fields (e.g., instance_id, version, environment) to all lifecycle events.
- Use debug/trace levels for verbose development-only details.

**Section sources**
- [main.rs:21-29](file://src/main.rs#L21-L29)
- [main.rs:52-66](file://src/main.rs#L52-L66)

### Structured Logging Patterns
Current patterns:
- Simple message strings with positional arguments for info logs.
- Warning logs include key identifiers and error messages for degraded operations.

Recommended patterns:
- Prefer structured fields over formatted strings to enable filtering and aggregation.
- Include stable keys such as client_key, algorithm, endpoint, method, status_code, latency_ms, correlation_id, span_id.
- Avoid including sensitive data (tokens, secrets, PII).

Example patterns (paths only):
- Startup info with structured fields: [main.rs:24-29](file://src/main.rs#L24-L29)
- Warning on background failure: [stats.rs:49-55](file://src/stats.rs#L49-L55)

**Section sources**
- [main.rs:24-29](file://src/main.rs#L24-L29)
- [stats.rs:49-55](file://src/stats.rs#L49-L55)

### Error Logging with Context
Error modeling:
- Centralized error types map to appropriate HTTP statuses and messages.

Enhancement opportunities:
- Wrap critical errors with tracing::error! events carrying context (endpoint, client_key, stack traces if needed).
- Ensure error responses do not leak internal details while preserving enough context for diagnostics.

References:
- Error enum and response mapping: [config.rs:26-56](file://src/config.rs#L26-L56)

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)

### Warning Levels for Degraded Operations
Background stats recording:
- Uses fire-and-forget tasks to avoid blocking request paths.
- Emits warn-level logs when Redis operations fail, ensuring visibility without impacting latency.

Guidance:
- Keep warn logs actionable and concise.
- Include identifiers (e.g., key, operation) to correlate issues.

Reference:
- Background recording and warnings: [stats.rs:16-58](file://src/stats.rs#L16-L58)

**Section sources**
- [stats.rs:16-58](file://src/stats.rs#L16-L58)

### Debug and Trace Logging for Development
- Use debug! for detailed state dumps during development.
- Use trace! for high-frequency, low-cost events (e.g., per-request micro-events).
- Control verbosity via subscriber filters in development vs. production.

[No sources needed since this section provides general guidance]

### Trace ID Propagation Across Async and Distributed Requests
Current state:
- No explicit trace context propagation is implemented yet.

Suggested approach:
- Generate a correlation_id at the entrypoint (middleware) and attach it to the tracing span for each request.
- Propagate correlation_id across async tasks and Redis calls by including it in structured logs.
- For distributed scenarios, propagate headers (e.g., X-Correlation-ID) between services.

Implementation pointers:
- Create a middleware layer to extract or generate correlation_id and set it as a field on the active span.
- Attach correlation_id to all subsequent logs and metrics.

[No sources needed since this section proposes enhancements not present in code]

### Log Aggregation Setup
- Console output: By default, logs go to stdout/stderr. Container orchestrators can capture these streams.
- JSON formatting: Switch to a JSON-formatted subscriber to facilitate parsing by collectors.
- Filtering: Configure level filters per module or component to reduce noise in production.

Integration targets:
- ELK Stack: Ship JSON logs to Filebeat/Fluent Bit -> Elasticsearch.
- CloudWatch: Use AWS FireLens or Fluent Bit to forward logs to CloudWatch Logs.

[No sources needed since this section provides general guidance]

### Log Rotation Strategies
- OS-level rotation: Use systemd journalctl or container runtime log drivers with size/time limits.
- Application-level rotation: Integrate a rotating file sink behind the subscriber if writing to files directly.
- Best practice: Let the platform handle rotation and forwarding rather than implementing in-app.

[No sources needed since this section provides general guidance]

### Integration with External Logging Systems
- ELK: Forward JSON logs via Filebeat/Fluent Bit to Elasticsearch; visualize with Kibana.
- CloudWatch: Use FireLens or Fluent Bit to stream logs to CloudWatch Logs; use Insights for queries.
- OpenTelemetry: If adopting OTel, export spans/logs to compatible backends.

[No sources needed since this section provides general guidance]

### Custom Loggers and Enrichers
Patterns:
- Build a custom subscriber layer to enrich logs with common metadata (instance_id, region, version).
- Implement a filter layer to drop noisy events in production.
- Provide a test-friendly subscriber for deterministic testing.

[No sources needed since this section provides general guidance]

### Performance Impact Considerations
- Keep log volume reasonable in production; prefer warn/error/info with selective debug/trace.
- Avoid expensive serialization in hot paths; defer heavy computations until needed.
- Use fire-and-forget for non-critical telemetry (as seen in stats recording).
- Tune subscriber buffers and batch sizes when integrating with sinks.

[No sources needed since this section provides general guidance]

## Dependency Analysis
The project depends on tracing and tracing-subscriber for logging/tracing facilities. The subscriber currently uses the default formatter.

```mermaid
graph LR
App["Application (src/*.rs)"] --> T["tracing"]
App --> TS["tracing-subscriber"]
TS --> Core["tracing-core"]
TS --> LogBridge["tracing-log"]
```

**Diagram sources**
- [Cargo.toml:15-16](file://Cargo.toml#L15-L16)

**Section sources**
- [Cargo.toml:15-16](file://Cargo.toml#L15-L16)

## Performance Considerations
- Subscriber overhead: Default fmt subscriber is efficient but still incurs CPU and memory costs. In high-throughput environments, consider JSON subscribers and batching.
- Background tasks: Stats recording is already fire-and-forget to minimize latency impact.
- Structured fields: Prefer lightweight fields; avoid large payloads in hot paths.
- Level filtering: Reduce log volume by raising minimum levels in production.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common areas to inspect:
- Startup and shutdown logs: Confirm instance identity and lifecycle events.
- Background stats failures: Warn logs indicate Redis connectivity or command issues.
- Error responses: Map AppError variants to expected HTTP codes and ensure sufficient context is logged.

Actionable checks:
- Verify subscriber initialization occurs before any logging.
- Validate environment variables for instance identification and addresses.
- Inspect Redis health via health endpoint and review associated warn logs.

**Section sources**
- [main.rs:21-29](file://src/main.rs#L21-L29)
- [main.rs:52-66](file://src/main.rs#L52-L66)
- [stats.rs:49-55](file://src/stats.rs#L49-L55)
- [config.rs:26-56](file://src/config.rs#L26-L56)

## Conclusion
The application uses a minimal but effective logging foundation based on tracing and tracing-subscriber. It emits lifecycle info logs and warns on degraded background operations. To strengthen observability, adopt structured logging consistently, add trace/correlation IDs, integrate a JSON subscriber, and connect to centralized logging systems. These steps will improve debugging, monitoring, and operational reliability in production.

## Appendices

### API Endpoints and Observability Hooks
- Health check: Returns instance identity useful for correlating logs across instances.
- Stats: Exposes aggregated counters for clients.

References:
- Health endpoint: [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- Stats endpoint: [handlers.rs:82-87](file://src/handlers.rs#L82-L87)

**Section sources**
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)