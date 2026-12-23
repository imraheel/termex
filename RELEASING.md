# Releasing Termex

Releases are built automatically by GitHub Actions ([`.github/workflows/release.yml`](./.github/workflows/release.yml)) and published as drafts on [GitHub Releases](https://github.com/imraheel/termex/releases).

Installed release builds check:
`https://github.com/imraheel/termex/releases/latest/download/latest.json`
for new versions (development builds do not check).

## Versioning

Termex follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html) (`MAJOR.MINOR.PATCH`).

- Normal tags (for example `v0.4.0`) create a draft release that becomes **Latest** once published.
- Pre-release tags (for example `v0.4.0-beta.1`, `-alpha.1`, `-rc.1`, or any tag containing `-`) create a draft pre-release.

## Required repository setup (maintainers)

- **Public releases:** auto-update downloads release assets without authentication, so releases must be public.
- **Update signing secrets:** configure `TAURI_SIGNING_PRIVATE_KEY` (and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` if the key is encrypted) under **Settings → Secrets and variables → Actions**. The matching public key is stored in `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`).
- **Code signing & notarization (optional):** releases are currently ad-hoc signed on macOS and unsigned on Windows.

## Creating a release

1. Update the version across the workspace:
   ```sh
   node scripts/set-version.mjs X.Y.Z && cargo update --workspace
   ```
2. Update [CHANGELOG.md](./CHANGELOG.md): rename `## [Unreleased]` to `## [X.Y.Z] - YYYY-MM-DD`, add a fresh empty `## [Unreleased]` heading above it, and update the comparison links at the bottom.
3. Commit and push:
   ```sh
   git commit -am "Release X.Y.Z"
   git push origin main
   ```
4. Tag and push the tag:
   ```sh
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```
5. Review the draft release created on GitHub (notes, files, and `SHA256SUMS`) and click **Publish release**.

Installed copies pick up the new version automatically within a day, or immediately via **Settings → About & Updates**.

You can also run **Actions → Release → Run workflow** (`workflow_dispatch`) to build artifacts without creating a draft release.

## What the release workflow runs

1. **`check` (Ubuntu):** confirms the tag matches `src-tauri/tauri.conf.json`, then runs `pnpm check`, `pnpm test`, `pnpm build:ui`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace`.
2. **`build` (matrix):** builds and signs artifacts for:
   - macOS Apple silicon (`aarch64-apple-darwin`): `.dmg`, `.app.tar.gz`, `.app.tar.gz.sig`
   - macOS Intel (`x86_64-apple-darwin`): `.dmg`, `.app.tar.gz`, `.app.tar.gz.sig`
   - Windows 64-bit (`x86_64-pc-windows-msvc`): `-setup.exe`, `-setup.exe.sig`
3. **`release` (Ubuntu):** extracts release notes from `CHANGELOG.md`, generates `latest.json` and `SHA256SUMS`, and uploads all assets to a draft GitHub release (updating assets if the workflow is re-run).

## Local macOS release build (optional)

Maintainers with the updater signing key configured locally can also build macOS release assets using [scripts/release.sh](./scripts/release.sh) (pass `--publish` with the GitHub CLI `gh` to upload):

```sh
TERMEX_GITHUB_REPO=imraheel/termex scripts/release.sh --notes notes.md
```

Output files are written to `dist/release/vX.Y.Z/`. Pass `--universal` to build a universal macOS binary (requires `rustup target add aarch64-apple-darwin x86_64-apple-darwin`).
