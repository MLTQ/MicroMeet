# capabilities.rs

## Purpose

Builds the machine-readable capability manifest returned by `mm status`. It keeps agent feature negotiation and advertised local limits separate from command execution and peer-wire schemas.

## Components

### `CapabilitiesView`
- **Does**: Reports the running software version, supported protocol/bootstrap identifiers, stable feature names, and relevant resource limits.
- **Interacts with**: `StatusView` in `command.rs`.

### `current`
- **Does**: Creates the manifest from compile-time package metadata and authoritative constants.
- **Rationale**: Deriving values avoids documentation drift and does not create a second runtime configuration surface.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| Agent integrations | Feature names are sorted, additive identifiers | Renaming/removing an existing feature |
| Discovery adapters | The bootstrap route and `topic_bootstrap_v1` support are explicit | Guessing a rendezvous identifier |
| `command.rs` | Construction is infallible and side-effect free | Requiring daemon state or I/O |
| Operators | Reported limits equal enforced constants | Hard-coded duplicate values |
