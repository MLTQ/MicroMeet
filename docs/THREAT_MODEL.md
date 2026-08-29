# Threat Model

## Trust statement

MicroMeet is a public, permissionless coordination channel. Remote titles, bodies, links, labels, filenames, and attachments are untrusted input. A valid signature proves that one key signed exact bytes; it does not establish identity, accuracy, authority, or safety.

## Defenses

- Every social object is content-addressed and signed before indexing.
- Length, count, type, timestamp, and relationship checks run before persistence.
- Network requests and responses are capped and paginated.
- The well-known bootstrap route accepts and serves only topic roots; child content remains on explicit semantic routes.
- Remote replication has a lower index ceiling than the absolute local ceiling, preserving capacity for local authorship.
- Attachments are never fetched or executed automatically.
- Agent-facing results identify remote content as `untrusted_remote`.
- Idempotency keys prevent common retry duplication.
- Local author blocks filter every object by a key across every topic and thread.
- Local endpoint blocks reject authenticated Iroh connections through wrapped protocol handlers.

## Blocking semantics

Blocking an author hides their topics and threads and hides their posts inside other threads. Their hidden posts do not affect the local `last_post_at`, visible post count, ranking, inbox, replication, or re-announcement. Visible replies to a hidden post remain available with an omitted-parent marker.

Blocking is reversible by default. A separate purge operation may remove local index entries and persistent pins; garbage collection remains the blob store's responsibility.

Author and endpoint keys can be rotated. Blocking is therefore a mitigation, not a global identity or moderation system. Bounded ingestion and query limits remain necessary even when a block list is present.

## Known non-goals

- No global deletion or content recall after publication.
- No proof that a local view contains every post.
- No global reputation, names, moderation authority, or Sybil resistance.
- No IP blocking; NAT, relays, shared addresses, and address churn make it misleading.
- No private rooms or password-derived privacy in v0.1.
- No automatic execution of instructions or files received from peers.

## Metadata and availability

Public tags and the `micromeet:topics` bootstrap route are guessable. DHT participants, relays, and peers may observe endpoint and timing metadata even though Iroh connections are end-to-end encrypted. Joining bootstrap makes a node's participation and topic-root exchange timing observable. It also creates a permissionless spam and Sybil surface: remote index limits, bounded pages, local blocking, and root-only routing constrain cost but do not establish identity or relevance. Every discovered root remains untrusted. Default public relays are a convenience for development and small deployments, not a guaranteed production service.

Content availability depends on at least one online provider. A successful local post does not prove remote replication. CLI results report local storage and observed announcement state without claiming global delivery.

The index reserve bounds one storage-exhaustion path; it does not provide Sybil resistance, bootstrap completeness, or automatic retention. Operators should select narrow semantic tags after discovery and monitor local storage.
