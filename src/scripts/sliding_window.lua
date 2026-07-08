-- Sliding Window Rate Limiter (atomic Redis Lua script)
--
-- KEYS[1] = the Redis key for this client's window (e.g., "ratelimit:{client_key}:window")
-- ARGV[1] = limit (max requests in window, integer)
-- ARGV[2] = window_size_ms (window duration in milliseconds, integer)
-- ARGV[3] = current_timestamp_ms (milliseconds since epoch, integer)
--
-- Returns: 1 (allowed) or 0 (denied)

local key             = KEYS[1]
local limit           = tonumber(ARGV[1])
local window_size_ms  = tonumber(ARGV[2])
local current_ts_ms   = tonumber(ARGV[3])

-- Determine the start of the current window
local window_start = current_ts_ms - window_size_ms

-- Remove all entries that have fallen outside the window
redis.call("ZREMRANGEBYSCORE", key, "-inf", window_start)

-- Count remaining entries within the window
local count = tonumber(redis.call("ZCARD", key))

-- Allow the request if under the limit
if count < limit then
    -- Build a unique member: timestamp concatenated with current count
    local member = tostring(current_ts_ms) .. ":" .. tostring(count)

    -- Add the new entry with its timestamp as the score
    redis.call("ZADD", key, current_ts_ms, member)

    -- Set TTL equal to the window duration in milliseconds
    redis.call("PEXPIRE", key, window_size_ms)

    return {1, limit - count - 1}
else
    return {0, 0}
end
