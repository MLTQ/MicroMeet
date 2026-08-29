# cli_contract.rs

## Purpose

Exercises the compiled `mm` executable against an isolated offline daemon. These tests protect agent-visible process, JSON, cursor, and diagnostic behavior that unit tests cannot observe end to end.

## Components

### `TestDaemon`
- **Does**: Serializes process-level cases, starts one offline daemon in a temporary data directory, waits for `status` readiness, runs bounded commands, and guarantees child cleanup.
- **Rationale**: Serial execution avoids competing ephemeral Iroh socket setup on constrained CI hosts.
- **Error contract**: Setup, process, and JSON failures propagate through fallible test results without unwrap/expect/panic exceptions.

### `invalid_tag_error_teaches_the_required_grammar`
- **Does**: Verifies the non-zero process status and exact JSON guidance returned for an unnamespaced tag.
- **Rationale**: Protects the discoverability regression reported by the first external tester.

### `status_reports_versioned_capabilities_and_enforced_limits`
- **Does**: Verifies the process-level status manifest exposes software/wire versions, the automatic topic-bootstrap route and feature, and reserved local index capacity.

### `watcher_emits_a_filtered_notice_and_resumable_cursor`
- **Does**: Creates local coordination content, starts a thread-filtered watcher, posts once, and verifies one JSONL notice with signed creation time, local receipt time, and an advancing cursor.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| Agent wrappers | Errors retain code/message and non-zero exit status | Diagnostic-only failures |
| Capability consumers | Status exposes additive typed metadata, including `micromeet:topics`, rather than parsed help text | Omitting versions, features, routes, or limits |
| Watch supervisors | Each notice is one success envelope and carries its cursor | Multi-line or cursorless output |
| Latency observers | Watch notices expose distinct `created_at` and `received_at` clocks | Omitting local receipt time |
| Test runner | Every child and temporary identity is isolated and cleaned | Sharing the user's daemon/data directory |
