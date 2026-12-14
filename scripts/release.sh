#!/usr/bin/env bash
# Build a release: DMG + signed update archive + latest.json, in dist/release/v<version>/.
#
#   scripts/release.sh [--universal] [--publish] [--notes FILE]
#   (publishes to github.com/imraheel/termex; TERMEX_GITHUB_REPO=owner/repo to change)
#
# Update signing (required): the key made by `pnpm tauri signer generate`, by default
#   ~/.tauri/termex-updater.key (override with TAURI_SIGNING_PRIVATE_KEY_PATH;
#   its password, if any, in TAURI_SIGNING_PRIVATE_KEY_PASSWORD).
# Code signing (optional until you have a Developer ID): set APPLE_SIGNING_IDENTITY to the
#   certificate name ("Developer ID Application: Name (TEAMID)"). Notarization runs too when
#   APPLE_ID, APPLE_PASSWORD (app-specific password) and APPLE_TEAM_ID are set.
#   Without an identity the app is ad-hoc signed: it runs, but macOS warns on first open.
# --universal  one build for Apple Silicon and Intel (needs both Rust targets installed).
# --publish    create the GitHub release with the GitHub CLI (`gh`).
set -euo pipefail
cd "$(dirname "$0")/.."

UNIVERSAL=0 PUBLISH=0 NOTES=""
while [ $# -gt 0 ]; do
  case "$1" in
    --universal) UNIVERSAL=1 ;;
    --publish) PUBLISH=1 ;;
    --notes) NOTES="$2"; shift ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done

REPO="${TERMEX_GITHUB_REPO:-imraheel/termex}"
VERSION="$(node -p "require('./src-tauri/tauri.conf.json').version")"
TAG="v$VERSION"

KEY_PATH="${TAURI_SIGNING_PRIVATE_KEY_PATH:-$HOME/.tauri/termex-updater.key}"
[ -f "$KEY_PATH" ] || { echo "Update signing key not found: $KEY_PATH" >&2; exit 1; }
export TAURI_SIGNING_PRIVATE_KEY="$(cat "$KEY_PATH")"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}"

if [ -z "${APPLE_SIGNING_IDENTITY:-}" ]; then
  echo "note: no APPLE_SIGNING_IDENTITY; building an ad-hoc signed (not notarized) app" >&2
  export APPLE_SIGNING_IDENTITY="-"
fi

ENDPOINT="https://github.com/$REPO/releases/latest/download/latest.json"
CONFIG="{\"plugins\":{\"updater\":{\"endpoints\":[\"$ENDPOINT\"]}}}"

if [ "$UNIVERSAL" = 1 ]; then
  TARGET_ARGS=(--target universal-apple-darwin)
  BUNDLE_DIR="target/universal-apple-darwin/release/bundle"
  ARCH="universal"
  PLATFORMS=(darwin-aarch64 darwin-x86_64)
else
  TARGET_ARGS=()
  BUNDLE_DIR="target/release/bundle"
  case "$(uname -m)" in
    arm64) ARCH="aarch64"; PLATFORMS=(darwin-aarch64) ;;
    *) ARCH="x64"; PLATFORMS=(darwin-x86_64) ;;
  esac
fi

echo "Building Termex $VERSION ($ARCH), updates from $ENDPOINT"
pnpm tauri build --bundles app,dmg --config "$CONFIG" ${TARGET_ARGS[@]+"${TARGET_ARGS[@]}"}

OUT="dist/release/$TAG"
rm -rf "$OUT" && mkdir -p "$OUT"
DMG="$(ls "$BUNDLE_DIR"/dmg/*.dmg | head -1)"
TARBALL="$BUNDLE_DIR/macos/Termex.app.tar.gz"
[ -f "$TARBALL" ] && [ -f "$TARBALL.sig" ] || { echo "update archive missing (is createUpdaterArtifacts on?)" >&2; exit 1; }

DMG_NAME="Termex_${VERSION}_${ARCH}.dmg"
TAR_NAME="Termex_${VERSION}_${ARCH}.app.tar.gz"
cp "$DMG" "$OUT/$DMG_NAME"
cp "$TARBALL" "$OUT/$TAR_NAME"
cp "$TARBALL.sig" "$OUT/$TAR_NAME.sig"

NOTES_TEXT="Termex $VERSION"
[ -n "$NOTES" ] && NOTES_TEXT="$(cat "$NOTES")"

# The manifest the app downloads to learn about new versions.
SIG="$(cat "$OUT/$TAR_NAME.sig")" URL="https://github.com/$REPO/releases/download/$TAG/$TAR_NAME" \
VERSION="$VERSION" NOTES_TEXT="$NOTES_TEXT" PLATFORMS="${PLATFORMS[*]}" \
node -e '
  const e = process.env;
  const platforms = {};
  for (const p of e.PLATFORMS.split(" ")) platforms[p] = { signature: e.SIG, url: e.URL };
  const manifest = { version: e.VERSION, notes: e.NOTES_TEXT, pub_date: new Date().toISOString(), platforms };
  require("fs").writeFileSync(process.argv[1], JSON.stringify(manifest, null, 2) + "\n");
' "$OUT/latest.json"

(cd "$OUT" && shasum -a 256 "$DMG_NAME" "$TAR_NAME" > SHA256SUMS)
echo
echo "Release files in $OUT:"
ls -lh "$OUT"

if [ "$PUBLISH" = 1 ]; then
  command -v gh >/dev/null || { echo "--publish needs the GitHub CLI (brew install gh)" >&2; exit 1; }
  NOTES_FILE="$(mktemp)"; printf '%s\n' "$NOTES_TEXT" > "$NOTES_FILE"
  gh release create "$TAG" --repo "$REPO" --title "Termex $VERSION" --notes-file "$NOTES_FILE" \
    "$OUT/$DMG_NAME" "$OUT/$TAR_NAME" "$OUT/$TAR_NAME.sig" "$OUT/latest.json" "$OUT/SHA256SUMS"
  rm -f "$NOTES_FILE"
  echo "Published $TAG to https://github.com/$REPO/releases/tag/$TAG"
else
  echo
  echo "To publish: create release $TAG on https://github.com/$REPO/releases and upload every"
  echo "file above (or rerun with --publish once the GitHub CLI is installed)."
fi
