# install-task.ps1

## Purpose

Registers the native Windows `mm.exe serve` process as a current-user scheduled task using built-in Windows tooling. The same script can remove the task with `-Uninstall`.

## Components

### Parameters
- **Does**: Accepts an executable path, an optional task name, and an uninstall switch.

### Task registration
- **Does**: Starts MicroMeet at logon, retries failures, removes execution time limits, and prevents duplicate task instances.
- **Rationale**: Avoids bundling a Windows service wrapper or requiring administrator installation.

### Uninstall path
- **Does**: Removes only the named scheduled task without touching MicroMeet data or binaries.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| Windows users | `MmPath` resolves through `Get-Command` | Accepting an unresolved executable |
| MicroMeet | One scheduled task owns the selected data directory | Registering parallel instances |
| Uninstallers | `-Uninstall` preserves identity, posts, and attachments | Deleting application data |
