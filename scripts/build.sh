#!/usr/bin/env bash
# ActionCraft macOS / Linux build + packaging. Output goes to dist/.
#
#   scripts/build.sh                          # this machine's platform, all formats
#   scripts/build.sh aarch64-apple-darwin     # macOS Apple Silicon  -> .app + .dmg
#   scripts/build.sh x86_64-apple-darwin      # macOS Intel          -> .app + .dmg
#   scripts/build.sh universal-apple-darwin   # macOS Universal (lipo of both) -> .app + .dmg
#   scripts/build.sh x86_64-unknown-linux-gnu # Linux x64   -> .AppImage .deb .rpm .tar.gz + PKGBUILD
#   scripts/build.sh aarch64-unknown-linux-gnu  # Linux ARM64 (build on an ARM64 machine)
#
# Linux packaging uses cargo-deb, cargo-generate-rpm and appimagetool (downloaded if missing).
# Blender is never bundled: ActionCraft finds the user's own Blender at start-up.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"
HOST="$(rustc -vV | sed -n 's/host: //p')"
TARGET="${1:-$HOST}"
VERSION="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
DIST="$ROOT/dist"
mkdir -p "$DIST"

build_target() {
  local t="$1"
  echo "==> cargo build --release --target $t"
  rustup target add "$t" >/dev/null 2>&1 || true
  cargo build --release --locked --target "$t"
}

make_icns() {
  local out="$1" set
  set="$(mktemp -d)/ActionCraft.iconset"
  mkdir -p "$set"
  for s in 16 32 128 256 512; do
    cp "packaging/icons/actioncraft-$s.png" "$set/icon_${s}x${s}.png"
    d=$((s * 2))
    cp "packaging/icons/actioncraft-$d.png" "$set/icon_${s}x${s}@2x.png" 2>/dev/null || cp "packaging/icons/actioncraft-1024.png" "$set/icon_${s}x${s}@2x.png"
  done
  iconutil -c icns "$set" -o "$out"
}

mac_package() {
  local bin="$1" label="$2"
  local name="ActionCraft-v$VERSION-macos-$label"
  local stage="$DIST/$name"
  rm -rf "$stage" && mkdir -p "$stage/ActionCraft.app/Contents/MacOS" "$stage/ActionCraft.app/Contents/Resources"
  cp "$bin" "$stage/ActionCraft.app/Contents/MacOS/actioncraft"
  sed "s/@VERSION@/$VERSION/g" packaging/macos/Info.plist > "$stage/ActionCraft.app/Contents/Info.plist"
  make_icns "$stage/ActionCraft.app/Contents/Resources/ActionCraft.icns"
  # ad-hoc signature so Apple Silicon will run it (not notarised: see the Gatekeeper notes in README)
  codesign --force --deep --sign - "$stage/ActionCraft.app" || true
  cp LICENSE README.md USER_MANUAL.md "$stage/"
  ln -s /Applications "$stage/Applications"
  hdiutil create -volname "ActionCraft $VERSION" -srcfolder "$stage" -ov -format UDZO "$DIST/$name.dmg"
  (cd "$stage" && ditto -c -k --keepParent ActionCraft.app "$DIST/$name-app.zip")
  echo "    $DIST/$name.dmg"
}

linux_package() {
  local arch deb_arch
  arch="$(uname -m)"           # x86_64 | aarch64
  local name="ActionCraft-v$VERSION-linux-$arch"
  echo "==> cargo build --release (native $arch)"
  cargo build --release --locked
  local bin="target/release/actioncraft"

  # portable .tar.gz
  local stage="$DIST/$name"
  rm -rf "$stage" && mkdir -p "$stage"
  cp "$bin" packaging/linux/actioncraft.desktop packaging/icons/actioncraft.png LICENSE README.md USER_MANUAL.md "$stage/"
  tar -C "$DIST" -czf "$DIST/$name.tar.gz" "$name"
  echo "    $DIST/$name.tar.gz"

  # .deb (cargo-deb) and .rpm (cargo-generate-rpm)
  command -v cargo-deb >/dev/null || cargo install cargo-deb --locked
  command -v cargo-generate-rpm >/dev/null || cargo install cargo-generate-rpm --locked
  cargo deb --no-build --no-strip --output "$DIST/$name.deb"
  cargo generate-rpm --output "$DIST/$name.rpm"
  echo "    $DIST/$name.deb  $DIST/$name.rpm"

  # .AppImage (appimagetool; runs extracted so FUSE isn't needed on the build machine)
  local appdir="$DIST/ActionCraft.AppDir"
  rm -rf "$appdir" && mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications" "$appdir/usr/share/icons/hicolor/256x256/apps"
  cp "$bin" "$appdir/usr/bin/actioncraft"
  cp packaging/linux/actioncraft.desktop "$appdir/actioncraft.desktop"
  cp packaging/linux/actioncraft.desktop "$appdir/usr/share/applications/"
  cp packaging/icons/actioncraft-256.png "$appdir/actioncraft.png"
  cp packaging/icons/actioncraft-256.png "$appdir/usr/share/icons/hicolor/256x256/apps/actioncraft.png"
  ln -sf usr/bin/actioncraft "$appdir/AppRun"
  local tool="$DIST/appimagetool-$arch.AppImage"
  if [ ! -x "$tool" ]; then
    curl -fsSL -o "$tool" "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$arch.AppImage"
    chmod +x "$tool"
  fi
  ARCH="$arch" "$tool" --appimage-extract-and-run "$appdir" "$DIST/$name.AppImage"
  rm -rf "$appdir"
  echo "    $DIST/$name.AppImage"

  # Arch PKGBUILD template with this version filled in
  sed "s/^pkgver=.*/pkgver=$VERSION/" packaging/arch/PKGBUILD > "$DIST/PKGBUILD"
  echo "    $DIST/PKGBUILD"
}

case "$TARGET" in
  universal-apple-darwin)
    build_target aarch64-apple-darwin
    build_target x86_64-apple-darwin
    mkdir -p target/universal-apple-darwin/release
    lipo -create -output target/universal-apple-darwin/release/actioncraft \
      target/aarch64-apple-darwin/release/actioncraft target/x86_64-apple-darwin/release/actioncraft
    mac_package target/universal-apple-darwin/release/actioncraft universal
    ;;
  aarch64-apple-darwin)
    build_target "$TARGET"; mac_package "target/$TARGET/release/actioncraft" apple-silicon ;;
  x86_64-apple-darwin)
    build_target "$TARGET"; mac_package "target/$TARGET/release/actioncraft" intel ;;
  *-linux-gnu)
    if [ "$TARGET" != "$HOST" ]; then
      echo "Linux packages are built natively: run this on a $(echo "$TARGET" | cut -d- -f1) machine (CI uses ARM64 runners)." >&2
      exit 1
    fi
    linux_package ;;
  *)
    echo "Unsupported target $TARGET (use scripts/build.ps1 on Windows)" >&2; exit 1 ;;
esac
echo "==> Done: $DIST"
