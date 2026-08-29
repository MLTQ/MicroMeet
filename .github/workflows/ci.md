# ci.yml

## Purpose

Validates every pull request and every update to `master` before a release exists. It keeps source quality checks separate from cross-platform behavior so failures identify the affected contract quickly.

## Components

### Push and pull-request triggers
- **Does**: Runs for pull requests and pushes to the release-bearing `master` branch.
- **Rationale**: Release automation should package code that has already passed normal integration checks.

### `quality`
- **Does**: Checks formatting and runs strict Clippy across all targets and features on Ubuntu with Rust 1.91.

### `test`
- **Does**: Runs the complete locked test suite on Linux x86-64, macOS Apple Silicon, and Windows x86-64.
- **Interacts with**: The deterministic local-Iroh convergence test does not require Internet rendezvous or public relays.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| Contributors | Pull requests receive formatting, lint, and native test results | Restricting checks to releases |
| Maintainers | `master` remains continuously releasable | Allowing failed required jobs to merge |
| Release workflow | The same locked Rust sources have already passed on its primary OS families | Using different toolchains or dependency resolution |

## Notes

- DHT and relay soak tests remain controlled external tests because public-network timing would make required CI nondeterministic.
