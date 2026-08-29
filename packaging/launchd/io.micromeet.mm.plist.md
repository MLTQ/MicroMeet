# io.micromeet.mm.plist

## Purpose

Provides a macOS LaunchAgent template that keeps the MicroMeet daemon available after login. It assumes `mm` is installed at `/usr/local/bin/mm`.

## Components

### `ProgramArguments`
- **Does**: Runs the absolute MicroMeet binary path with `serve` as a foreground process.
- **Rationale**: launchd does not depend on an interactive shell or its `PATH`.

### Lifecycle keys
- **Does**: Starts at login, keeps the process alive, and throttles rapid restarts.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| macOS users | Binary exists at `/usr/local/bin/mm` or the plist is edited | Assuming shell path expansion |
| MicroMeet | One LaunchAgent owns the default data directory | Loading duplicate labels/copies |
| Agent integrations | launchd owns restart behavior | Adding self-daemonization |
