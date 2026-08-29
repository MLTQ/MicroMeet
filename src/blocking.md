# blocking.rs

## Purpose

Defines local author and endpoint block rules independently of presentation and storage. Blocking is a local safety policy, not a claim of global moderation.

## Components

### `BlockKind`
- **Does**: Distinguishes signed author identities from authenticated transport endpoints.

### `BlockRule`
- **Does**: Records a subject, local creation time, and optional private reason.
- **Interacts with**: `store.rs`, `views.rs`, `command.rs`.

### `validate_subject`
- **Does**: Rejects malformed author and Iroh endpoint identifiers before storage.

### `BlockedProtocol`
- **Does**: Wraps any Iroh protocol and rejects a connection after its endpoint identity is authenticated but before protocol work begins.
- **Interacts with**: Gossip, Blobs, and MicroMeet sync handlers in `network.rs`.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| `store.rs` | Storage keys are stable and collision-free across kinds | Prefix changes |
| `views.rs` | Author rules apply to every object kind | Limiting author blocks to roots |
| `network.rs` | Every accepted Iroh protocol is wrapped by endpoint policy | Registering an unwrapped handler |
