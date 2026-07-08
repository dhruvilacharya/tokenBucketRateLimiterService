# Client Configuration Schema

<cite>
**Referenced Files in This Document**
- [models.rs](file://src/models.rs)
- [handlers.rs](file://src/handlers.rs)
- [rate_limit.rs](file://src/rate_limit.rs)
- [token_bucket.lua](file://src/scripts/token_bucket.lua)
- [sliding_window.lua](file://src/scripts/sliding_window.lua)
- [main.rs](file://src/main.rs)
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
This document defines the ClientConfig data model and configuration schema used by the rate limiter service. It explains all available fields, validation rules, default values, type constraints, serialization behavior, and how optional parameters influence algorithm-specific behavior. It also provides JSON examples for common use cases such as per-user limits, API tier management, and burst handling.

## Project Structure
The ClientConfig model is defined in the models module and consumed by handlers and the rate limiter. The rate limiting algorithms are implemented via Redis Lua scripts that operate on keys derived from client_key.

```mermaid
graph TB
subgraph "Service"
A["main.rs"] --> B["handlers.rs"]
B --> C["rate_limit.rs"]
C --> D["models.rs"]
end
subgraph "Redis Scripts"
E["scripts/token_bucket.lua"]
F["scripts/sliding_window.lua"]
end
C --> E
C --> F
```

**Diagram sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

**Section sources**
- [main.rs:1-67](file://src/main.rs#L1-L67)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)
- [models.rs:1-39](file://src/models.rs#L1-L39)

## Core Components
- AlgorithmType enum: selects between TokenBucket and SlidingWindow algorithms.
- ClientConfig struct: holds the configuration for a single client’s rate limit policy.
- Optional fields: window_seconds and refill_rate are optional but become required depending on the chosen algorithm.

Key behaviors:
- Serialization uses snake_case field names.
- Optional fields are omitted when None during serialization.
- Validation enforces positive integers for critical fields and requires algorithm-specific parameters.

**Section sources**
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [handlers.rs:17-36](file://src/handlers.rs#L17-L36)

## Architecture Overview
Client configurations are persisted to Redis under keys prefixed with “config:” and evaluated using algorithm-specific Lua scripts stored under “ratelimit:...”.

```mermaid
sequenceDiagram
participant Client as "Client"
participant Handler as "configure_client (handlers.rs)"
participant Limiter as "RateLimiter.save_config (rate_limit.rs)"
participant Redis as "Redis"
Client->>Handler : POST /admin/config {ClientConfig}
Handler->>Handler : Validate fields
Handler->>Limiter : save_config(config)
Limiter->>Redis : SET "config : {client_key}" JSON
Redis-->>Limiter : OK
Limiter-->>Handler : Ok(())
Handler-->>Client : 200 OK
```

**Diagram sources**
- [handlers.rs:13-40](file://src/handlers.rs#L13-L40)
- [rate_limit.rs:27-38](file://src/rate_limit.rs#L27-L38)

## Detailed Component Analysis

### Data Model: ClientConfig
- Fields:
  - client_key: unique identifier string for the client.
  - algorithm: selection between TokenBucket and SlidingWindow.
  - limit: maximum requests or tokens; must be greater than zero.
  - window_seconds: time window duration in seconds; optional, required for SlidingWindow.
  - refill_rate: token replenishment rate; optional, required for TokenBucket.

- Type constraints:
  - client_key: non-empty string.
  - algorithm: one of the two supported algorithms.
  - limit: unsigned integer; validated to be > 0.
  - window_seconds: unsigned integer; if present, must be > 0.
  - refill_rate: unsigned integer; if present, must be > 0.

- Defaults:
  - No defaults are applied at deserialization time. However, runtime evaluation applies safe fallbacks:
    - TokenBucket: refill_rate defaults to 1 if not provided.
    - SlidingWindow: window_seconds defaults to 60 if not provided.

- Validation rules:
  - limit must be > 0.
  - If algorithm is TokenBucket, refill_rate must be present and > 0.
  - If algorithm is SlidingWindow, window_seconds must be present and > 0.

- Serialization/Deserialization:
  - Field names are serialized in snake_case.
  - Optional fields are omitted when None.

- Storage keying:
  - Configurations are stored under Redis key “config:{client_key}”.

- Usage in evaluation:
  - TokenBucket uses limit and refill_rate to control burst capacity and token replenishment.
  - SlidingWindow uses limit and window_seconds to count requests within a moving time window.

**Section sources**
- [models.rs:10-19](file://src/models.rs#L10-L19)
- [handlers.rs:17-36](file://src/handlers.rs#L17-L36)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)
- [rate_limit.rs:54-94](file://src/rate_limit.rs#L54-L94)

### Enum: AlgorithmType
- Values:
  - TokenBucket: bucket-based throttling with burst capacity and steady refill.
  - SlidingWindow: request counting within a sliding time window.

- Parameters:
  - TokenBucket:
    - Requires refill_rate > 0.
    - Uses limit as maximum burst capacity.
  - SlidingWindow:
    - Requires window_seconds > 0.
    - Uses limit as maximum requests allowed within the window.

- Behavior notes:
  - When evaluating, if an algorithm-specific parameter is missing, the system applies a safe default:
    - TokenBucket refill_rate defaults to 1.
    - SlidingWindow window_seconds defaults to 60.

**Section sources**
- [models.rs:3-8](file://src/models.rs#L3-L8)
- [handlers.rs:21-35](file://src/handlers.rs#L21-L35)
- [rate_limit.rs:58-94](file://src/rate_limit.rs#L58-L94)

### Rate Limiting Algorithms and Parameters

#### TokenBucket
- Purpose: Allow bursts up to limit while refilling tokens at refill_rate per second.
- Key parameters:
  - limit: maximum tokens (burst capacity).
  - refill_rate: tokens added per second.
- Runtime defaults:
  - refill_rate defaults to 1 if not provided.
- Redis script inputs:
  - limit, refill_rate, current timestamp in milliseconds.
- Output:
  - Allowed/denied decision and remaining tokens.

**Section sources**
- [rate_limit.rs:58-75](file://src/rate_limit.rs#L58-L75)
- [token_bucket.lua:1-48](file://src/scripts/token_bucket.lua#L1-L48)

#### SlidingWindow
- Purpose: Count requests within a moving window of window_seconds and enforce limit.
- Key parameters:
  - limit: maximum number of requests allowed in the window.
  - window_seconds: length of the window in seconds.
- Runtime defaults:
  - window_seconds defaults to 60 if not provided.
- Redis script inputs:
  - limit, window_size_ms (window_seconds * 1000), current timestamp in milliseconds.
- Output:
  - Allowed/denied decision and remaining quota.

**Section sources**
- [rate_limit.rs:76-94](file://src/rate_limit.rs#L76-L94)
- [sliding_window.lua:1-39](file://src/scripts/sliding_window.lua#L1-L39)

### Validation Flow
The configuration endpoint validates fields before persisting them.

```mermaid
flowchart TD
Start(["Receive ClientConfig"]) --> CheckLimit["Validate limit > 0"]
CheckLimit --> |Invalid| ErrLimit["Return Validation Error"]
CheckLimit --> |Valid| ChooseAlgo{"algorithm == TokenBucket?"}
ChooseAlgo --> |Yes| CheckRefill["refill_rate present and > 0?"]
ChooseAlgo --> |No| CheckWindow["window_seconds present and > 0?"]
CheckRefill --> |Invalid| ErrRefill["Return Validation Error"]
CheckRefill --> |Valid| Persist["Persist config to Redis"]
CheckWindow --> |Invalid| ErrWindow["Return Validation Error"]
CheckWindow --> |Valid| Persist
Persist --> End(["OK"])
ErrLimit --> End
ErrRefill --> End
ErrWindow --> End
```

**Diagram sources**
- [handlers.rs:17-36](file://src/handlers.rs#L17-L36)

## Dependency Analysis
- ClientConfig depends on serde for serialization and is consumed by:
  - Handlers for validation and persistence.
  - RateLimiter for storage and evaluation.
- Evaluation logic branches on AlgorithmType and calls the appropriate Redis Lua script.

```mermaid
classDiagram
class ClientConfig {
+string client_key
+AlgorithmType algorithm
+u32 limit
+Option<u32> window_seconds
+Option<u32> refill_rate
}
class AlgorithmType {
<<enum>>
+TokenBucket
+SlidingWindow
}
class RateLimiter {
+save_config(config)
+get_config(client_key)
+evaluate(config)
}
class Handlers {
+configure_client()
+evaluate()
}
Handlers --> ClientConfig : "validates"
Handlers --> RateLimiter : "persists/evaluates"
RateLimiter --> ClientConfig : "uses"
ClientConfig --> AlgorithmType : "selects"
```

**Diagram sources**
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)

**Section sources**
- [models.rs:1-39](file://src/models.rs#L1-L39)
- [handlers.rs:1-92](file://src/handlers.rs#L1-L92)
- [rate_limit.rs:1-96](file://src/rate_limit.rs#L1-L96)

## Performance Considerations
- TokenBucket:
  - Burst-friendly; suitable for short spikes followed by sustained throughput.
  - refill_rate controls long-term throughput; higher values increase token replenishment speed.
- SlidingWindow:
  - Smooth enforcement over fixed windows; good for strict per-window quotas.
  - Larger windows reduce overhead but may delay reset visibility.
- Defaults:
  - Using defaults can mask misconfiguration; prefer explicit values for clarity and predictability.

[No sources needed since this section provides general guidance]

## Troubleshooting Guide
Common validation errors:
- limit must be greater than zero.
- For TokenBucket: refill_rate is required and must be greater than zero.
- For SlidingWindow: window_seconds is required and must be greater than zero.

If you encounter unexpected behavior:
- Ensure the correct algorithm is selected and its required parameter is provided.
- Verify that client_key is unique and consistent across configuration and evaluation calls.
- Confirm Redis connectivity and that configuration keys are being set under “config:{client_key}”.

**Section sources**
- [handlers.rs:17-36](file://src/handlers.rs#L17-L36)
- [rate_limit.rs:27-52](file://src/rate_limit.rs#L27-L52)

## Conclusion
ClientConfig provides a concise, extensible schema for defining per-client rate limiting policies. With clear validation rules and sensible runtime defaults, it supports both burst-oriented and windowed strategies. Use TokenBucket for flexible bursts with steady refill, and SlidingWindow for strict per-window quotas. Always provide algorithm-specific parameters explicitly for predictable behavior.

[No sources needed since this section summarizes without analyzing specific files]

## Appendices

### JSON Schema Definition
Below is a JSON Schema describing ClientConfig. It reflects field types, constraints, and optionality as implemented.

```json
{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "ClientConfig",
  "type": "object",
  "required": ["client_key", "algorithm", "limit"],
  "properties": {
    "client_key": {
      "type": "string",
      "minLength": 1,
      "description": "Unique identifier for the client."
    },
    "algorithm": {
      "type": "string",
      "enum": ["token_bucket", "sliding_window"],
      "description": "Rate limiting algorithm selection."
    },
    "limit": {
      "type": "integer",
      "minimum": 1,
      "description": "Maximum requests or tokens."
    },
    "window_seconds": {
      "type": "integer",
      "minimum": 1,
      "description": "Time window duration in seconds (required for sliding_window)."
    },
    "refill_rate": {
      "type": "integer",
      "minimum": 1,
      "description": "Token replenishment rate per second (required for token_bucket)."
    }
  },
  "additionalProperties": false
}
```

Notes:
- Field names are snake_case due to serialization settings.
- Optional fields are omitted when not provided.
- Conditional requirements:
  - If algorithm is token_bucket, refill_rate must be present and >= 1.
  - If algorithm is sliding_window, window_seconds must be present and >= 1.

**Section sources**
- [models.rs:1-19](file://src/models.rs#L1-L19)
- [handlers.rs:17-36](file://src/handlers.rs#L17-L36)

### Example Configurations

- Per-user limits (TokenBucket):
  - Use a moderate limit for burst tolerance and a refill_rate matching expected sustained usage.
  - Example payload shape:
    - client_key: user_123
    - algorithm: token_bucket
    - limit: 100
    - refill_rate: 10

- API tier management (SlidingWindow):
  - Define tiers by adjusting limit and window_seconds.
  - Example payload shape:
    - client_key: tier_basic
    - algorithm: sliding_window
    - limit: 60
    - window_seconds: 60

- Burst handling (TokenBucket):
  - Set a high limit for bursts and a lower refill_rate to cap long-term throughput.
  - Example payload shape:
    - client_key: api_service_a
    - algorithm: token_bucket
    - limit: 500
    - refill_rate: 50

These examples illustrate typical combinations of fields. Replace values according to your service’s SLAs and capacity.

**Section sources**
- [handlers.rs:17-36](file://src/handlers.rs#L17-L36)
- [rate_limit.rs:58-94](file://src/rate_limit.rs#L58-L94)