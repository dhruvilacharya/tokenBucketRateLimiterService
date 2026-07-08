import http from 'k6/http';
import { check, sleep } from 'k6';
import { Counter } from 'k6/metrics';

// Custom metrics
const allowedRequests = new Counter('allowed_requests');
const deniedRequests = new Counter('denied_requests');

export const options = {
  scenarios: {
    burst_test: {
      executor: 'constant-vus',
      vus: 50,
      duration: '10s',
    },
  },
  thresholds: {
    http_req_duration: ['p(95)<50'],
    http_req_failed: ['rate==0'],
  },
};

// Support multiple instance URLs for distributed mode testing.
// Set via env: BASE_URLS=http://localhost:8080,http://localhost:8081
const BASE_URLS = (__ENV.BASE_URLS || __ENV.BASE_URL || 'http://localhost:8080').split(',');
let urlIndex = 0;

function nextUrl() {
  const url = BASE_URLS[urlIndex % BASE_URLS.length];
  urlIndex++;
  return url;
}

export function setup() {
  const primaryUrl = BASE_URLS[0];

  // Verify health on primary instance
  const healthRes = http.get(`${primaryUrl}/health`);
  check(healthRes, {
    'health check OK': (r) => r.status === 200,
    'health returns instance_id': (r) => {
      try {
        const body = r.json();
        return body.instance_id !== undefined;
      } catch { return false; }
    },
  });

  // If multiple instances, verify health on each
  if (BASE_URLS.length > 1) {
    console.log(`\nDistributed mode: testing across ${BASE_URLS.length} instances`);
    for (const url of BASE_URLS) {
      const h = http.get(`${url}/health`);
      check(h, {
        [`health OK on ${url}`]: (r) => r.status === 200,
      });
    }
  }

  // Configure a test client with token bucket: 100 requests, refill 10/sec
  const configPayload = JSON.stringify({
    client_key: 'test_client',
    algorithm: 'token_bucket',
    limit: 100,
    refill_rate: 10,
  });

  const res = http.post(`${primaryUrl}/admin/config`, configPayload, {
    headers: { 'Content-Type': 'application/json' },
  });

  check(res, {
    'config created successfully': (r) => r.status === 200,
  });

  // Also configure a sliding window client for mixed testing
  const swPayload = JSON.stringify({
    client_key: 'test_client_sw',
    algorithm: 'sliding_window',
    limit: 100,
    window_seconds: 10,
  });

  http.post(`${primaryUrl}/admin/config`, swPayload, {
    headers: { 'Content-Type': 'application/json' },
  });
}

export default function () {
  // Round-robin across instances for distributed mode proof
  const url = nextUrl();
  const res = http.get(`${url}/evaluate?client_key=test_client`);

  // Every response must be either 200 or 429
  check(res, {
    'status is 200 or 429': (r) => r.status === 200 || r.status === 429,
    'has X-RateLimit-Limit header': (r) => r.headers['X-Ratelimit-Limit'] !== undefined,
    'has X-RateLimit-Remaining header': (r) => r.headers['X-Ratelimit-Remaining'] !== undefined,
    'has X-RateLimit-Reset header': (r) => r.headers['X-Ratelimit-Reset'] !== undefined,
  });

  if (res.status === 200) {
    allowedRequests.add(1);
  } else if (res.status === 429) {
    deniedRequests.add(1);
  }
}

export function handleSummary(data) {
  const allowed = data.metrics.allowed_requests ? data.metrics.allowed_requests.values.count : 0;
  const denied = data.metrics.denied_requests ? data.metrics.denied_requests.values.count : 0;
  const total = allowed + denied;

  console.log(`\n=== Rate Limiter Load Test Summary ===`);
  console.log(`Instances tested: ${BASE_URLS.length} (${BASE_URLS.join(', ')})`);
  console.log(`Total requests: ${total}`);
  console.log(`Allowed (200): ${allowed}`);
  console.log(`Denied (429):  ${denied}`);
  console.log(`Effective rate limit respected: ${allowed <= 200 ? 'YES' : 'CHECK - allowed exceeded 2x limit'}`);

  // Verify stats endpoint captured the data
  const statsRes = http.get(`${BASE_URLS[0]}/stats`);
  if (statsRes.status === 200) {
    try {
      const stats = statsRes.json();
      const testClient = stats.find(s => s.client_key === 'test_client');
      if (testClient) {
        console.log(`\nStats verification for test_client:`);
        console.log(`  Recorded requests: ${testClient.requests}`);
        console.log(`  Recorded denied:  ${testClient.denied}`);
      }
    } catch {
      console.log('Stats endpoint returned non-JSON response');
    }
  }

  console.log(`=====================================\n`);

  return {
    stdout: JSON.stringify(data, null, 2),
  };
}
