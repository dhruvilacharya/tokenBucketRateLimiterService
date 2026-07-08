# Core Concepts

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [config.rs](file://src/config.rs)
- [handlers.rs](file://src/handlers.rs)
- [models.rs](file://src/models.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [stats.rs](file://src/stats.rs)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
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
This document explains the core rate limiting concepts and terminology used throughout the system, with a focus on how requests are identified, evaluated, and enforced using two algorithms: Token Bucket and Sliding Window. It defines key terms such as client_key, rate limit policy, evaluation result, and quota, and provides conceptual diagrams to illustrate request flows and enforcement behavior. The content is grounded in the actual implementation present in the repository.

## Project Structure
The application is an HTTP service built with Axum that exposes endpoints for configuring clients, evaluating rate limits, checking health, retrieving statistics, and viewing a dashboard. Rate limiting logic is implemented via Redis-backed Lua scripts for atomicity and scalability.

```mermaid
graph TB
subgraph "HTTP Layer"
H1["/admin/config (POST)"]
H2["/evaluate (GET)"]
H3["/health (GET)"]
H4["/stats (GET)"]
H5["/dashboard (GET)"]
end
subgraph "Application State"
A1["AppState"]
A2["RateLimiter"]
A3["StatsCollector"]
end
subgraph "Persistence"
R1["Redis Pool"]
L1["token_bucket.lua"]
L2["sliding_window.lua"]
end
H1 --> A1
H2 --> A1
H3 --> A1
H4 --> A1
H5 --> A1
A1 --> A2
A1 --> A3
A2 --> R1
A2 --> L1
A2 --> L2
A3 --> R1
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)
- [rate_limit.rs:6-25](file://src/rate_limit.rs#L6-L25)
- [stats.rs:6-13](file://src/stats.rs#L6-L13)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [handlers.rs:13-92](file://src/handlers.rs#L13-L92)

## Core Components
- Client identification: Each client is uniquely identified by a client_key string. Policies and counters are keyed by this identifier.
- Rate limit policy: A configuration object that includes algorithm selection, quota (limit), and algorithm-specific parameters (window_seconds or refill_rate).
- Evaluation result: The outcome of a single request evaluation, including whether it is allowed, remaining quota, and reset time.
- Quota: The maximum number of requests permitted within a defined scope (e.g., per window or burst capacity).

Key data structures and types:
- AlgorithmType: Enumerates supported algorithms (TokenBucket, SlidingWindow).
- ClientConfig: Holds client_key, algorithm, limit, and optional window_seconds/refill_rate.
- EvaluateParams: Input for evaluation containing client_key.
- RateLimitResult: Output of evaluation with allowed, remaining, and reset fields.
- ClientStats: Aggregated counts of requests and denials per client.

These definitions provide the vocabulary and contracts used across the system.

**Section sources**
- [models.rs:3-39](file://src/models.rs#L3-L39)

## Architecture Overview
At a high level, incoming requests are routed to handlers that validate inputs, retrieve the client’s policy from Redis, evaluate the request against the configured algorithm, record statistics, and return appropriate HTTP responses with rate limit headers.

```mermaid
sequenceDiagram
participant C as "Client"
participant API as "Axum Router"
participant H as "Handlers"
participant RL as "RateLimiter"
participant REDIS as "Redis"
participant LUA as "Lua Scripts"
participant ST as "StatsCollector"
C->>API : GET /evaluate?client_key=...
API->>H : evaluate(params)
H->>RL : get_config(client_key)
RL->>REDIS : GET config : {client_key}
REDIS-->>RL : ClientConfig JSON
RL-->>H : ClientConfig
H->>RL : evaluate(ClientConfig)
RL->>REDIS : EVAL token_bucket.lua or sliding_window.lua
REDIS->>LUA : Execute script atomically
LUA-->>REDIS : {allowed, remaining}
REDIS-->>RL : Result
RL-->>H : RateLimitResult
H->>ST : record(client_key, allowed)
ST->>REDIS : HINCRBY stats : {client_key} ...
H-->>C : Response + X-RateLimit-* headers
```

**Diagram sources**
- [main.rs:41-47](file://src/main.rs#L41-L47)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)
- [sliding_window.lua:10-38](file://src/scripts/sliding_window.lua#L10-L38)

## Detailed Component Analysis

### Terminology and Concepts
- client_key: A unique string identifying a client. All policies and counters are scoped under this key.
- rate limit policy: A set of rules describing how many requests a client can make and over what time frame. It includes algorithm choice, quota (limit), and algorithm-specific parameters.
- evaluation result: The decision for a single request, including whether it is allowed, how many requests remain until reset, and when the counter resets.
- quota: The maximum number of requests allowed within a given period or bucket capacity.

Conceptual flow of a request through the system:
- Identify the client via client_key.
- Load the client’s policy from persistent storage.
- Evaluate the request using the selected algorithm.
- Record usage statistics asynchronously.
- Return the decision and relevant headers.

```mermaid
flowchart TD
Start(["Request arrives"]) --> Identify["Identify client by client_key"]
Identify --> LoadPolicy["Load rate limit policy"]
LoadPolicy --> ChooseAlgo{"Algorithm?"}
ChooseAlgo --> |Token Bucket| TB["Token Bucket evaluation"]
ChooseAlgo --> |Sliding Window| SW["Sliding Window evaluation"]
TB --> Decision["Allowed?"]
SW --> Decision
Decision --> Record["Record stats (fire-and-forget)"]
Record --> Respond["Return response + headers"]
Respond --> End(["Done"])
```

[No sources needed since this diagram shows conceptual workflow, not actual code structure]

### Token Bucket Algorithm
Concept:
- Maintains a bucket of tokens up to a maximum capacity (the limit).
- Tokens are consumed per request; tokens are refilled at a constant rate over time.
- If tokens are available, the request is allowed; otherwise, it is denied.

When to use:
- Smooths bursts while allowing short spikes up to the configured capacity.
- Suitable for APIs where occasional bursts are acceptable but sustained throughput must be bounded.

Implementation highlights:
- Atomic Lua script reads current tokens and last refill timestamp, computes elapsed time, adds tokens proportionally, caps at limit, attempts to consume one token, persists state, and returns allowed status and remaining tokens.
- TTL ensures idle keys are evicted after a fixed duration.

Practical example:
- An API allows bursts of up to N requests, then enforces a steady refill rate. Clients can send a quick burst, then must wait for tokens to replenish.

**Section sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [rate_limit.rs:59-75](file://src/rate_limit.rs#L59-L75)

### Sliding Window Algorithm
Concept:
- Tracks individual request timestamps within a moving time window.
- Counts requests in the current window and compares against the limit.
- Requests are allowed if the count is below the limit; otherwise, denied.

When to use:
- Enforces strict per-window quotas without allowing bursts beyond the limit.
- Ideal for fair usage policies where each window must not exceed a fixed number of requests.

Implementation highlights:
- Atomic Lua script removes expired entries outside the window, counts remaining entries, and conditionally adds the new request with its timestamp as score.
- Uses a per-window TTL equal to the window size.

Practical example:
- A service guarantees no more than K requests per 60 seconds per client. Even if traffic is uniform, the hard cap is enforced precisely.

**Section sources**
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [rate_limit.rs:76-92](file://src/rate_limit.rs#L76-L92)

### Request Evaluation Flow
The evaluation process retrieves the client’s policy, selects the algorithm, executes the corresponding Lua script, and constructs an evaluation result with allowed status, remaining quota, and reset time.

```mermaid
sequenceDiagram
participant H as "Handler"
participant RL as "RateLimiter"
participant REDIS as "Redis"
participant LUA as "Lua Script"
H->>RL : evaluate(ClientConfig)
RL->>REDIS : EVAL token_bucket.lua or sliding_window.lua
REDIS->>LUA : Run script with KEYS and ARGV
LUA-->>REDIS : {allowed, remaining}
REDIS-->>RL : Result
RL-->>H : RateLimitResult{allowed, remaining, reset}
```

**Diagram sources**
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:10-47](file://src/scripts/token_bucket.lua#L10-L47)
- [sliding_window.lua:10-38](file://src/scripts/sliding_window.lua#L10-L38)

### Policy Configuration and Validation
Clients submit a policy including algorithm, limit, and required parameters. The handler validates constraints before persisting the policy.

- For Token Bucket: refill_rate must be provided and greater than zero.
- For Sliding Window: window_seconds must be provided and greater than zero.
- Limit must be greater than zero.

Persisted policy keys follow a predictable pattern based on client_key.

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)

### Statistics Collection
Usage statistics are recorded asynchronously to avoid blocking request processing. The collector increments counters for total requests and denials per client and sets a TTL for automatic cleanup.

- Recording is fire-and-forget; failures are logged but do not affect the primary request path.
- Stats retrieval uses SCAN to enumerate all client stat hashes and aggregates them into a list.

**Section sources**
- [stats.rs:16-58](file://src/stats.rs#L16-L58)
- [stats.rs:61-107](file://src/stats.rs#L61-L107)

### Error Handling and Responses
Errors are mapped to HTTP status codes and returned as JSON bodies. Common cases include validation errors, missing clients, and Redis/pool connectivity issues.

- Validation errors produce a bad request response.
- Not found errors indicate a missing client policy.
- Redis or pool errors map to internal server error or service unavailable.

Response headers communicate rate limit state to clients:
- X-RateLimit-Limit: configured quota
- X-RateLimit-Remaining: remaining requests
- X-RateLimit-Reset: reset time in epoch seconds

**Section sources**
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)

## Dependency Analysis
The application layers depend on each other as follows:
- Handlers depend on AppState, which composes RateLimiter and StatsCollector.
- RateLimiter depends on Redis pool and embedded Lua scripts.
- StatsCollector depends on Redis pool for asynchronous recording and scanning.
- Models define shared data contracts between components.

```mermaid
graph LR
M["models.rs"] --> RL["rate_limit.rs"]
M --> H["handlers.rs"]
M --> S["stats.rs"]
RL --> R["scripts/token_bucket.lua"]
RL --> W["scripts/sliding_window.lua"]
H --> RL
H --> S
main["main.rs"] --> H
main --> RL
main --> S
```

**Diagram sources**
- [main.rs:1-18](file://src/main.rs#L1-L18)
- [handlers.rs:1-12](file://src/handlers.rs#L1-L12)
- [rate_limit.rs:1-25](file://src/rate_limit.rs#L1-L25)
- [stats.rs:1-8](file://src/stats.rs#L1-L8)
- [models.rs:1-8](file://src/models.rs#L1-L8)

**Section sources**
- [main.rs:14-47](file://src/main.rs#L14-L47)
- [handlers.rs:1-12](file://src/handlers.rs#L1-L12)
- [rate_limit.rs:1-25](file://src/rate_limit.rs#L1-L25)
- [stats.rs:1-8](file://src/stats.rs#L1-L8)
- [models.rs:1-8](file://src/models.rs#L1-L8)

## Performance Considerations
- Atomicity: Both algorithms execute inside Redis Lua scripts, ensuring consistent reads and writes without race conditions.
- Asynchronous stats: Statistics recording is non-blocking to minimize latency impact on request paths.
- Key eviction: TTLs on rate limit and stats keys prevent unbounded growth and reduce memory pressure.
- Burst vs. strictness: Token Bucket allows controlled bursts; Sliding Window enforces strict per-window caps. Choose based on desired traffic shaping behavior.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and diagnostics:
- Missing client policy: Ensure a valid policy has been configured for the client_key before evaluation.
- Invalid configuration: Validate that algorithm-specific parameters are present and positive.
- Redis connectivity: Health checks and error mappings help identify Redis or pool issues.
- High denial rates: Review quota settings and algorithm choice; consider adjusting limits or switching algorithms.

Operational tips:
- Use the health endpoint to verify Redis connectivity and instance status.
- Inspect stats to understand per-client request volumes and denial ratios.
- Monitor X-RateLimit-* headers to confirm correct enforcement and reset timing.

**Section sources**
- [handlers.rs:71-87](file://src/handlers.rs#L71-L87)
- [config.rs:26-56](file://src/config.rs#L26-L56)

## Conclusion
This system implements robust, scalable rate limiting using Redis-backed Lua scripts for both Token Bucket and Sliding Window algorithms. By clearly separating concerns—policy configuration, evaluation, and statistics—the architecture supports flexible client management and precise enforcement. Understanding the core concepts (client_key, rate limit policy, evaluation result, quota) and choosing the right algorithm enables effective API protection, traffic shaping, and fair usage policies.