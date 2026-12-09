# Offline Mode Specification

**Status:** Draft — Phase 1, Task 1.3  
**Owner:** Engineering + Gustav (review)  
**Target:** MagicMerlin gateway + agent + CLI

---

## 1. Problem Statement

When any part of the MagicMerlin stack is unreachable, the assistant should degrade gracefully rather than fail hard. The user asked three concrete questions:

1. What works when the **LLM provider is down**?
2. What works when **Telegram is unreachable**?
3. What works when the **gateway is down but the CLI is used locally**?

This document defines "offline mode" — the set of capabilities that work without external connectivity — and the sync strategy for when connectivity returns.

---

## 2. Scope

**In scope:**
- Local CLI commands that run without a gateway or Telegram
- Cached sessions readable/writable offline
- Outbound message queue persisted to disk, replayed on reconnect
- Local model fallback (Mac Studio) when cloud providers are down
- Deduplication and ordering guarantees for replayed messages

**Out of scope (Phase 2+):**
- Full local LLM inference (depends on LM Studio / mlx-serve being running)
- Multi-device sync
- Offline OAuth / re-authentication

---

## 3. Failure Modes & Behavior

| Scenario | What works offline | What degrades | What fails |
|----------|-------------------|---------------|------------|
| **LLM provider down** | Local model fallback (if configured), cached responses, local CLI commands | Cloud-only models unavailable | Turns requiring a specific cloud model with no local equivalent |
| **Telegram unreachable** | Local CLI, local file ops, scheduled jobs (cron), queue persistence | Outbound Telegram messages | Real-time Telegram delivery; inbound Telegram messages |
| **Gateway down, CLI local** | File-based session cache, local commands, queued outbound | Gateway HTTP API, channel delivery | Anything requiring the gateway process |
| **All three down** | Local CLI commands (read-only session cache, local file ops) | Everything network-dependent | Agent turns requiring a model |

---

## 4. Design

### 4.1 Offline CLI Mode

New CLI subcommand: `magicmerlin agent run --local <message>`

- Runs an agent turn using only local resources:
  - Session state read from/written to the local SQLite cache (`~/.hermes/sessions/`)
  - Model routing prefers local models (llama3.3-70b, qwen2.5-coder-32b) from the model catalog
  - No outbound channel delivery; results written to stdout and the local session log
- If no local model is available, returns a clear error: "no local model available; queueing for later sync"

### 4.2 Cached Sessions

- `SessionManager` already uses SQLite (`agent/src/session.rs`). Add an offline read path:
  - `SessionManager::load_offline(session_id)` — reads from SQLite without contacting the gateway
  - Session writes during offline mode are appended to a local `offline_turns.jsonl` log
  - On reconnect, offline turns are merged into the canonical session (dedup by turn ID/hash)

### 4.3 Outbound Queue for Later Sync

- `MessageQueue` already supports persistence (`new_persistent()`) and dedup (`agent/src/queue.rs`). Extend:
  - Messages destined for Telegram while offline are written to `~/.hermes/queue/offline/` with a timestamp and dedup hash
  - On reconnect, the queue replays persisted messages in order, skipping already-delivered IDs
  - `QueueStatus` exposes `pending_offline` count so the CLI can show "N messages queued for sync"

### 4.4 Local Model Fallback

- Provider router (`providers/src/router.rs`) already supports circuit breakers and failover. Extend:
  - `RoutingPolicy::LocalFirst` — prefer local Mac Studio models, fall back to cloud
  - Health check pings LM Studio / mlx-serve endpoint before routing to a local model
  - If all providers fail, return the most recent cached response for the same input (if available), or a clear "providers unavailable" error

### 4.5 Sync on Reconnect

When connectivity returns:
1. Replay outbound queue in dedup order (skip message IDs already delivered)
2. Merge offline session turns into canonical SQLite session (dedup by turn hash)
3. Resume normal cloud/local routing
4. Emit `magicmerlin_queue_replayed_total` metric with count of replayed messages

---

## 5. Acceptance Criteria

- [ ] `magicmerlin agent run --local "hello"` executes a turn using only local model + cached session, no network required
- [ ] Messages queued during Telegram outage are persisted to disk and replayed on reconnect (test with simulated network outage)
- [ ] Provider router fails over from cloud to local model when cloud returns errors
- [ ] Offline session turns merge cleanly on reconnect without duplication
- [ ] `cargo test` passes; no regressions in existing queue/session/router tests

---

## 6. Files to Modify

| File | Change |
|------|--------|
| `cli/src/offline.rs` (new) | `--local` flag on `agent run` subcommand |
| `agent/src/offline.rs` (new) | Offline session load/save, turn logging |
| `agent/src/queue.rs` (extend) | Offline queue persistence + replay on reconnect |
| `providers/src/router.rs` (extend) | `LocalFirst` routing policy + local health check |
| `agent/src/session.rs` (extend) | `load_offline()` + offline turn merge |
| `docs/offline-mode.md` | This document (kept in sync with implementation) |

---

## 7. Open Questions (for Gustav)

1. Should offline mode block on local model availability, or return a "queue for later" response immediately?
2. What's the maximum offline queue size before we start dropping oldest messages?
3. Should offline turns be marked visually (e.g., `[OFFLINE]`) in the session history?
