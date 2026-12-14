#!/usr/bin/env bash
# Downloads the PDFium used by alr-pdf (bblanchon/pdfium-binaries) to app/src-tauri/pdfium/.
# The version matches the `pdfium_8179` feature of pdfium-render; the SHA-256 is pinned here.
#
# Usage: scripts/fetch-pdfium.sh [win-x64|linux-x64]   (no argument: the current system)
set -euo pipefail

VERSION=8179
declare -A SHA256=(
  [win-x64]=836a77c9053f624839c66010cddea7b675628a36b8831d2330178bb169d241b6
  [linux-x64]=b4766a6bf2856efbcc6c3cc7d6ae9022bdc6bb36ddc1acdd92d1f1873f773f4b
)

platform="${1:-}"
if [ -z "$platform" ]; then
  case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) platform=win-x64 ;;
    Linux) platform=linux-x64 ;;
    *) echo "unsupported system: $(uname -s)" >&2; exit 1 ;;
  esac
fi
expected="${SHA256[$platform]:-}"
[ -n "$expected" ] || { echo "unknown platform: $platform" >&2; exit 1; }

root="$(cd "$(dirname "$0")/.." && pwd)"
dest="$root/app/src-tauri/pdfium"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

url="https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F$VERSION/pdfium-$platform.tgz"
echo "downloading $url"
# GitHub sometimes answers with a passing 5xx or 404: try again before giving up.
curl -fsSL --retry 5 --retry-delay 3 --retry-all-errors -o "$tmp/pdfium.tgz" "$url"
actual="$(sha256sum "$tmp/pdfium.tgz" | cut -d' ' -f1)"
if [ "$actual" != "$expected" ]; then
  echo "SHA-256 does not match the expected one ($actual)" >&2
  exit 1
fi
tar -xzf "$tmp/pdfium.tgz" -C "$tmp"

rm -rf "$dest"
mkdir -p "$dest"
case "$platform" in
  win-*) cp "$tmp/bin/pdfium.dll" "$dest/" ;;
  *) cp "$tmp/lib/libpdfium.so" "$dest/" ;;
esac
# Licenses of PDFium and the libraries it embeds, for the installer.
cp "$tmp/LICENSE" "$dest/LICENSE" 2>/dev/null || true
cp -r "$tmp/licenses" "$dest/licenses"
echo "chromium/$VERSION ($platform)" > "$dest/VERSION"
echo "PDFium in $dest"
