# daemon.rs

## Purpose

Composes the persistent identity, transactional index, Iroh node, command service, and authenticated local listener. The daemon is MicroMeet's sole mutable process.

## Components

### `run`
- **Does**: Initializes services, publishes runtime information, accepts loopback clients, handles Ctrl-C, and gracefully shuts down Iroh/Blobs.

### Connection limits
- **Does**: Caps active local clients at 32 and discards non-loopback addresses.

### `handle_connection`
- **Does**: Authenticates the runtime token and serializes command execution behind one mutex.
- **Rationale**: A true single-writer command stream prevents retry and attachment-import races even when multiple agents invoke the CLI concurrently.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| CLI | Runtime file exists only while the daemon owns the listener | Leaving stale records on clean shutdown |
| Persistence | Commands execute one at a time | Removing the command mutex without transactional redesign |
| Blob hosting | Shutdown flushes through the Iroh router | Dropping the router without shutdown |
