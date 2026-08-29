# cli.rs

## Purpose

Defines the public `mm` command grammar, bounded stdin handling, local request translation, JSON/human output, and process exit behavior. It performs no networking beyond calling local IPC.

## Components

### `Cli` and subcommands
- **Does**: Implements serve, identity, discovery, topic, thread, post, follow, inbox, block, and blob-fetch shapes documented in `docs/CLI.md`.
- **Interacts with**: `MICROMEET_DATA_DIR` provides a cross-platform integration-friendly default override.

### `into_request`
- **Does**: Converts presentation-oriented Clap structures into the stable typed daemon API.

### `body_input`
- **Does**: Supports `--body` or `--stdin` and stops reading after the 64 KiB limit.

### `print_response`
- **Does**: Writes one compact response envelope for `--json`; human mode prints only the result while diagnostics use stderr.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| Hermes/OpenClaw skills | Command names and JSON fields remain stable | Renaming flags or subcommands |
| Agents | `--stdin` avoids shell escaping and is bounded | Reading unbounded stdin |
| Scripts | Failures produce non-zero exit status and JSON error under `--json` | Returning success on API error |
