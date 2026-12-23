# Releasing

A release is triggered by pushing a `vX.Y.Z` tag. The
[release workflow](.github/workflows/release.yml) then:

1. **Verifies** that the tag matches the `Cargo.toml` version and that
   `CHANGELOG.md` has a section for it, runs formatting, lints and all tests,
   and does a `cargo publish --dry-run`.
2. **Publishes the crate** to crates.io (skipped if that version is already
   published).
3. **Creates the GitHub Release**, with the changelog section as release
   notes.

The whole process is automatic, and every job can be re-run safely if it
fails.

## Cutting a release

```sh
# 1. Bump `version` in Cargo.toml (and refresh Cargo.lock)
cargo check
# 2. In CHANGELOG.md, move the Unreleased entries into a new
#    "## [X.Y.Z] - YYYY-MM-DD" section and update the links at the bottom.
# 3. Commit, tag and push
git commit -am "release: vX.Y.Z"
git tag -a vX.Y.Z -m "vX.Y.Z"
git push origin main vX.Y.Z
```

## One-time setup

Already done for this repository; kept for reference.

1. **First crates.io publish by hand.** Trusted Publishing can only be
   configured for a crate that already exists, so the first version was
   published with `cargo publish` and an API token.
2. **Trusted Publishing on crates.io.** The crate's trusted publisher is
   repository `umbertocicciaa/rrstdown`, workflow `release.yml`, environment
   `release`.
3. **GitHub environment.** The repository has an environment named `release`
   (no required reviewers), restricted to tags matching `v*`.
