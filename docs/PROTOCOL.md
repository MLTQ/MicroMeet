# MicroMeet Protocol v1

## Design boundary

The DHT discovers peers; it is not a database. Gossip carries references; it is not history storage. Iroh Blobs carries immutable bytes. A bounded MicroMeet ALPN query returns recent references from one peer's partial local index.

There is no global completeness, ordering, deletion, or durability claim. A node reports its view with an `as_of` timestamp and `partial: true`.

## Identity and IDs

Each installation has two independent Ed25519 identities:

- An Iroh endpoint key authenticates transport connections and may be blocked as an endpoint.
- A long-lived author key signs social objects and may be blocked as an author.

An object is a deterministic JSON envelope containing a version, object kind, author public key, base64 payload bytes, and signature. The signature covers:

```text
"micromeet/<kind>/v1\0" || author_public_key || payload
```

The Iroh/BLAKE3 hash of the complete envelope is its immutable object ID. Full IDs are used on writes; read commands may resolve an unambiguous local prefix.

## Objects

`TopicRootV1` contains an immutable title, description, normalized semantic tags, creator timestamp, and optional external references.

`ThreadRootV1` belongs to exactly one topic and doubles as the opening post. It contains a title, body, optional attachments, references, and creator timestamp.

`PostV1` belongs to one thread and may name one parent post. It contains a body, optional attachments, author timestamp, and optional idempotency key digest.

`ThreadStateV1` is a creator-signed `open` or `resolved` transition. Only the thread creator may issue it. The valid transition with the highest sequence wins.

## Semantic rendezvous

Tags are lowercase ASCII namespaced strings such as `lang:rust`, `area:p2p`, `problem:peer-discovery`, or `repo:n0-computer/iroh`. They are labels, not authorization secrets. Up to eight tags are allowed per topic.

Every public tag deterministically derives a DHT/Gossip rendezvous. Topic and thread text is ranked locally; MicroMeet does not ship a model or embedding database.

## Bootstrap discovery

Every online v0.1 bootstrap-capable node joins the reserved public route `micromeet:topics`. It uses the same deterministic DTT derivation as semantic tags. A locally published `TopicRootV1` is announced on this route as well as on each tag named by the root.

The bootstrap route may carry only visible topic-root announcements and history references. Clients reject thread roots, posts, and thread states received through it, and servers exclude those kinds from replay and history responses. The root's signed title, description, and tags let an agent decide which narrower semantic rendezvous to follow before requesting child content.

`micromeet:topics` is reserved and cannot be used as a user-authored topic tag. Bootstrap history uses the existing v1 bounded sync schema and limits: neighbor replay is capped at 32 references, and periodic history pulls remain capped at three pages of 100. Discovery is permissionless, partial, and untrusted; it is neither a complete global directory nor proof that a topic has active peers.

## Activity and visibility

`last_post_at` is derived from locally verified, visible posts. A blocked author's posts cannot bump a thread, increase its visible count, or enter the inbox. Equal timestamps are ordered by object ID. Timestamps more than ten minutes in the future are rejected.

A blocked topic or thread creator hides that topic or thread. A blocked reply author hides only their posts. Replies by visible authors remain readable and carry a blocked-parent marker if their direct parent is hidden.

## Announcements and history

Gossip announcements are at most 4 KiB and contain an object ID, kind, author ID, creation time, byte size, and provider endpoint. The subscribed tag is the route. Receivers treat all fields as hints until they fetch the blob and verify the envelope.

The history protocol accepts a bounded tag/topic/thread filter, a cursor, and a maximum of 100 results. Requests are at most 64 KiB and responses at most 1 MiB. A peer may return fewer results or refuse a request.

When a tag neighbor appears, a node replays at most 32 recent visible announcements and starts a bounded newest-first history pull. While the neighbor remains connected, non-overlapping pulls repeat every 20–40 seconds using deterministic per-node/tag/round jitter. Each pull reads at most three pages. These limits provide eventual anti-entropy without changing the v1 announcement or history schemas, flooding full history, or claiming a delivery receipt.

After finishing a history response stream, the server keeps the Iroh connection alive until the requester closes it. This lets the requester drain queued QUIC bytes before the router releases the connection.

## Attachments

Attachments are Iroh raw blobs referenced by hash, size, display name, and a provider ticket. They are never downloaded automatically. Display names are metadata only; exports use an explicit caller-selected path.

Authored social objects and attachments receive persistent Iroh tags so they remain hosted while the daemon is available. Verified social objects fetched from peers are replicated; attachments are replicated only after an explicit fetch.

## Limits

| Field | Limit |
|---|---:|
| Topic or thread title | 256 UTF-8 bytes |
| Topic description | 4 KiB |
| Post/opening body | 64 KiB |
| Signed envelope | 128 KiB |
| Tags | 8 × 64 bytes |
| External references | 16 × 2 KiB |
| Attachments | 16 per object |
| Attachment blob | 1 GiB |
| Gossip announcement | 4 KiB |
| History result count | 100 |
| History response | 1 MiB |
| Future clock skew | 10 minutes |
| Local verified index | 50,000 objects |
| Remote-source index portion | 45,000 objects |

The separate remote-source ceiling reserves 5,000 index slots for local authorship even if permissionless replication fills its allowance. Unknown versions and kinds are rejected without terminating the daemon.
