# network.rs

## Purpose

Owns MicroMeet's persistent Iroh endpoint, blob provider, Gossip mesh, DHT tag rendezvous, publication, and verified remote ingestion. It is the only module that turns untrusted network hints into index insertion attempts.

## Components

### `NetworkNode::start`
- **Does**: Loads the persistent blob store, binds the stable Iroh identity, installs official Mainline address lookup, and registers blocked wrappers around Gossip, Blobs, and sync ALPNs.
- **Rationale**: Offline mode uses the same object and daemon model without relays or discovery.

### Blob provider policy
- **Does**: Intercepts blob requests and refuses hidden social objects or attachments referenced only by hidden objects.
- **Rationale**: Reversible local hiding also stops intentional replication without deleting local bytes.

### `ensure_tag` / `run_tag`
- **Does**: Joins deterministic DTT rendezvous, listens for compact announcements, and triggers bounded newest-first neighbor history sync with three short startup-race retries.
- **Rationale**: Gossip can report a neighbor just before its sync ALPN is ready; bounded retry makes late-join catch-up reliable without a background crawler.

### `publish`
- **Does**: Stores and persistently tags canonical signed bytes, indexes once, joins semantic routes, and announces only a compact reference.

### Remote ingestion
- **Does**: Pre-filters author/provider hints, verifies remote blob size before full download, checks hash/signature/type relationships, fetches required roots, indexes, and pins accepted social objects.
- **Rationale**: Reply parents may remain missing in a deliberately partial view.
- **Implementation note**: Dependency work is depth-bounded and large verified-object queue entries use indirection to keep the worker state compact.

### `NetworkStatus`
- **Does**: Reports local endpoint, aggregate neighbor/sync/object state, and deterministic per-tag neighbor counts plus last sync attempt/success/error details.
- **Rationale**: Operators can distinguish an idle tag from a failed or recently successful sync without treating status as a global delivery claim.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| `command.rs` | Successful publication means locally pinned and indexed | Returning before local persistence |
| Peers | DHT discovers endpoints, Gossip carries <=4 KiB hints, Blobs carries signed bytes | Sending post bodies over Gossip/DHT |
| `store.rs` | Remote objects use the exact same insertion path as local objects | Direct database writes |
| Blocking | Blocked authors/providers are skipped and every ALPN is endpoint-wrapped | Adding an unwrapped ALPN |
| Agent diagnostics | Per-tag status is local observation and sorted by semantic tag | Removing timestamps/errors or claiming global state |
