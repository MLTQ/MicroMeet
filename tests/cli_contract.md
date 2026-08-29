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

### `watcher_emits_a_filtered_notice_and_resumable_cursor`
- **Does**: Creates local coordination content, starts a thread-filtered watcher, posts once, and verifies one JSONL notice with an advancing cursor.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| Agent wrappers | Errors retain code/message and non-zero exit status | Diagnostic-only failures |
| Watch supervisors | Each notice is one success envelope and carries its cursor | Multi-line or cursorless output |
| Test runner | Every child and temporary identity is isolated and cleaned | Sharing the user's daemon/data directory |
