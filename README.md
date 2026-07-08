# Rate Limiter Service

A high-performance rate limiting service built with Rust and Redis, supporting multiple rate limiting algorithms with a REST API, dashboard, and real-time statistics.

## Prerequisites

Before running the project, ensure you have the following installed:

- Rust (installed via `rustup`)
- Docker
- Redis CLI (optional, for verification)
- `curl`

---

# Getting Started

## Step 1 — Start Redis

This service requires a local Redis instance.

Run Redis using Docker:

```bash
docker run -d --name redis -p 6379:6379 redis:latest
```

Verify Redis is running:

```bash
redis-cli ping
```

Expected output:

```text
PONG
```

---

## Step 2 — Build & Run the Service

Navigate to the project directory:

```bash
cd /Users/dhruvilacharya/Documents/Qoder/2026-07-08/chat-1
```

Run the application:

```bash
cargo run
```

Expected output:

```text
Starting rate limiter on 0.0.0.0:8080 (instance: ...)
Listening on 0.0.0.0:8080
```

The project already includes a `.env` file with the following defaults:

```env
REDIS_URL=redis://127.0.0.1:6379
SERVER_ADDR=0.0.0.0:8080
```

No additional configuration is required.

---

## Step 3 — Verify Health Check

Run:

```bash
curl http://localhost:8080/health
```

Expected response:

```json
{
  "status": "ok",
  "instance_id": "..."
}
```

---

## Step 4 — Configure a Client Rate Limit

Create a Token Bucket configuration for a client named `user1`.

This configuration allows:

- Maximum tokens: **5**
- Refill rate: **1 token per second**

```bash
curl -X POST http://localhost:8080/admin/config \
  -H "Content-Type: application/json" \
  -d '{
    "client_key": "user1",
    "algorithm": "token_bucket",
    "limit": 5,
    "refill_rate": 1
  }'
```

Expected response:

```json
{
  "status": "ok"
}
```

---

## Step 5 — Test Rate Limiting

Send six requests rapidly:

```bash
for i in {1..6}; do
  echo "Request $i:"
  curl -s -o /dev/null -w "HTTP %{http_code}\n" \
  "http://localhost:8080/evaluate?client_key=user1"
done
```

Expected output:

```text
Request 1: HTTP 200
Request 2: HTTP 200
Request 3: HTTP 200
Request 4: HTTP 200
Request 5: HTTP 200
Request 6: HTTP 429
```

The sixth request is rejected because the rate limit has been exceeded.

---

### View Rate Limit Headers

To inspect the rate limiting headers:

```bash
curl -v "http://localhost:8080/evaluate?client_key=user1" 2>&1 | grep X-RateLimit
```

---

## Step 6 — Check Statistics

Retrieve runtime statistics:

```bash
curl http://localhost:8080/stats | python3 -m json.tool
```

This displays request counts, denied requests, and other client statistics.

---

## Step 7 — Open the Dashboard

Visit the dashboard in your browser:

```text
http://localhost:8080/dashboard
```

The dashboard provides a visual overview of rate limiting activity.

---

## Step 8 — Test the Sliding Window Algorithm (Optional)

Configure a Sliding Window policy for `user2`.

Configuration:

- Maximum requests: **3**
- Window size: **10 seconds**

```bash
curl -X POST http://localhost:8080/admin/config \
  -H "Content-Type: application/json" \
  -d '{
    "client_key": "user2",
    "algorithm": "sliding_window",
    "limit": 3,
    "window_seconds": 10
  }'
```

Now send four requests:

```bash
for i in {1..4}; do
  echo "Request $i:"
  curl -s -o /dev/null -w "HTTP %{http_code}\n" \
  "http://localhost:8080/evaluate?client_key=user2"
done
```

Expected output:

```text
Request 1: HTTP 200
Request 2: HTTP 200
Request 3: HTTP 200
Request 4: HTTP 429
```

The fourth request is blocked until the 10-second window expires.

---

# API Endpoints

| Endpoint | Method | Description |
|----------|--------|-------------|
| `/health` | GET | Health check |
| `/evaluate` | GET | Evaluate whether a request should be allowed |
| `/admin/config` | POST | Create or update a rate limiting configuration |
| `/stats` | GET | Retrieve rate limiting statistics |
| `/dashboard` | GET | Web dashboard |

---

# Troubleshooting

| Problem | Solution |
|---------|----------|
| Failed to create Redis pool | Ensure Redis is running:<br>`docker run -d --name redis -p 6379:6379 redis:latest` |
| Port 8080 already in use | Change `SERVER_ADDR` in `.env` (e.g. `0.0.0.0:3000`) |
| `cargo run` fails to compile | Install Rust using `rustup` and ensure Cargo is available in your PATH |

---

# Default Configuration

```env
REDIS_URL=redis://127.0.0.1:6379
SERVER_ADDR=0.0.0.0:8080
```

---

# Technologies Used

- Rust
- Redis
- Docker
- Cargo
- REST API
- Token Bucket Rate Limiting
- Sliding Window Rate Limiting
