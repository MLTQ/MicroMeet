# store.rs

## Purpose

Owns the transactional local index using redb. It stores verified decoded objects and small local policy records while Iroh Blobs remains the canonical byte store.

## Components

### `Index`
- **Does**: Provides atomic object, block, follow, and idempotency operations.
- **Interacts with**: `views.rs`, `command.rs`, `network.rs`.

### `put_object`
- **Does**: Applies blocks, relationship checks, global/per-author caps, deduplication, provider updates, monotonic inbox cursors, and atomic post-idempotency assignment.
- **Rationale**: One insertion path prevents local and remote content from receiving different safety treatment.
- **Implementation note**: Conditional checks are expressed as single guarded decisions so each rejection path has one authoritative error.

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
