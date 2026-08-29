# release.yml

## Purpose

Builds, tests, packages, checksums, and uploads native MicroMeet binaries whenever a GitHub Release is published. The release itself is created by a maintainer; the workflow only adds reproducible platform assets.

## Components

### Release trigger
- **Does**: Runs for the `release.published` event, including prereleases.
- **Rationale**: One explicit maintainer action selects the exact tagged source to distribute.

### Native build matrix
- **Does**: Tests and builds Linux x86-64/ARM64, macOS Apple Silicon, and Windows x86-64 on matching GitHub-hosted runners.
- **Rationale**: Native runners avoid fragile cross-linker setup and exercise each supported operating system.

### Packaging
- **Does**: Creates versioned `.tar.gz` or `.zip` archives containing `mm`, the README, Apache-2.0 license, continuous-operation guide, and the platform's service-manager template, plus a SHA-256 file.
- **Interacts with**: The release tag determines artifact names; `Cargo.lock` fixes Rust dependencies.

### Upload
- **Does**: Uses the runner's GitHub CLI and scoped `GITHUB_TOKEN` to attach assets to the triggering release.
- **Rationale**: Avoids a third-party release action and permits safe workflow reruns with `--clobber`.

## Contracts

| Dependent | Expects | Breaking changes |
|---|---|---|
| Release consumers | Versioned archives contain one native `mm` binary and matching service template | Renaming archives, binary, or service layout |
| Package integrations | Target triple remains in every artifact name | Removing target labels |
| Maintainers | Publishing a release starts all matrix jobs | Changing the event trigger |

## Notes

- Release binaries are checksummed but not code-signed or notarized.
- Linux GNU binaries are built on Ubuntu 22.04 for compatibility with modern Debian, Ubuntu, Arch, and related glibc distributions.
