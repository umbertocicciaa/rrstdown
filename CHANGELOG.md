# Changelog

All notable changes to this project are documented here. The format is based
on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project
follows [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.1] - 2026-12-23

### Removed

- The `rrstdown` command-line tool, its prebuilt binaries and its container
  image. The CLI now lives in its own crate,
  [rrstdown-cli](https://github.com/umbertocicciaa/rrstdown-cli); this crate
  is a library only.

## [0.1.0] - 2026-12-22

### Added

- CommonMark 0.31.2 compliant parser and HTML renderer: all 652 spec examples
  pass.
- Library API: `compile`, `parse` (returning a `Document` syntax tree) and
  `render_html`.
- `rrstdown <input.md> <output.html>` command-line tool.
- Linear-time handling of pathological inputs; arbitrarily deep nesting is
  parsed, rendered and dropped without recursion.
- Prebuilt binaries for Linux (x86_64, aarch64; static), macOS (x86_64,
  arm64) and Windows (x86_64), with SHA-256 checksums and build provenance
  attestations; installable with `cargo binstall rrstdown`.
- Container image `ghcr.io/umbertocicciaa/rrstdown` for `linux/amd64` and
  `linux/arm64`.
- Minimum supported Rust version: 1.88.

[Unreleased]: https://github.com/umbertocicciaa/rrstdown/compare/v0.1.1...HEAD
[0.1.1]: https://github.com/umbertocicciaa/rrstdown/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/umbertocicciaa/rrstdown/releases/tag/v0.1.0
