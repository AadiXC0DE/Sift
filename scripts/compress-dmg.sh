#!/usr/bin/env bash
# Repack the disk image with LZMA, which macOS reads since 10.15. Tauri writes
# zlib, about a quarter larger. The result is mounted and the app in it is
# checked before it takes the place of the original.
#
# Usage: scripts/compress-dmg.sh --bundle-dir <dir>   (macOS only)
set -euo pipefail

[ "${1:-}" = "--bundle-dir" ] && [ -n "${2:-}" ] || { echo "usage: $0 --bundle-dir <dir>" >&2; exit 2; }
shopt -s nullglob
dmgs=("$2"/dmg/*.dmg)
[ "${#dmgs[@]}" -eq 1 ] || { echo "expected one DMG in $2/dmg, found ${#dmgs[@]}" >&2; exit 1; }
dmg="${dmgs[0]}"

work="$(mktemp -d)"
mount="$work/mount"
cleanup() {
  hdiutil detach "$mount" -force > /dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT

before="$(stat -f %z "$dmg")"
hdiutil convert "$dmg" -format ULMO -o "$work/small.dmg" > /dev/null
codesign --force --sign "${APPLE_SIGNING_IDENTITY:--}" "$work/small.dmg"
hdiutil verify "$work/small.dmg" > /dev/null
mkdir "$mount"
hdiutil attach "$work/small.dmg" -nobrowse -readonly -mountpoint "$mount" > /dev/null
codesign --verify --deep --strict "$mount/Sift.app"
[ -L "$mount/Applications" ] || { echo "the Applications link is missing" >&2; exit 1; }
hdiutil detach "$mount" > /dev/null
mv "$work/small.dmg" "$dmg"
echo "$(basename "$dmg"): $before -> $(stat -f %z "$dmg") bytes"
