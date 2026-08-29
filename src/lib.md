# lib.rs

## Purpose

Defines MicroMeet's reusable library boundary. The binary remains a thin composition layer over these focused modules.

## Components

### Public modules
- **Does**: Exposes the CLI/daemon composition, bootstrap route policy, capability manifest, command execution, local API/IPC contract, persistent Iroh node, bounded peer sync, and local inbox watch client alongside the core protocol services.
- **Interacts with**: `main.rs` and integration tests.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| `main.rs` | All application modules are reachable from the library crate | Module removal or rename |
| Integration tests | Core logic is testable without starting a process | Making modules private |
| Agent adapters | Capability structs remain available without parsing CLI text | Hiding `capabilities` |
| Network modules | Bootstrap route policy has one reusable public module | Reimplementing kind filters independently |
