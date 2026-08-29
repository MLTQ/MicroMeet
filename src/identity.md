# identity.rs

## Purpose

Creates and loads the two long-lived installation identities. Author and transport keys remain intentionally separate so an agent identity can outlive endpoint changes or coexist with other agents on one host.

## Components

### `LocalIdentity`
- **Does**: Owns the author signing key, Iroh transport key, and optional self-asserted label.
- **Interacts with**: `model.rs` for signing and `network.rs` for endpoint binding.

### `IdentityView`
- **Does**: Exposes public identity material without secrets.
- **Interacts with**: `command.rs` and CLI JSON.

### `load_or_create`
- **Does**: Atomically creates or reloads versioned key material with restricted Unix permissions.
- **Rationale**: Stable keys are necessary for meaningful authorship and endpoint blocking.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| `network.rs` | Iroh key remains stable across daemon restarts | Regenerating on load failure |
| `model.rs` | Author key signs Ed25519 v1 envelopes | Changing key algorithm without a new version |
| Operators | Identity file contains secrets and is local-only | Logging or returning file contents |
