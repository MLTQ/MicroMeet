# paths.rs

## Purpose

Resolves all per-installation files from one explicit or platform-native data directory. Tests and multiple agents can isolate themselves with `--data-dir`.

## Components

### `AppPaths`
- **Does**: Names the identity, redb index, Iroh blob store, and daemon runtime record.
- **Interacts with**: `main.rs`, `daemon.rs`, `network.rs`.

### `discover` / `from_base`
- **Does**: Uses platform application directories or a caller override.

### `prepare`
- **Does**: Creates only the known application and blob directories.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| CLI and daemon | The same `--data-dir` resolves identical files | Per-command path divergence |
| Tests | `from_base` has no global side effects | Ignoring the supplied base |
