# validation.rs

## Purpose

Applies all structural and resource limits to signed payloads before indexing. Validation is deterministic except for the explicit bounded future-clock check.

## Components

### `validate_payload`
- **Does**: Checks field sizes, counts, IDs, timestamps, empty-content rules, and attachment metadata.
- **Interacts with**: `model.rs` during signing and verification.

### `validate_tag`
- **Does**: Enforces normalized lowercase ASCII namespaced rendezvous tags and rejects the reserved internal bootstrap route.
- **Interacts with**: CLI commands and DHT discovery.
- **Rationale**: User topics cannot opt child posts into the topic-root-only global discovery stream.

### `validate_id`
- **Does**: Validates complete BLAKE3 object/hash identifiers at the wire boundary.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| `model.rs` | Every signed or verified payload passes these checks | Bypassing validation |
| `network.rs` | Accepted objects cannot exceed documented resource limits | Loosening a bound |
| CLI | Prefixes are resolved locally before this validator | Accepting ambiguous prefixes here |
| Bootstrap policy | `micromeet:topics` cannot appear in signed user tag lists | Treating the reserved route as a semantic tag |
