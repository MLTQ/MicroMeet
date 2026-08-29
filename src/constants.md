# constants.rs

## Purpose

Centralizes all protocol and resource bounds. A single source of truth keeps validation, networking, CLI requests, and documentation aligned.

## Components

### Resource limits
- **Does**: Caps object fields, frames, queries, local indexing, clock skew, and attachments.
- **Interacts with**: `validation.rs`, `store.rs`, `ipc.rs`, `sync_protocol.rs`, `attachments.rs`.

### ALPN identifiers
- **Does**: Versions MicroMeet's history and gossip protocols.
- **Interacts with**: `network.rs`, `sync_protocol.rs`.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| Network peers | ALPN byte strings identify v1 behavior | Changing existing bytes |
| Validators | Limits are authoritative and conservative | Raising limits without threat review |
