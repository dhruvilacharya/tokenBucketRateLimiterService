# Contribution Guidelines and Standards

<cite>
**Referenced Files in This Document**
- [Cargo.toml](file://Cargo.toml)
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [load_test.js](file://load_test.js)
</cite>

## Table of Contents
1. Introduction
2. Project Structure
3. Core Components
4. Architecture Overview
5. Detailed Component Analysis
6. Dependency Analysis
7. Performance Considerations
8. Troubleshooting Guide
9. Conclusion
10. Appendices

## Introduction
This document defines contribution guidelines and coding standards for the rate limiting service. It covers development workflow, branch management, commit message conventions, pull request processes, Rust coding standards, testing requirements (unit, integration, load), review process, quality gates, acceptance criteria, documentation updates, changelog maintenance, version management, security considerations, dependency management policies, and compatibility requirements. The goal is to ensure consistent, high-quality contributions that are safe, maintainable, and performant.

## Project Structure
The project is a Rust application using Axum for HTTP, Redis with Lua scripts for atomic rate limiting logic, and Tokio for async runtime. Key modules include configuration, HTTP handlers, models, rate limiting core, statistics collection, and embedded Lua scripts. A k6-based load test script is provided for performance validation.

```mermaid
graph TB
subgraph "Application"
main["src/main.rs"]
config_mod["src/config.rs"]
handlers_mod["src/handlers.rs"]
models_mod["src/models.rs"]
rate_limit_mod["src/rate_limit.rs"]
stats_mod["src/stats.rs"]
end
subgraph "Redis Scripts"
tb_lua["src/scripts/token_bucket.lua"]
sw_lua["src/scripts/sliding_window.lua"]
end
subgraph "Build & Test"
cargo["Cargo.toml"]
loadtest["load_test.js"]
end
main --> handlers_mod
main --> config_mod
main --> rate_limit_mod
main --> stats_mod
handlers_mod --> models_mod
rate_limit_mod --> models_mod
rate_limit_mod --> tb_lua
rate_limit_mod --> sw_lua
stats_mod --> models_mod
main --> cargo
loadtest --> main
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [load_test.js:1-143](file://load_test.js#L1-L143)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [main.rs:1-67](file://src/main.rs#L1-L67)

## Core Components
- Application entrypoint and server setup: initializes tracing, loads configuration, creates Redis pool, wires routes, and handles graceful shutdown.
- Configuration: reads environment variables with defaults and provides error types mapped to HTTP responses.
- HTTP handlers: client configuration, evaluation endpoint, health check, stats retrieval, and dashboard serving.
- Models: shared data structures for algorithms, client configuration, evaluation parameters, results, and stats.
- Rate limiter: persists/retrieves client configs and evaluates requests using Redis Lua scripts for token bucket or sliding window algorithms.
- Stats collector: asynchronously records per-client request/denied counts and exposes aggregated stats via SCAN.
- Redis Lua scripts: implement atomic rate limiting logic for token bucket and sliding window strategies.

**Section sources**
- [main.rs:14-58](file://src/main.rs#L14-L58)
- [config.rs:6-24](file://src/config.rs#L6-L24)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [models.rs:3-39](file://src/models.rs#L3-L39)
- [rate_limit.rs:6-96](file://src/rate_limit.rs#L6-L96)
- [stats.rs:6-109](file://src/stats.rs#L6-L109)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Architecture Overview
High-level flow: clients configure rate limits via admin endpoint; evaluate endpoint retrieves client config, executes algorithm via Redis Lua, returns headers and status; stats are recorded asynchronously and exposed via an API.

```mermaid
sequenceDiagram
participant Client as "Client"
participant Server as "Axum Router"
participant Handlers as "Handlers"
participant Limiter as "RateLimiter"
participant Redis as "Redis + Lua"
participant Stats as "StatsCollector"
Client->>Server : POST /admin/config {client_key, algorithm, limit, ...}
Server->>Handlers : configure_client()
Handlers->>Limiter : save_config(config)
Limiter->>Redis : SET config : {client_key} JSON
Redis-->>Limiter : OK
Limiter-->>Handlers : Ok
Handlers-->>Client : 200 OK
Client->>Server : GET /evaluate?client_key=...
Server->>Handlers : evaluate()
Handlers->>Limiter : get_config(client_key)
Limiter->>Redis : GET config : {client_key}
Redis-->>Limiter : JSON config
Limiter->>Redis : invoke Lua (token_bucket|sliding_window)
Redis-->>Limiter : {allowed, remaining, reset}
Limiter-->>Handlers : RateLimitResult
Handlers->>Stats : record(client_key, allowed)
Stats->>Redis : HINCRBY stats : {client_key} ...
Handlers-->>Client : 200/429 + X-RateLimit-* headers
```

**Diagram sources**
- [handlers.rs:13-69](file://src/handlers.rs#L13-L69)
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Development Workflow and Branch Management
- Use feature branches named by type and purpose:
  - feature/<short-description>
  - fix/<short-description>
  - chore/<short-description>
  - docs/<short-description>
  - perf/<short-description>
  - security/<short-description>
- Keep branches small and focused; rebase onto main before PR creation.
- Protect main branch: require passing CI checks, at least one approving review, and up-to-date tests.

### Commit Message Conventions
- Format: type(scope): subject
- Types: feat, fix, chore, docs, perf, refactor, style, test, security
- Scope examples: handlers, rate_limit, stats, config, scripts, build
- Examples:
  - feat(handlers): add validation for refill_rate
  - fix(rate_limit): handle missing config gracefully
  - chore(build): update axum to 0.8
  - perf(stats): optimize SCAN loop
  - docs(readme): add usage examples
  - test(load): increase VU count for burst test
  - security(config): validate env inputs

### Pull Request Process
- Create PR from feature branch to main.
- Ensure all checks pass: build, clippy, tests, load test.
- Include description of changes, rationale, and any migration notes.
- Attach screenshots or logs if UI/dashboard changes are involved.
- Require at least one reviewer approval before merge.

### Rust Coding Standards
- Edition and tooling:
  - Use edition 2021 as defined in the manifest.
  - Run rustfmt and clippy on all changes.
  - Prefer idiomatic Rust patterns and avoid unwrap where Result propagation is clearer.
- Naming conventions:
  - Modules and files: snake_case.
  - Structs and Enums: PascalCase.
  - Functions and methods: snake_case.
  - Constants: UPPER_SNAKE_CASE.
  - Variables: snake_case.
- Error handling:
  - Use thiserror for custom errors and map to HTTP responses consistently.
  - Avoid panics in request paths; return typed errors.
- Async and concurrency:
  - Use tokio for async I/O.
  - For fire-and-forget operations (e.g., stats recording), spawn tasks and log failures without blocking callers.
- Dependencies:
  - Pin major versions and prefer semver-compatible updates.
  - Add only necessary features to minimize binary size.
- Logging and observability:
  - Use tracing for structured logs.
  - Include instance_id and correlation context where helpful.

### Code Formatting Rules
- Enforce formatting with rustfmt.
- Configure clippy rules to catch common issues.
- Pre-commit hooks recommended to auto-format and lint.

### Testing Requirements
- Unit tests:
  - Place tests alongside modules under src with #[cfg(test)] modules.
  - Cover model serialization/deserialization, validation logic, and helper functions.
- Integration tests:
  - Spin up a local Redis instance or use a test container.
  - Validate end-to-end flows: configure client, evaluate, verify headers and status codes, and stats recording.
- Load testing:
  - Use the provided k6 script to simulate bursts and distributed instances.
  - Verify thresholds: latency p95 < 50ms and zero failed requests.
  - Confirm rate limits respected and stats captured.

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [handlers.rs:13-69](file://src/handlers.rs#L13-L69)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [load_test.js:9-21](file://load_test.js#L9-L21)
- [load_test.js:34-87](file://load_test.js#L34-L87)
- [load_test.js:89-107](file://load_test.js#L89-L107)
- [load_test.js:109-142](file://load_test.js#L109-L142)

### Review Process and Quality Gates
- Automated checks:
  - Build succeeds.
  - Clippy passes with no warnings.
  - All unit and integration tests pass.
  - Load test meets thresholds.
- Manual review:
  - Correctness and edge cases considered.
  - Security implications reviewed (input validation, error exposure).
  - Performance impact assessed (Redis roundtrips, Lua complexity).
  - Documentation updated if user-facing behavior changes.
- Acceptance criteria:
  - No regressions in existing endpoints.
  - New features include tests and documentation.
  - Backward compatibility maintained unless explicitly documented.

### Documentation Updates
- Update README when adding new endpoints, configuration options, or deployment steps.
- Document API contracts in comments or separate docs folder.
- Maintain inline code comments for complex logic (especially Lua scripts).

### Changelog Maintenance
- Keep a CHANGELOG.md with sections: Added, Changed, Deprecated, Removed, Fixed, Security.
- Reference PR numbers and scope tags for traceability.

### Version Management
- Follow semantic versioning (MAJOR.MINOR.PATCH).
- Bump version in Cargo.toml upon release.
- Tag releases and publish artifacts accordingly.

### Security Considerations
- Input validation:
  - Reject invalid configurations (e.g., zero limits, missing required fields).
- Error exposure:
  - Do not leak internal stack traces; return sanitized messages.
- Secrets management:
  - Store Redis credentials securely via environment variables or secret managers.
- Lua safety:
  - Keep Lua scripts minimal and deterministic; avoid heavy computation.
- Network security:
  - Bind to appropriate addresses; enforce TLS at reverse proxy layer.

### Dependency Management Policies
- Prefer stable versions and lock dependencies with Cargo.lock.
- Regularly audit dependencies for vulnerabilities.
- Minimize features enabled to reduce attack surface and binary size.

### Compatibility Requirements
- Maintain backward compatibility for API responses and headers.
- Document breaking changes and provide migration guides.
- Ensure Redis protocol compatibility with pinned library versions.

## Dependency Analysis
External dependencies and their roles:
- axum: HTTP framework and routing.
- tokio: async runtime.
- redis and deadpool-redis: Redis client and connection pooling.
- serde and serde_json: serialization/deserialization.
- chrono: time utilities.
- dotenvy: environment variable loading.
- tracing and tracing-subscriber: logging.
- thiserror: error definitions.

```mermaid
graph LR
app["rate-limiter (app)"] --> axum["axum"]
app --> tokio["tokio"]
app --> redis_lib["redis"]
app --> dp_redis["deadpool-redis"]
app --> serde_lib["serde + serde_json"]
app --> chrono_lib["chrono"]
app --> dotenvy_lib["dotenvy"]
app --> tracing_lib["tracing + tracing-subscriber"]
app --> thiserror_lib["thiserror"]
```

**Diagram sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

**Section sources**
- [Cargo.toml:6-17](file://Cargo.toml#L6-L17)

## Performance Considerations
- Use Redis Lua scripts for atomic operations to minimize contention and network overhead.
- Employ connection pooling via deadpool-redis to reduce connection churn.
- Record stats asynchronously to avoid blocking request paths.
- Tune Redis TTLs and key expiration to manage memory usage.
- Monitor p95 latency and adjust thresholds based on workload characteristics.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and resolutions:
- Redis connectivity failures:
  - Verify REDIS_URL and network reachability.
  - Check pool creation and error mapping.
- Validation errors:
  - Ensure required fields are present and positive.
  - Confirm algorithm-specific parameters are set.
- Missing client configuration:
  - Return NOT_FOUND and guide clients to configure before evaluating.
- Stats not updating:
  - Inspect background task logs for Redis errors.
  - Confirm SCAN and HGETALL commands succeed.

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:40-52](file://src/rate_limit.rs#L40-L52)
- [stats.rs:49-57](file://src/stats.rs#L49-L57)

## Conclusion
Adhering to these guidelines ensures consistent, secure, and high-performance contributions. By following the workflow, coding standards, testing requirements, and review process, contributors can deliver reliable features that integrate smoothly with the rate limiting service architecture.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### API Endpoints Summary
- POST /admin/config: Configure client rate limits.
- GET /evaluate: Evaluate request against configured limits.
- GET /health: Health check including instance ID.
- GET /stats: Retrieve aggregated stats across clients.
- GET /dashboard: Serve static dashboard page.

**Section sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)

### Environment Variables
- REDIS_URL: Redis connection URL.
- SERVER_ADDR: Address to bind the server.
- INSTANCE_ID: Unique identifier for the running instance.

**Section sources**
- [config.rs:12-24](file://src/config.rs#L12-L24)

### Load Test Usage
- Execute k6 with default settings or specify multiple instances via BASE_URLS.
- Review summary output for allowed/denied counts and threshold compliance.

**Section sources**
- [load_test.js:9-21](file://load_test.js#L9-L21)
- [load_test.js:23-32](file://load_test.js#L23-L32)
- [load_test.js:34-87](file://load_test.js#L34-L87)
- [load_test.js:89-107](file://load_test.js#L89-L107)
- [load_test.js:109-142](file://load_test.js#L109-L142)