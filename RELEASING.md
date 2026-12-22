# Releasing

A release is triggered by pushing a `vX.Y.Z` tag. The
[release workflow](.github/workflows/release.yml) then:

1. **Verifies** that the tag matches the `Cargo.toml` version and that
   `CHANGELOG.md` has a section for it, runs formatting, lints and all tests,
   and does a `cargo publish --dry-run`.
2. **Builds** release binaries for Linux (x86_64, aarch64; static musl),
   macOS (x86_64, arm64) and Windows (x86_64), packages them with SHA-256
   checksums and attaches build provenance attestations.
3. **Creates a draft GitHub Release** with the archives and the changelog
   section as release notes.
4. **Waits for approval** in the `release` environment, then publishes the
   crate to crates.io.
5. **Pushes the container image** `ghcr.io/umbertocicciaa/rrstdown` (tags
   `X.Y.Z`, `X.Y`, and `latest`) for `linux/amd64` and `linux/arm64`.
6. **Publishes the GitHub Release** (removes the draft flag).

Nothing public happens before the approval in step 4. Every job can be re-run
safely if it fails.

## Cutting a release

```sh
# 1. Bump `version` in Cargo.toml (and refresh Cargo.lock)
cargo check
# 2. In CHANGELOG.md, move the Unreleased entries into a new
#    "## [X.Y.Z] - YYYY-MM-DD" section and update the links at the bottom.
# 3. Commit, tag and push
git commit -am "release: vX.Y.Z"
git tag vX.Y.Z
git push origin main vX.Y.Z
```

Then approve the `publish-crate` job in the Actions tab.

## One-time setup

These steps are needed once, before the first automated release:

1. **First crates.io publish by hand.** Trusted Publishing can only be
   configured for a crate that already exists:
   ```sh
   cargo login          # token from https://crates.io/settings/tokens
   cargo publish
   ```
   Then create the GitHub Release for that version by pushing its tag; the
   `publish-crate` job detects that the version is already on crates.io and
   skips publishing.
2. **Trusted Publishing on crates.io.** In the crate's settings on crates.io,
   add a trusted publisher: repository `umbertocicciaa/rrstdown`, workflow
   `release.yml`, environment `release`. Afterwards, revoke the API token used
   for the first publish.
3. **GitHub environment.** In the repository settings, create an environment
   named `release`, add yourself as a required reviewer, and restrict it to
   tags matching `v*`.
4. **Container package visibility.** After the first image push, open the
   `rrstdown` package on GitHub and set its visibility to public (packages
   start private).
