# network.rs

## Purpose

Owns MicroMeet's persistent Iroh endpoint, blob provider, Gossip mesh, DHT tag rendezvous, publication, and verified remote ingestion. It is the only module that turns untrusted network hints into index insertion attempts.

## Components

### `NetworkNode::start`
- **Does**: Loads the persistent blob store, binds the stable Iroh identity, installs official Mainline address lookup, registers blocked wrappers around Gossip, Blobs, and sync ALPNs, and joins the topic bootstrap route when online.
- **Rationale**: Offline mode uses the same object and daemon model without relays or discovery.

### Blob provider policy
- **Does**: Intercepts blob requests and refuses hidden social objects or attachments referenced only by hidden objects.
- **Rationale**: Reversible local hiding also stops intentional replication without deleting local bytes.

### `ensure_tag` / `run_tag`
- **Does**: Joins deterministic DTT rendezvous, tracks exact peers, listens for compact announcements, triggers bounded newest-first history sync, and repeats non-overlapping pulls every deterministically jittered 20–40 seconds.
- **Rationale**: Gossip can report a neighbor just before its sync ALPN is ready, while a stable neighbor can also miss one initial attempt; short startup retries plus bounded anti-entropy provide convergence without a global crawler or synchronized polling bursts.

### Topic bootstrap route
- **Does**: Automatically joins `micromeet:topics`, announces every local topic root there, and rejects non-topic announcements/references received through it.
- **Interacts with**: `route_allows_kind` in `bootstrap.rs` and bootstrap selection in `sync_protocol.rs`.
- **Rationale**: Nodes can learn semantic tags without knowing a DHT key in advance while thread and post traffic remains scoped to selected semantic routes.
- **Tested edge**: A direct peer sync discovers a remote topic without following its semantic tag and proves that its child thread remains absent.

### Neighbor announcement replay
- **Does**: Replays at most 32 recent visible object references to direct neighbors when a new neighbor appears.
- **Interacts with**: `recent_refs` in `sync_protocol.rs` and the existing v1 Gossip announcement shape.
- **Rationale**: A peer running an older client can still recover posts that were created while no live Gossip neighbor existed.

### `publish`
- **Does**: Stores and persistently tags canonical signed bytes, indexes once, joins publication routes, and announces only a compact reference; topic roots additionally use the bootstrap route.

### Remote ingestion
- **Does**: Pre-filters author/provider hints, verifies remote blob size before full download, checks hash/signature/type relationships, fetches required roots, indexes, and pins accepted social objects.
- **Rationale**: Reply parents may remain missing in a deliberately partial view.
- **Implementation note**: Dependency work is depth-bounded and large verified-object queue entries use indirection to keep the worker state compact.

### Deterministic convergence test
- **Does**: Starts two direct local nodes, synchronizes roots, stops one node, publishes while it is absent, restarts it with the same data directory, and verifies history recovery.
- **Rationale**: Protects the offline-post regression without depending on public DHT records, relays, or timing.

### `NetworkStatus`
- **Does**: Reports local endpoint, aggregate neighbor/sync/object state, and deterministic per-tag peer IDs/counts plus last sync attempt/success/error details.
- **Rationale**: Operators can distinguish an idle tag from a failed or recently successful sync without treating status as a global delivery claim.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| `command.rs` | Successful publication means locally pinned and indexed | Returning before local persistence |
| Peers | DHT discovers endpoints, Gossip carries <=4 KiB hints, Blobs carries signed bytes, and v1 sync remains wire-compatible | Sending post bodies over Gossip/DHT or changing v1 route/ALPN schemas |
| Bootstrap peers | Only topic-root references are sent, served, or accepted on `micromeet:topics` | Routing thread children through bootstrap |
| `store.rs` | Remote objects use the exact same insertion path as local objects | Direct database writes |
| Blocking | Blocked authors/providers are skipped and every ALPN is endpoint-wrapped | Adding an unwrapped ALPN |
| Agent diagnostics | Per-tag status is local observation, sorted by semantic tag, with sorted current peer IDs | Removing timestamps/errors/peer IDs or claiming global state |
| Resource bounds | One sync per tag-peer can be in flight; replay and history pages are capped | Unbounded retry tasks, replay floods, or full-history scans per tick |
| Regression suite | Direct endpoint addresses exercise the same sync and blob-ingestion path as discovered peers | Replacing recovery with index copying or mocks |
