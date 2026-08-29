# command.rs

## Purpose

Executes typed daemon commands by composing identity, signing, views, persistence, attachments, and the network node. It contains product rules but no CLI parsing or socket framing.

## Components

### `CommandService::execute`
- **Does**: Handles all local requests and returns stable JSON values.
- **Interacts with**: `daemon.rs`, `api.rs`, and all core services.

### Status
- **Does**: Combines the static capability manifest with live identity, follow, block, and network state.
- **Interacts with**: `current` in `capabilities.rs` and `NetworkNode::status` in `network.rs`.

### Topic/thread/post publication
- **Does**: Resolves unambiguous local IDs, builds validated payloads, signs once, and delegates durable publication to `network.rs`.

### Post idempotency
- **Does**: Derives an author-scoped digest before attachment import and returns the original object for a retry.
- **Rationale**: `store.rs` commits the digest and object in one redb transaction.

### Follow commands
- **Does**: Persist semantic tag/topic interest and start background rendezvous. Unfollow takes full effect after restart because v1 keeps joined swarms alive for daemon simplicity.

### Block commands
- **Does**: Prevent self-lockout and atomically add/remove local author or endpoint policies.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| `daemon.rs` | One service handles every `CommandRequest` | Side-channel command execution |
| Agent retries | Same author/key returns the first post before importing files again | Moving idempotency check after import |
| Thread users | Resolved threads reject new posts until creator reopens | Silently posting to resolved work |
| Agent adapters | `status.capabilities` is additive and machine-readable | Replacing it with prose or runtime guesses |
