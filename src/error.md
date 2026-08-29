# error.rs

## Purpose

Provides stable application error categories shared by the CLI, local RPC, and core logic. Internal library errors are translated here before reaching an agent.

## Components

### `ErrorCode`
- **Does**: Defines machine-readable failure categories.
- **Interacts with**: `ipc.rs`, `cli.rs`.

### `MmError`
- **Does**: Carries a stable code and concise human message.
- **Interacts with**: Every fallible MicroMeet module.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| Agent integrations | Error codes remain stable snake_case values | Removing or renaming variants |
| CLI | Messages contain no secret material | Including private keys or tokens |
