# MagicMerlin Architecture

## Overview

MagicMerlin is a Rust-first, multi-agent runtime that powers OpenClaw-shaped AI agents. It is designed for local-first operation, production-grade reliability, and extensibility through skills and plugins.

## High-Level Components

```
┌─────────────────────────────────────────────────────────────┐
│                        CLI / Gateway                        │
│  ┌──────────┐  ┌──────────┐  ┌──────────┐  ┌──────────┐   │
│  │  agent   │  │ gateway  │  │  models  │  │ sessions │   │
│  │   run    │  │  start   │  │   list   │  │  list    │   │
│  └──────────┘  └──────────┘  └──────────┘  └──────────┘   │
└─────────────────────────────────────────────────────────────┘
                              │
┌─────────────────────────────────────────────────────────────┐
│                      Gateway (axum HTTP + JSON-RPC)         │
│  ┌─────────────────────────────────────────────────────┐   │
│  │  JSON-RPC methods (agent.run, system.info, etc.)   │   │
│  │  WebSocket for real-time events (agent.partial)    │   │
│  │  Middleware: logging, version headers, metrics     │   │
│  └─────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────┘
                              │
┌─────────────────────────────────────────────────────────────┐
│                    Agent Engine (per-agent)                 │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────┐   │
│  │   Session    │  │   Queue      │  │   Engine     │   │
│  │  (SQLite)    │  │  (persistent)│  │  (turn loop) │   │
│  └──────────────┘  └──────────────┘  └──────────────┘   │
└─────────────────────────────────────────────────────────────┘
                              │
┌─────────────────────────────────────────────────────────────┐
│              Provider Router (circuit breakers + failover)  │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────┐   │
│  │   OpenAI     │  │   Anthropic  │  │   Local      │   │
│  │   Groq       │  │   Mistral    │  │   Provider   │   │
│  │   ... 20+    │  │   ...        │  │   (offline)  │   │
│  └──────────────┘  └──────────────┘  └──────────────┘   │
└─────────────────────────────────────────────────────────────┘
                              │
┌─────────────────────────────────────────────────────────────┐
│                    Channels (Telegram, etc.)                │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────┐   │
│  │   Telegram   │  │   SMS        │  │   Email      │   │
│  │   (login)    │  │   (send)     │  │   (send)     │   │
│  └──────────────┘  └──────────────┘  └──────────────┘   │
└─────────────────────────────────────────────────────────────┘
                              │
┌─────────────────────────────────────────────────────────────┐
│                  Plugins / Skills (sandboxed)               │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────┐   │
│  │   Discovery  │  │   Execution  │  │   Sandbox    │   │
│  │   (skills)   │  │   (scripts)  │  │   (deny-list)│   │
│  └──────────────┘  └──────────────┘  └──────────────┘   │
└─────────────────────────────────────────────────────────────┘
```

## Component Details

### CLI (`cli/`)
The command-line interface. Entry point for all user interactions:
- `agent run` — Run an agent turn (supports `--local` for offline mode)
- `gateway start|stop|restart|status` — Manage the gateway daemon
- `models list|status|auth|set|test` — Model management
- `agents list|add|remove|config|show|env|logs` — Agent management
- `channels list|login|logout|status|restart|send|test` — Channel management

### Gateway (`gateway/`)
The central HTTP/JSON-RPC server. Routes method calls to the appropriate handler:
- `agent.run` — Execute an agent turn
- `system.info` — Return version, uptime, platform, PID
- `plugins.install` — Install a plugin from git or local path
- `subagents.list|spawn|kill|status` — Subagent management
- WebSocket endpoint for real-time `agent.partial` events

### Agent Engine (`agent/`)
Per-agent turn loop. Each agent has:
- A **session** (SQLite-backed, linear message history)
- A **queue** (persistent, debounced, deduplicated message queue)
- An **engine** (the turn loop that processes messages through tools and LLM)

### Provider Router (`providers/`)
Routes LLM requests to the appropriate provider with:
- **Circuit breakers** — Open after N consecutive failures, half-open after cooldown
- **Failover** — Try next provider on failure
- **Rate limits** — Token bucket per provider
- **Local provider** — For offline/local model execution

### Sessions (`sessions/`)
Session record management. Session records are linear (no branching/checkpointing):
- `upsert_session` — Create or update a session record
- `load_or_create` — Load existing session or create new
- `compact_now` — Force session compaction

### Queue (`agent/queue/`)
Persistent message queue with:
- **Debounce** — Wait for quiet period before processing
- **Priority** — Higher priority messages processed first
- **Dedup** — Skip duplicate messages
- **Abort signaling** — Cancel in-flight operations
- **Disk persistence** — Survive restarts

### Scheduler (`gateway/scheduler/`)
Cron-based scheduling for recurring jobs:
- `every:N` — Run every N seconds
- `cron:expr` — Standard cron expression
- No RRULE, timezone conversion, or catch-up execution (planned)

### Plugins / Skills (`plugins/`)
Skill discovery and execution:
- **Discovery** — Scan skills directory for `.skill` files
- **Dependency checking** — Validate required env vars and binaries
- **Execution** — Run skill scripts with args
- **Sandbox** — Deny-list based execution restrictions (planned)

### Storage (`storage/`)
SQLite-based persistent storage for sessions, queue, and state.

### Config (`config/`)
Configuration management with:
- Sandbox rules
- Tool deny lists
- Trusted proxies
- Workspace path validation

### Logging (`logging/`)
Tracing-based structured logging.

## Data Flow

### Agent Turn (online mode)
1. CLI calls `agent.run` via gateway JSON-RPC
2. Gateway enqueues the run, waits for turn
3. Gateway loads/creates agent session
4. Engine runs the turn: message → tools → LLM → reply
5. Reply sent back through gateway to CLI

### Agent Turn (offline mode, `--local`)
1. CLI calls `agent.run --local` with `offline: true` param
2. Gateway routes to offline handler
3. Local model provider used instead of remote providers
4. Session loaded from local cache
5. Outbound messages queued for later delivery
6. Reply returned to CLI

### Plugin Execution
1. Skill discovered from skills directory
2. Dependencies checked (env vars, binaries)
3. Script executed in sandbox (deny-list enforced)
4. Output captured and returned

## Design Principles

1. **Local-first**: Core agent logic runs locally; remote providers are optional
2. **Offline-capable**: Queue persistence enables message replay after reconnection
3. **Observable**: Structured logging + metrics endpoint for production monitoring
4. **Sandboxed**: Plugins run with deny-list restrictions
5. **Versioned**: API version headers for forward compatibility
6. **Extensible**: Skills and plugins can be added without modifying core

## Offline Mode

When the LLM provider is unreachable or the gateway is down:
- Local model provider serves as fallback
- Outbound messages are persisted to the queue
- Sessions are loaded from local cache
- When connectivity returns, queued messages are replayed

See `docs/offline-mode.md` for the detailed specification.

## Observability

- Structured tracing logs throughout the codebase
- Metrics endpoint at `/metrics` (Prometheus format)
- Health check at `/health`
- Version header `X-API-Version` on all responses

See `docs/observability.md` for the detailed specification.

## Plugin Sandboxing

- Skills execute scripts with argument passing
- Deny-list prevents dangerous operations (network, filesystem writes outside workspace)
- Dependency validation before execution
- Resource limits (timeout, memory)

## API Versioning

- All gateway responses include `X-API-Version: 1.0.0`
- `system.info` returns the API version
- Backward-compatible changes are additive only
- Breaking changes require a new major version
