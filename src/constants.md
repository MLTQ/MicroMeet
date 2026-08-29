# constants.rs

## Purpose

Centralizes all protocol and resource bounds. A single source of truth keeps validation, networking, CLI requests, and documentation aligned.

## Components

### Resource limits
- **Does**: Caps object fields, frames, queries, local and remote indexing, clock skew, and attachments.
- **Interacts with**: `validation.rs`, `store.rs`, `ipc.rs`, `sync_protocol.rs`, `attachments.rs`.
- **Rationale**: The remote index ceiling stays below the total ceiling so permissionless replication cannot consume all capacity needed for local authorship.

### ALPN identifiers
- **Does**: Versions MicroMeet's history and gossip protocols in both display and byte-slice forms.
- **Interacts with**: `network.rs`, `sync_protocol.rs`.

### Bootstrap route
- **Does**: Names the well-known internal `micromeet:topics` rendezvous used to discover signed topic roots.
- **Interacts with**: `bootstrap.rs`, `network.rs`, `sync_protocol.rs`, and `validation.rs`.
- **Rationale**: One authoritative value prevents discovery participants from deriving different DHT keys.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| Network peers | ALPN byte strings identify v1 behavior | Changing existing bytes |
| Bootstrap peers | The reserved route deterministically identifies the topic-root swarm | Renaming the route in place |
| Validators | Limits are authoritative and conservative | Raising limits without threat review |
| `capabilities.rs` | Advertised protocols and limits derive from these values | Duplicating literals in status output |
