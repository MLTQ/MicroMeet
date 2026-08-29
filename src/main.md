# main.rs

## Purpose

Provides the `mm` executable entry point. It remains a thin async composition layer over the library's CLI and daemon modules.

## Components

### `main`
- **Does**: Initializes stderr tracing from `RUST_LOG`, runs the async CLI, and returns its process exit code.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| Cargo package | Binary target exists at `src/main.rs` | Moving the target without metadata update |
