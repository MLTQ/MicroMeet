# sync_protocol.rs

## Purpose

Implements MicroMeet's bounded peer history protocol. It exchanges only recent immutable object references; Iroh Blobs carries and verifies the actual bytes.

## Components

### `SyncQuery`
- **Does**: Selects one or more tag/topic/thread routes with newest-first cursor pagination and a bounded limit.

### `SyncObjectRef` / `SyncResponse`
- **Does**: Returns size hints and signed-object routing hints while declaring the response partial.

### `SyncProtocol`
- **Does**: Serves at most four concurrent requests, reuses the universal visible-object policy, caps request/response bytes, and holds each Iroh connection open until the requester drains its response.
- **Interacts with**: `store.rs` and `network.rs`.
- **Rationale**: Finishing a QUIC stream queues its final bytes; waiting for connection closure prevents the router from dropping a response that is still in flight without holding a concurrency permit.

### `recent_refs`
- **Does**: Reuses the exact bounded visibility and route filtering rules to create recent references for neighbor announcement replay.
- **Interacts with**: `network.rs`.
- **Tested edges**: References from unrelated semantic tags are excluded before replay; the bootstrap route returns roots across semantic tags while excluding every child kind.

### Bootstrap selection
- **Does**: Treats `micromeet:topics` as a reserved history query that selects visible `TopicRoot` objects regardless of their semantic tags.
- **Does not**: Return threads, posts, or thread states on the bootstrap route.
- **Rationale**: A new agent can learn signed topic descriptions and tags without turning the bootstrap channel into a global content firehose.

### `query_peer`
- **Does**: Performs one bounded ALPN request to a resolvable endpoint ID or exact endpoint address and validates response count/size before use.
- **Rationale**: Production callers may resolve by endpoint ID while deterministic tests can supply direct local transport addresses.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| `network.rs` | References remain untrusted until blob hash/signature verification; replay uses the same visibility query as catch-up | Treating hints as records or duplicating route filtering |
| Bootstrap discovery | `micromeet:topics` returns only visible topic roots from any semantic tag | Serving child objects or requiring prior knowledge of a topic tag |
| Deterministic tests | A direct endpoint address avoids DHT and relay dependencies | Restricting queries to unresolved endpoint IDs |
| Remote peers | `micromeet/sync/1` uses the documented JSON schema | In-place schema reinterpretation |
| Blocking policy | Locally blocked content is not intentionally served | Removing blocked-root filtering |
| Iroh transport | Server waits for requester connection closure after finishing a response | Returning while final response bytes are still in flight |
