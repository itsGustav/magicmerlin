# Observability Specification

## Overview

MagicMerlin provides production-grade observability through structured logging, metrics, and health checks. This document specifies the metrics endpoint, health checks, and instrumentation strategy.

## Metrics Endpoint

### Endpoint: `GET /metrics`

Returns Prometheus-format metrics on port 9090 (configurable via `MAGICMERLIN_METRICS_PORT`).

### Metrics

| Metric | Type | Labels | Description |
|--------|------|--------|-------------|
| `magicmerlin_agent_turns_total` | Counter | agent, status | Total agent turns by status (success, error, aborted) |
| `magicmerlin_agent_turn_duration_seconds` | Histogram | agent | Agent turn duration in seconds |
| `magicmerlin_provider_requests_total` | Counter | provider, model, status | Total provider requests by status |
| `magicmerlin_provider_request_duration_seconds` | Histogram | provider, model | Provider request duration |
| `magicmerlin_queue_messages_total` | Counter | status | Total queued messages by status (enqueued, processed, failed) |
| `magicmerlin_queue_depth` | Gauge | | Current queue depth |
| `magicmerlin_sessions_total` | Gauge | | Total active sessions |
| `magicmerlin_plugins_total` | Gauge | | Total loaded plugins |
| `magicmerlin_uptime_seconds` | Gauge | | Gateway uptime in seconds |
| `magicmerlin_info` | Gauge | version | Gateway build info (always 1) |

### Example Output

```
# HELP magicmerlin_agent_turns_total Total agent turns by status
# TYPE magicmerlin_agent_turns_total counter
magicmerlin_agent_turns_total{agent="merlin",status="success"} 42
magicmerlin_agent_turns_total{agent="merlin",status="error"} 3

# HELP magicmerlin_uptime_seconds Gateway uptime in seconds
# TYPE magicmerlin_uptime_seconds gauge
magicmerlin_uptime_seconds 3600
```

## Health Check

### Endpoint: `GET /health`

Returns JSON with service health status:

```json
{
  "status": "ok",
  "version": "1.0.0",
  "uptime_seconds": 3600,
  "platform": "macos",
  "arch": "aarch64",
  "pid": 12345,
  "checks": {
    "database": "ok",
    "queue": "ok",
    "providers": {
      "openai": "ok",
      "anthropic": "degraded",
      "local": "ok"
    }
  }
}
```

## Tracing

MagicMerlin uses the `tracing` crate for structured logging throughout the codebase:

- **agent engine**: Turn start/end, tool calls, LLM requests
- **gateway**: Request/response, WebSocket events, plugin installs
- **provider**: Request retries, circuit breaker state changes, failover
- **queue**: Enqueue, dequeue, dedup hits, abort signals
- **sessions**: Load, create, compact, upsert

Log levels:
- `ERROR` — Failures requiring attention
- `WARN` — Degraded operation, retries, fallbacks
- `INFO` — Normal operation (turns, starts, stops)
- `DEBUG` — Detailed tracing (tool inputs/outputs, token counts)
- `TRACE` — Fine-grained internal state

## Integration

### With Local LLM Stack (Mac Studio)

The local model router (`mlx-serve :8090`) emits its own metrics. MagicMerlin's provider router wraps these with circuit breaker state and request duration histograms.

### With Hermes Agent

When running under Hermes Agent, metrics are scraped by the Hermes monitoring pipeline. The `X-API-Version` header enables version-aware scraping.

## Configuration

| Env Var | Default | Description |
|---------|---------|-------------|
| `MAGICMERLIN_METRICS_PORT` | `9090` | Metrics HTTP server port |
| `MAGICMERLIN_METRICS_ENABLED` | `true` | Enable metrics endpoint |
| `MAGICMERLIN_LOG_LEVEL` | `info` | Tracing log level |
| `MAGICMERLIN_LOG_FORMAT` | `json` | Log format (json or pretty) |

## Implementation Notes

- Metrics are collected in-memory and exposed via the `/metrics` endpoint
- No external metrics backend required (Prometheus scrapes the endpoint)
- Circuit breaker state transitions are logged as tracing events
- Provider failover events increment the error counter and are logged at WARN level
