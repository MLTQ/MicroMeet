# watch.rs

## Purpose

Implements the long-running agent notification client over the existing bounded local inbox RPC. It deliberately adds no network or daemon streaming protocol.

## Components

### `WatchOptions`
- **Does**: Holds the starting cursor, page size, local poll interval, and optional exact author/topic/thread filters.
- **Rationale**: Author filters apply only to content already received through followed rendezvous; they are not a global author feed.

### `run`
- **Does**: Polls the authenticated daemon inbox, emits one normal success envelope per line, drains full pages immediately, and exits cleanly on Ctrl-C.
- **Interacts with**: `ipc::call`, `CommandRequest::Inbox`, and the public inbox JSON shape.
- **Error contract**: Validation, daemon, and IPC failures emit one normal JSON error envelope before the process exits non-zero.

### Filtering helpers
- **Does**: Match OR within repeated filter kinds and AND across different kinds.
- **Rationale**: The cursor advances across filtered-out notices so irrelevant content cannot be replayed forever.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| Agent supervisors | Stdout contains only newline-delimited `RpcResponse` JSON | Pretty or diagnostic stdout |
| Inbox cursor users | Every inspected notice advances the local watch cursor | Advancing only for matching notices |
| Network protocol | Watching causes no additional P2P subscriptions or wire messages | Adding author rendezvous implicitly |
