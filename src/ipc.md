# ipc.rs

## Purpose

Implements cross-platform, token-authenticated loopback communication between `mm` commands and the single daemon. Frames are length-prefixed and bounded before allocation.

## Components

### `RuntimeInfo` / `RuntimeGuard`
- **Does**: Publishes the ephemeral port and secret token with restricted permissions and removes only its own runtime record on shutdown.

### `bind`
- **Does**: Selects a loopback-only port and atomically writes daemon metadata.

### `call`
- **Does**: Loads the runtime token, applies connection/command timeouts, and exchanges one request per connection.

### `read_frame` / `write_frame`
- **Does**: Enforces the 1 MiB cap before reading or writing payload bytes.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| `daemon.rs` | Listener accepts only loopback connections and every request is token checked | Binding non-loopback |
| CLI | Stale/missing runtime yields `daemon_unavailable` | Exposing raw socket errors |
| Security model | Runtime token never appears in normal output | Serializing token in status |
