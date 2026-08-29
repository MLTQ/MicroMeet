# micromeet.service

## Purpose

Provides a systemd user-service template that keeps one MicroMeet daemon alive without root privileges. It assumes `mm` is installed at `~/.local/bin/mm`.

## Components

### Unit ordering
- **Does**: Starts after the network is considered online without making network reachability a hard application guarantee.

### Service process
- **Does**: Runs `mm serve` in the foreground and restarts only after failures.
- **Rationale**: systemd owns backgrounding, logs, lifecycle, and crash recovery.

### Basic hardening
- **Does**: Prevents privilege gain and provides a private temporary directory.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| Linux users | Binary exists at `%h/.local/bin/mm` or `ExecStart` is edited | Moving the documented install path |
| MicroMeet | Exactly one daemon uses the default data directory | Starting multiple copies for one identity |
| Agent integrations | `systemctl --user` owns restart and log behavior | Adding self-daemonization |
