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
# Blender: BUNDLE_BLENDER=1 puts Blender inside the packages (see below); otherwise ActionCraft finds the user's own.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"
HOST="$(rustc -vV | sed -n 's/host: //p')"
TARGET="${1:-$HOST}"
VERSION="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
DIST="$ROOT/dist"
mkdir -p "$DIST"

# ---- optional bundled Blender (BUNDLE_BLENDER=1; BLENDER_SERIES=4.5 by default) -------------------
# A complete one-package install: Blender goes into the package's own blender/ folder, unchanged, with
# its GPL licence and notices. Or point BLENDER_APP (macOS Blender.app) / BLENDER_DIR (Linux folder)
# at a Blender you already have. Blender has no Linux ARM64 build, so that package uses the system one.
BLENDER_SERIES="${BLENDER_SERIES:-4.5}"
BLENDER_STATUS="not bundled"

fetch_blender() {   # $1 = file ending, e.g. macos-arm64.dmg or linux-x64.tar.xz -> prints the cached path
  local index="https://download.blender.org/release/Blender$BLENDER_SERIES/" file
  file="$(curl -fsSL "$index" | grep -oE "blender-${BLENDER_SERIES//./\.}\.[0-9]+-$1" \
    | sed -E 's/^blender-[0-9]+\.[0-9]+\.([0-9]+)-.*/\1 &/' | sort -n -u | tail -1 | cut -d' ' -f2)"
  [ -n "$file" ] || { echo "No Blender $BLENDER_SERIES download for $1" >&2; return 1; }
  mkdir -p "$DIST/cache"
  [ -f "$DIST/cache/$file" ] || { echo "==> Downloading $file" >&2; curl -fL -o "$DIST/cache/$file" "$index$file"; }
  echo "$DIST/cache/$file"
}

blender_notice() {   # $1 = the bundled blender folder
  cat > "$1/BUNDLED_WITH_ACTIONCRAFT.txt" <<'TXT'
This folder is Blender (https://www.blender.org), included unchanged so ActionCraft works out of the box.
Blender is free software under the GNU GPL; its licence and notices are inside it. Source code:
https://download.blender.org/source/ . ActionCraft uses it in the background; pick another Blender any
time with 'Find Blender…' in ActionCraft's top bar.
TXT
}

mac_blender() {   # $1 = arm64 | x64, $2 = destination folder for Blender.app
  mkdir -p "$2"
  if [ -n "${BLENDER_APP:-}" ]; then
    ditto "$BLENDER_APP" "$2/Blender.app"
  else
    local dmg mnt
    dmg="$(fetch_blender "macos-$1.dmg")"
    mnt="$(mktemp -d)"
    hdiutil attach -nobrowse -readonly -mountpoint "$mnt" "$dmg" >/dev/null
    ditto "$mnt/Blender.app" "$2/Blender.app"
    hdiutil detach "$mnt" >/dev/null
    BLENDER_STATUS="bundled ($(basename "$dmg"))"
  fi
  blender_notice "$2"
}

linux_blender_dir() {   # prints the extracted Blender folder for this machine, or nothing
  if [ -n "${BLENDER_DIR:-}" ]; then echo "$BLENDER_DIR"; return; fi
  [ "$(uname -m)" = "x86_64" ] || { echo "Blender has no Linux $(uname -m) build: this package uses the system's Blender." >&2; return; }
  local tarball dir
  tarball="$(fetch_blender linux-x64.tar.xz)" || return
  dir="$DIST/cache/$(basename "$tarball" .tar.xz)"
  [ -d "$dir" ] || tar -C "$DIST/cache" -xJf "$tarball"
  echo "$dir"
}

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
  if [ "${BUNDLE_BLENDER:-0}" = "1" ] || [ -n "${BLENDER_APP:-}" ]; then
    local res="$stage/ActionCraft.app/Contents/Resources/blender"
    case "$label" in
      apple-silicon) mac_blender arm64 "$res" ;;
      intel) mac_blender x64 "$res" ;;
      # one Blender per processor; ActionCraft picks the right one at start-up
      universal) mac_blender arm64 "$res/arm64"; mac_blender x64 "$res/x64" ;;
    esac
  fi
  # ad-hoc signature so Apple Silicon will run it (not notarised: see the Gatekeeper notes in README).
  # Not --deep: the bundled Blender.app keeps the Blender Foundation's own signature.
  codesign --force --sign - "$stage/ActionCraft.app" || true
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

  local bdir=""
  if [ "${BUNDLE_BLENDER:-0}" = "1" ] || [ -n "${BLENDER_DIR:-}" ]; then
    bdir="$(linux_blender_dir)"
    [ -n "$bdir" ] && BLENDER_STATUS="bundled ($(basename "$bdir"))"
  fi

  # portable .tar.gz (Blender in ./blender next to the program)
  local stage="$DIST/$name"
  rm -rf "$stage" && mkdir -p "$stage"
  cp "$bin" packaging/linux/actioncraft.desktop packaging/icons/actioncraft.png LICENSE README.md USER_MANUAL.md "$stage/"
  if [ -n "$bdir" ]; then cp -a "$bdir" "$stage/blender"; blender_notice "$stage/blender"; fi
  # "-portable" keeps it apart from the release's program-only ...-linux-<arch>-musl.tar.gz archives
  tar -C "$DIST" -czf "$DIST/$name-portable.tar.gz" "$name"
  echo "    $DIST/$name-portable.tar.gz"

  # .deb (cargo-deb) and .rpm (cargo-generate-rpm)
  command -v cargo-deb >/dev/null || cargo install cargo-deb --locked
  command -v cargo-generate-rpm >/dev/null || cargo install cargo-generate-rpm --locked
  cargo deb --no-build --no-strip --output "$DIST/$name.deb"
  if [ -n "$bdir" ]; then
    # repack the .deb with Blender in /usr/lib/actioncraft/blender
    local deb_root; deb_root="$(mktemp -d)"
    dpkg-deb -R "$DIST/$name.deb" "$deb_root"
    mkdir -p "$deb_root/usr/lib/actioncraft"
    cp -a "$bdir" "$deb_root/usr/lib/actioncraft/blender"
    blender_notice "$deb_root/usr/lib/actioncraft/blender"
    sed -i "s/^Installed-Size:.*/Installed-Size: $(du -sk --exclude=DEBIAN "$deb_root" | cut -f1)/" "$deb_root/DEBIAN/control"
    dpkg-deb --root-owner-group -Zxz -b "$deb_root" "$DIST/$name.deb" >/dev/null
    rm -rf "$deb_root"
  fi
  # (.rpm uses the distribution's own Blender: `dnf install blender`)
  cargo generate-rpm --output "$DIST/$name.rpm"
  echo "    $DIST/$name.deb  $DIST/$name.rpm"

  # .AppImage (appimagetool; runs extracted so FUSE isn't needed on the build machine)
  local appdir="$DIST/ActionCraft.AppDir"
  rm -rf "$appdir" && mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications" "$appdir/usr/share/icons/hicolor/256x256/apps"
  cp "$bin" "$appdir/usr/bin/actioncraft"
  if [ -n "$bdir" ]; then
    mkdir -p "$appdir/usr/lib/actioncraft"
    cp -a "$bdir" "$appdir/usr/lib/actioncraft/blender"
    blender_notice "$appdir/usr/lib/actioncraft/blender"
  fi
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
echo "==> Blender: $BLENDER_STATUS"
echo "==> Done: $DIST"
