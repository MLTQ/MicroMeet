# sync_protocol.rs

## Purpose

Implements MicroMeet's bounded peer history protocol. It exchanges only recent immutable object references; Iroh Blobs carries and verifies the actual bytes.

## Components

### `SyncQuery`
- **Does**: Selects one or more tag/topic/thread routes with newest-first cursor pagination and a bounded limit.

### `SyncObjectRef` / `SyncResponse`
- **Does**: Returns size hints and signed-object routing hints while declaring the response partial.

### `SyncProtocol`
- **Does**: Serves at most four concurrent requests, reuses the universal visible-object policy, and caps request/response bytes.
- **Interacts with**: `store.rs` and `network.rs`.

### `query_peer`
- **Does**: Performs one bounded ALPN request and validates response count/size before use.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| `network.rs` | References remain untrusted until blob hash/signature verification | Treating hints as records |
| Remote peers | `micromeet/sync/1` uses the documented JSON schema | In-place schema reinterpretation |
| Blocking policy | Locally blocked content is not intentionally served | Removing blocked-root filtering |
