# Algorithm Selection Guide

<cite>
**Referenced Files in This Document**
- [main.rs](file://src/main.rs)
- [handlers.rs](file://src/handlers.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [models.rs](file://src/models.rs)
- [config.rs](file://src/config.rs)
- [stats.rs](file://src/stats.rs)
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
This guide provides a practical, code-backed comparison between Token Bucket and Sliding Window rate limiting algorithms as implemented in this project. It focuses on:
- Decision matrices for choosing an algorithm based on burst tolerance, memory constraints, accuracy requirements, and performance expectations
- The unified interface pattern that enables seamless switching via the AlgorithmType enum without changing calling code
- Multi-dimensional comparisons across memory usage patterns, computational complexity, distributed consistency guarantees, and Redis resource consumption
- Practical recommendations for common scenarios
- Migration strategies between algorithms including data structure differences and configuration parameter mapping
- Hybrid approaches and when to consider custom algorithm implementations

## Project Structure
The system is an asynchronous Rust service built with Axum, using Redis (via deadpool-redis) for distributed state. Two Lua scripts implement the core algorithms atomically in Redis. A unified RateLimiter abstraction selects the algorithm at runtime based on per-client configuration.

```mermaid
graph TB
subgraph "Application"
A["main.rs<br/>App bootstrap"]
H["handlers.rs<br/>HTTP endpoints"]
RL["rate_limit.rs<br/>RateLimiter"]
M["models.rs<br/>AlgorithmType, ClientConfig"]
ST["stats.rs<br/>StatsCollector"]
C["config.rs<br/>AppError, AppConfig"]
end
subgraph "Redis"
R["Redis Server"]
TBL["Token Bucket Script<br/>token_bucket.lua"]
SW["Sliding Window Script<br/>sliding_window.lua"]
end
A --> H
H --> RL
RL --> R
RL --> TBL
RL --> SW
H --> ST
ST --> R
A --> C
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [config.rs:1-57](file://src/config.rs#L1-L57)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)

## Core Components
- Unified interface: RateLimiter::evaluate(config) returns a uniform result regardless of algorithm. The caller does not need to branch on algorithm type.
- Algorithm selection: Based on config.algorithm (AlgorithmType), evaluate dispatches to either token bucket or sliding window logic.
- Configuration model: ClientConfig includes limit, plus algorithm-specific parameters (refill_rate for Token Bucket; window_seconds for Sliding Window).
- Results: RateLimitResult exposes allowed, remaining, and reset fields used by handlers to set response headers.

Key implementation references:
- AlgorithmType enum and client configuration: [models.rs:1-39](file://src/models.rs#L1-L39)
- Unified evaluation and dispatch: [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- Result shape and headers: [handlers.rs:42-69](file://src/handlers.rs#L42-L69)

**Section sources**
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)

## Architecture Overview
The request flow demonstrates how the unified interface hides algorithmic differences from callers.

```mermaid
sequenceDiagram
participant Client as "Client"
participant API as "Axum Handlers"
participant RL as "RateLimiter"
participant Redis as "Redis"
participant LuaTB as "token_bucket.lua"
participant LuaSW as "sliding_window.lua"
Client->>API : GET /evaluate?client_key=...
API->>RL : get_config(client_key)
RL-->>API : ClientConfig
API->>RL : evaluate(ClientConfig)
alt AlgorithmType : : TokenBucket
RL->>Redis : invoke token_bucket.lua
Redis-->>RL : {allowed, remaining}
else AlgorithmType : : SlidingWindow
RL->>Redis : invoke sliding_window.lua
Redis-->>RL : {allowed, remaining}
end
RL-->>API : RateLimitResult
API-->>Client : 200/429 + X-RateLimit-* headers
```

**Diagram sources**
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

## Detailed Component Analysis

### Token Bucket Implementation
- Data structures: Hash key stores tokens and last_refill_ts. Tokens are refilled proportionally to elapsed time and capped at limit.
- Complexity: O(1) per request (hash reads/writes, math, expire).
- Memory: One hash per client with two fields; TTL-based eviction.
- Distributed consistency: Atomic Lua script ensures correctness under concurrency.
- Redis resources: Single hash key with fixed TTL; low overhead.

```mermaid
flowchart TD
Start(["Evaluate Token Bucket"]) --> ReadState["Read 'tokens' and 'last_refill_ts'"]
ReadState --> InitCheck{"Initialized?"}
InitCheck --> |No| Init["Set tokens=limit, last_refill=current_ms"]
InitCheck --> |Yes| CalcElapsed["elapsed = now - last_refill"]
Init --> CalcElapsed
CalcElapsed --> Refill["new_tokens = tokens + elapsed * refill_rate / 1000"]
Refill --> Cap["Cap new_tokens at limit"]
Cap --> Consume{"new_tokens >= 1?"}
Consume --> |Yes| Dec["new_tokens -= 1"]
Dec --> Persist["HSET tokens, last_refill_ts"]
Persist --> Expire["EXPIRE key (fixed TTL)"]
Expire --> ReturnAllow["Return {allowed=1, remaining=new_tokens}"]
Consume --> |No| ReturnDeny["Return {allowed=0, remaining=0}"]
```

**Diagram sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)

**Section sources**
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [rate_limit.rs:59-75](file://src/rate_limit.rs#L59-L75)

### Sliding Window Implementation
- Data structures: Sorted set where each member represents a request timestamp; score equals timestamp.
- Complexity: O(log N) per request due to ZADD/ZCARD/ZREMRANGEBYSCORE operations.
- Memory: One entry per request within the window; grows linearly with request volume during the window.
- Distributed consistency: Atomic Lua script ensures accurate counting and cleanup.
- Redis resources: Key TTL equals window duration; memory proportional to active requests.

```mermaid
flowchart TD
Start(["Evaluate Sliding Window"]) --> WindowStart["window_start = now - window_size_ms"]
WindowStart --> Cleanup["ZREMRANGEBYSCORE key '-inf' window_start"]
Cleanup --> Count["count = ZCARD key"]
Count --> Check{"count < limit?"}
Check --> |Yes| Add["ZADD key now member(now:count)"]
Add --> SetTTL["PEXPIRE key window_size_ms"]
SetTTL --> ReturnAllow["Return {allowed=1, remaining=limit-count-1}"]
Check --> |No| ReturnDeny["Return {allowed=0, remaining=0}"]
```

**Diagram sources**
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)
- [rate_limit.rs:76-92](file://src/rate_limit.rs#L76-L92)

### Unified Interface Pattern
- The handler calls RateLimiter::evaluate with a ClientConfig. The function branches internally on AlgorithmType and returns a consistent RateLimitResult.
- This design allows swapping algorithms by changing only configuration, not application logic.

```mermaid
classDiagram
class RateLimiter {
+pool()
+new(pool)
+save_config(config)
+get_config(client_key)
+evaluate(config)
}
class ClientConfig {
+client_key
+algorithm
+limit
+window_seconds
+refill_rate
}
class AlgorithmType {
<<enum>>
+TokenBucket
+SlidingWindow
}
class RateLimitResult {
+allowed
+remaining
+reset
}
RateLimiter --> ClientConfig : "uses"
ClientConfig --> AlgorithmType : "selects"
RateLimiter --> RateLimitResult : "returns"
```

**Diagram sources**
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [models.rs:1-39](file://src/models.rs#L1-L39)

**Section sources**
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)

## Dependency Analysis
- Application modules depend on Redis through deadpool-redis.
- Rate limiter depends on Lua scripts embedded at compile time.
- Stats collector uses background tasks to record metrics asynchronously.

```mermaid
graph LR
Main["main.rs"] --> Handlers["handlers.rs"]
Handlers --> RateLimiter["rate_limit.rs"]
RateLimiter --> Models["models.rs"]
RateLimiter --> Scripts["scripts/*.lua"]
Handlers --> Stats["stats.rs"]
Stats --> Redis["Redis"]
RateLimiter --> Redis
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [stats.rs:1-109](file://src/stats.rs#L1-L109)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [Cargo.toml:1-22](file://Cargo.toml#L1-L22)
- [main.rs:1-67](file://src/main.rs#L1-L67)

## Performance Considerations
- Token Bucket
  - Computational complexity: O(1) per request
  - Memory: Constant per client (two fields in a hash)
  - Redis footprint: Minimal; single key with fixed TTL
  - Best for: Burst-tolerant APIs, smooth long-term throughput control
- Sliding Window
  - Computational complexity: O(log N) per request (sorted set operations)
  - Memory: Linear in number of requests within the window
  - Redis footprint: Proportional to request volume during the window
  - Best for: Strict compliance windows, predictable limits over fixed intervals

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common issues and where they originate:
- Validation errors: Missing or invalid algorithm-specific parameters (e.g., missing refill_rate for Token Bucket or window_seconds for Sliding Window)
- Redis connectivity: Pool or Redis errors surfaced via AppError
- Not found: Client configuration not present when evaluating

Operational tips:
- Use health endpoint to verify Redis connectivity and instance identity
- Inspect stats endpoint to validate recording behavior
- Review load test script to reproduce and measure behavior

**Section sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [config.rs:26-56](file://src/config.rs#L26-L56)
- [handlers.rs:71-80](file://src/handlers.rs#L71-L80)
- [handlers.rs:82-87](file://src/handlers.rs#L82-L87)
- [load_test.js:1-143](file://load_test.js#L1-L143)

## Conclusion
- Choose Token Bucket for APIs that benefit from controlled bursts and steady average rates with minimal memory overhead.
- Choose Sliding Window for strict compliance with fixed-window fairness and predictable limits, accepting higher memory usage during high traffic.
- The unified interface enables seamless switching by updating configuration only, without altering application logic.
- For complex needs, consider hybrid strategies or custom algorithms encapsulated behind the same interface.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### Decision Matrix
Use these criteria to select an algorithm:
- Burst tolerance required: Prefer Token Bucket
- Strict compliance with fixed windows: Prefer Sliding Window
- Tight memory constraints: Prefer Token Bucket
- High request volume within short windows: Prefer Token Bucket (to avoid large sorted sets)
- Need precise per-window counts: Prefer Sliding Window
- Simplicity and constant memory: Prefer Token Bucket

[No sources needed since this section provides general guidance]

### Practical Scenarios and Recommendations
- Use Token Bucket for APIs with burst tolerance and smooth long-term throughput control
- Choose Sliding Window for strict compliance requirements and exact per-window enforcement
- Use Token Bucket for mobile clients with intermittent connectivity and variable network conditions
- Choose Sliding Window for billing or quota systems requiring strict per-period accounting

[No sources needed since this section provides general guidance]

### Migration Strategies
- From Token Bucket to Sliding Window
  - Update ClientConfig.algorithm to SlidingWindow
  - Provide window_seconds; remove or ignore refill_rate
  - Expect increased Redis memory usage proportional to request volume during the window
  - Validate with load tests before rollout
- From Sliding Window to Token Bucket
  - Update ClientConfig.algorithm to TokenBucket
  - Provide refill_rate; remove or ignore window_seconds
  - Observe reduced memory usage and different burst behavior
  - Monitor deny rates and adjust limit/refill_rate accordingly

Configuration parameter mapping:
- Token Bucket: limit (burst capacity), refill_rate (tokens per second)
- Sliding Window: limit (max requests per window), window_seconds (window duration)

Data structure differences:
- Token Bucket: Hash with tokens and last_refill_ts
- Sliding Window: Sorted set with one member per request within the window

**Section sources**
- [models.rs:10-19](file://src/models.rs#L10-L19)
- [rate_limit.rs:59-92](file://src/rate_limit.rs#L59-L92)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Hybrid Approaches and Custom Algorithms
- Hybrid strategy: Apply Sliding Window for hard caps and Token Bucket for smoothing within those caps. Implement by composing two checks in sequence or via a custom Lua script.
- Custom algorithms: Extend the unified interface by adding a new AlgorithmType variant and implementing a corresponding Lua script. Keep the same input/output contract to preserve compatibility.

[No sources needed since this section provides general guidance]

### End-to-End Flow Reference
```mermaid
sequenceDiagram
participant Test as "k6 load_test.js"
participant API as "Axum Handlers"
participant RL as "RateLimiter"
participant Redis as "Redis"
Test->>API : POST /admin/config (configure client)
API->>RL : save_config(ClientConfig)
RL->>Redis : SET config : {client_key} JSON
Test->>API : GET /evaluate?client_key=test_client
API->>RL : get_config(client_key)
RL-->>API : ClientConfig
API->>RL : evaluate(ClientConfig)
RL->>Redis : invoke selected Lua script
Redis-->>RL : {allowed, remaining}
RL-->>API : RateLimitResult
API-->>Test : 200/429 + X-RateLimit-* headers
```

**Diagram sources**
- [load_test.js:60-86](file://load_test.js#L60-L86)
- [load_test.js:89-107](file://load_test.js#L89-L107)
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [handlers.rs:42-69](file://src/handlers.rs#L42-L69)
- [rate_limit.rs:27-94](file://src/rate_limit.rs#L27-L94)