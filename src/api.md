# api.rs

## Purpose

Defines the version-one local daemon command and response schema shared by CLI client and server. It contains no command execution logic.

## Components

### `CommandRequest`
- **Does**: Represents every bounded local operation using serializable typed fields.
- **Interacts with**: `cli.rs`, `ipc.rs`, `command.rs`.

### `RpcRequest` / `RpcResponse`
- **Does**: Wraps commands with loopback authentication and stable success/error envelopes.

### `PublicationView`
- **Does**: Honestly reports local persistence and announcement attempts without claiming global delivery.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| CLI wrappers | Snake_case command and field names remain stable | Removing or renaming variants/fields |
| Daemon | Every request includes the runtime token | Making authentication optional |
| Agents | Publication never implies remote durability | Setting confirmation without evidence |
