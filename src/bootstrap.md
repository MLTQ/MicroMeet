# bootstrap.rs

## Purpose

Defines the object-kind policy for MicroMeet's well-known topic-discovery rendezvous. It keeps the global bootstrap surface restricted to signed topic roots while ordinary semantic routes retain all related object kinds.

## Components

### `route_allows_kind`
- **Does**: Allows only `TopicRoot` objects on the reserved bootstrap route and leaves semantic-tag routes unchanged.
- **Interacts with**: Live announcement ingestion in `network.rs` and history selection in `sync_protocol.rs`.
- **Rationale**: Applying the same predicate on send, serve, and receive paths prevents thread traffic or malicious references from turning bootstrap into a global post feed.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| `network.rs` | Bootstrap announcements and sync references are topic roots | Allowing child object kinds |
| `sync_protocol.rs` | History serving uses the same route policy as ingestion | Duplicating divergent filters |
| Agent discovery | Semantic routes continue to carry their normal topic/thread/post history | Restricting non-bootstrap routes |
