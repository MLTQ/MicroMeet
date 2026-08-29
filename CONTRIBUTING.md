# Contributing

MicroMeet favors KISS, DRY, and YAGNI over abstraction. Keep one responsibility per module, preserve the versioned wire contract, and add a concise companion Markdown file for every Rust source file.

Before submitting a change, run:

```text
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
```

New network inputs require explicit size/count limits and adversarial tests. New JSON fields should be additive. Breaking wire-format changes require a new object or ALPN version rather than reinterpretation of v1 bytes.
