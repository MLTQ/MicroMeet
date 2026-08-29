# model.rs

## Purpose

Defines MicroMeet's complete version-one signed object model and canonical envelope codec. This file is the authoritative cryptographic wire contract.

## Components

### `ObjectKind` and `ObjectPayload`
- **Does**: Enumerates immutable topic roots, thread roots, posts, and thread state transitions.
- **Interacts with**: `validation.rs`, `store.rs`, `sync_protocol.rs`.
- **Rationale**: Routing helpers borrow IDs from either the payload or immutable object's own ID without allocation.

### Payload structs
- **Does**: Carry semantic tags, routing IDs, bodies, attachment references, timestamps, and self-asserted author labels.
- **Rationale**: Thread roots double as opening posts to avoid a redundant object type.

### `SignedEnvelopeV1`
- **Does**: Stores exact payload bytes, author public key, kind, version, and signature in deterministic JSON.
- **Interacts with**: Iroh Blobs through `network.rs`.

### `sign_object` / `verify_envelope`
- **Does**: Produces and verifies domain-separated Ed25519 signatures and BLAKE3 object IDs.
- **Rationale**: Canonical reserialization of both payload and envelope rejects alternate encodings that could create ambiguous signed representations.
- **Tested edge**: A correctly signed payload with only extra JSON whitespace is still rejected as non-canonical.

### `normalize_tags`
- **Does**: Lowercases, trims, sorts, and deduplicates rendezvous tags.
- **Rationale**: Canonical tag order is covered by round-trip signing tests.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| Network peers | Signature domain and envelope bytes remain stable for v1 | Any field/order/domain change |
| `store.rs` | IDs are 64-character BLAKE3 hex strings | Changing hash representation |
| Agent integrations | Payload field names are stable additive JSON | Renaming or reinterpreting fields |
