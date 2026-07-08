-- Token Bucket Rate Limiter (atomic Redis Lua script)
--
-- KEYS[1] = the Redis key for this client's bucket (e.g., "ratelimit:{client_key}")
-- ARGV[1] = limit (max burst capacity, integer)
-- ARGV[2] = refill_rate (tokens added per second, integer)
-- ARGV[3] = current_timestamp_ms (milliseconds since epoch, integer)
--
-- Returns: 1 (allowed) or 0 (denied)

local key             = KEYS[1]
local limit           = tonumber(ARGV[1])
local refill_rate     = tonumber(ARGV[2])
local current_ts_ms   = tonumber(ARGV[3])

-- Read current bucket state from the hash
local tokens      = tonumber(redis.call("HGET", key, "tokens"))
local last_refill = tonumber(redis.call("HGET", key, "last_refill_ts"))

-- Initialize bucket if it doesn't exist yet
if tokens == nil or last_refill == nil then
    tokens = limit
    last_refill = current_ts_ms
end

-- Calculate elapsed time and refilled tokens (integer arithmetic only)
local elapsed_ms = current_ts_ms - last_refill
local new_tokens = tokens + (elapsed_ms * refill_rate / 1000)

-- Cap tokens at the burst limit
if new_tokens > limit then
    new_tokens = limit
end

-- Attempt to consume one token
if new_tokens >= 1 then
    new_tokens = new_tokens - 1

    -- Persist updated state
    redis.call("HSET", key, "tokens", new_tokens, "last_refill_ts", current_ts_ms)

    -- Fixed TTL of 1500 seconds for idle key eviction
    redis.call("EXPIRE", key, 1500)

    return {1, new_tokens}
else
    return {0, 0}
end
