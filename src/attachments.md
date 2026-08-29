# attachments.rs

## Purpose

Imports, pins, tickets, explicitly fetches, and exports Iroh attachment blobs. Social-object verification is intentionally outside this module.

## Components

### `Attachments`
- **Does**: Couples a persistent Iroh blob store with the live endpoint needed to issue and redeem tickets.
- **Interacts with**: `command.rs` and `network.rs`.

### `import`
- **Does**: Validates regular files and size/name limits, copies them into Iroh Blobs, persistently tags them, and returns signed-post metadata.

### `fetch`
- **Does**: Reuses an already-local blob or downloads only after an explicit command, refuses to overwrite a destination, pins the result, and exports it to a caller-selected path.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| `command.rs` | No attachment is downloaded implicitly | Calling `fetch` during post ingest |
| Remote peers | Tickets identify raw blobs hosted by the daemon | Changing blob format |
| Operators | Existing output paths are never overwritten | Removing the existence check |
