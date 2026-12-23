#!/usr/bin/env bash
# Assemble a Linux / macOS release archive from cargo release artifacts.
#
# Usage:
#   scripts/package_release.sh <linux|macos> <version> [dist_dir]
#
# Outputs (git-ignored):
#   Linux:  <dist>/studio-linux-<arch>-<version>.tar.gz
#   macOS:  <dist>/AI-3D-Studio.app (staged) + <dist>/studio-macos-<arch>-<version>.dmg
#
# Notes / limits:
#   * The host daemon binary is currently named `studio-host` (the planned
#     `studiod` rename lands with the Phase 0/4 Rust refactor); this script
#     accepts either name.
#   * ThreadFit dynamic library and studio HDRI assets are bundled only when
#     present in the checkout; their build/asset tracking is tracked by other
#     workstreams. The `examples/ac03/sample/` asset set is never copied.
#   * macOS .dmg packaging uses `hdiutil` (available on macOS runners); the
#     Linux AppImage stage is best-effort and only runs when a linuxdeploy
#     tool is on PATH.
set -euo pipefail

PLATFORM=${1:?platform required: linux|macos}
VERSION=${2:?version required}
DIST_DIR=${3:-dist}
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
TARGET="$ROOT/target/release"

mkdir -p "$DIST_DIR"

log() { printf '[package_release] %s\n' "$*"; }
warn() { printf '[package_release][warn] %s\n' "$*" >&2; }

# Resolve a binary accepting a preferred planned name and a current fallback.
resolve_bin() {
  local preferred="$1" fallback="$2"
  if [ -x "$TARGET/$preferred" ]; then
    echo "$TARGET/$preferred"
  elif [ -x "$TARGET/$fallback" ]; then
    echo "$TARGET/$fallback"
  else
    echo ""
  fi
}

STUDIO_BIN=$(resolve_bin studio studio)
HOST_BIN=$(resolve_bin studiod studio-host)
VIEWER_BIN=$(resolve_bin studio-viewer studio-viewer)

for bin in "$STUDIO_BIN" "$HOST_BIN" "$VIEWER_BIN"; do
  if [ -z "$bin" ]; then
    warn "core release binary missing (build it with: cargo build --release -p studio-cli -p studio-host -p studio-viewer)"
  fi
done

ARCH="$(uname -m)"
case "$PLATFORM" in
  linux)  ARCH_TAG="linux-x64" ;;
  macos)  ARCH_TAG="macos-arm64" ;;
  *)      echo "unsupported platform: $PLATFORM" >&2; exit 2 ;;
esac

STAGE="$DIST_DIR/stage-$PLATFORM"
rm -rf "$STAGE"
mkdir -p "$STAGE/bin" "$STAGE/lib" "$STAGE/hdri"

copy_if_exists() {
  local src="$1" dst="$2"
  if [ -e "$src" ]; then
    cp -R "$src" "$dst"
    log "bundled: $(basename "$src")"
  fi
}

# Core binaries
[ -n "$STUDIO_BIN" ] && cp "$STUDIO_BIN" "$STAGE/bin/studio"
[ -n "$HOST_BIN" ] && cp "$HOST_BIN" "$STAGE/bin/studiod"
[ -n "$VIEWER_BIN" ] && cp "$VIEWER_BIN" "$STAGE/bin/studio-viewer"

# ThreadFit dynamic library: prefer the library built by studio-physics
# build.rs (Cargo OUT_DIR), falling back to a vendored build if present.
shopt -s nullglob
for lib in "$ROOT/target/release/build"/studio-physics-*/out/libthreadfit_native.{so,dylib}; do
  copy_if_exists "$lib" "$STAGE/lib/"
done
if [ -z "$(ls -A "$STAGE/lib" 2>/dev/null)" ]; then
  for lib in "$ROOT/vendor/ThreadFit"/**/*.{so,dylib}; do
    copy_if_exists "$lib" "$STAGE/lib/"
  done
fi
shopt -u nullglob

# Studio HDRI assets (optional; resources are not tracked in a clean clone).
if [ -d "$ROOT/resources/hdri" ]; then
  copy_if_exists "$ROOT/resources/hdri/." "$STAGE/hdri/"
else
  warn "no resources/hdri directory present; HDRI preset bundle deferred"
fi

# Reference docs
copy_if_exists "$ROOT/README.md" "$STAGE/"
copy_if_exists "$ROOT/docs/release-notes-v0.1.0.md" "$STAGE/"

# Guard: never bundle the excluded sample asset set.
if [ -d "$ROOT/examples/ac03/sample" ]; then
  warn "examples/ac03/sample present locally but is excluded from release archives"
fi

if [ "$PLATFORM" = "linux" ]; then
  ARCHIVE="$DIST_DIR/studio-${ARCH_TAG}-${VERSION}.tar.gz"
  tar -czf "$ARCHIVE" -C "$STAGE" .
  log "archive: $ARCHIVE"

  # Best-effort AppImage: only when a linuxdeploy toolchain is already provided.
  if command -v linuxdeploy-x86_64.AppImage >/dev/null 2>&1; then
    warn "linuxdeploy AppImage found; AppImage packaging is not part of the default CI stage"
  else
    warn "linuxdeploy not available; Linux AppImage is deferred (tar.gz produced)"
  fi
fi

if [ "$PLATFORM" = "macos" ]; then
  APP="$STAGE/AI-3D-Studio.app/Contents"
  mkdir -p "$APP/MacOS" "$APP/Resources/lib" "$APP/Resources/hdri"
  [ -n "$STUDIO_BIN" ] && cp "$STUDIO_BIN" "$APP/MacOS/studio"
  [ -n "$HOST_BIN" ] && cp "$HOST_BIN" "$APP/MacOS/studiod"
  [ -n "$VIEWER_BIN" ] && cp "$VIEWER_BIN" "$APP/MacOS/studio-viewer"
  [ -d "$STAGE/lib" ] && cp -R "$STAGE/lib/." "$APP/Resources/lib/"
  [ -d "$STAGE/hdri" ] && cp -R "$STAGE/hdri/." "$APP/Resources/hdri/"

  cat > "$APP/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>AI-3D-Studio</string>
  <key>CFBundleIdentifier</key><string>ai3d-studio.app</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleExecutable</key><string>studio-viewer</string>
</dict>
</plist>
PLIST

  DMG="$DIST_DIR/studio-${ARCH_TAG}-${VERSION}.dmg"
  if command -v hdiutil >/dev/null 2>&1; then
    hdiutil create -volname "AI-3D-Studio" -srcfolder "$STAGE/AI-3D-Studio.app" \
      -ov -format UDZO "$DMG" >/dev/null
    log "dmg: $DMG"
  else
    warn "hdiutil unavailable; .app staged at $STAGE but .dmg not produced"
  fi
fi

log "done: $PLATFORM $VERSION ($ARCH)"
