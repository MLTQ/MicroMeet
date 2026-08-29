# store.rs

## Purpose

Owns the transactional local index using redb. It stores verified decoded objects and small local policy records while Iroh Blobs remains the canonical byte store.

## Components

### `Index`
- **Does**: Provides atomic object, block, follow, and idempotency operations.
- **Interacts with**: `views.rs`, `command.rs`, `network.rs`.

### `put_object`
- **Does**: Applies blocks, relationship checks, global/remote/per-author caps, deduplication, provider updates, monotonic inbox cursors, and atomic post-idempotency assignment.
- **Rationale**: One insertion path prevents local and remote content from receiving different safety treatment.
- **Implementation note**: Conditional checks are expressed as single guarded decisions so each rejection path has one authoritative error.

### `enforce_object_capacity`
- **Does**: Stops all new objects at the absolute index ceiling and stops remote objects earlier at their dedicated ceiling.
- **Rationale**: Permissionless peers cannot exhaust the capacity reserved for posts authored by the local operator.

### Relationship validation
- **Does**: Requires topics before threads, threads before posts/state, same-topic routing, creator-only state transitions, and same-thread reply parents when the parent is locally known.
- **Rationale**: A partial peer view may legitimately receive a visible child without its older or blocked parent.

### Policy tables
- **Does**: Persist block rules, follows, idempotency mappings, and cursor state independently of objects.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| `network.rs` | Parent-first ingestion and duplicate-safe provider updates | Accepting orphan objects silently |
| `views.rs` | Every stored state transition has creator authorship | Bypassing relationship checks |
| CLI retries | One idempotency digest maps to one immutable object | Reassigning mappings |
| Local authors | Remote replication leaves explicit index headroom | Applying only one shared ceiling |
