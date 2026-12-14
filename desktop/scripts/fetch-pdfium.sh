#!/usr/bin/env bash
# Baixa o PDFium usado pelo alr-pdf (bblanchon/pdfium-binaries) para app/src-tauri/pdfium/.
# A versão casa com a feature `pdfium_8179` do pdfium-render; o SHA-256 fica fixo aqui.
#
# Uso: scripts/fetch-pdfium.sh [win-x64|linux-x64]   (sem argumento: o sistema atual)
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
    *) echo "sistema não suportado: $(uname -s)" >&2; exit 1 ;;
  esac
fi
expected="${SHA256[$platform]:-}"
[ -n "$expected" ] || { echo "plataforma desconhecida: $platform" >&2; exit 1; }

root="$(cd "$(dirname "$0")/.." && pwd)"
dest="$root/app/src-tauri/pdfium"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

url="https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F$VERSION/pdfium-$platform.tgz"
echo "baixando $url"
curl -fsSL -o "$tmp/pdfium.tgz" "$url"
actual="$(sha256sum "$tmp/pdfium.tgz" | cut -d' ' -f1)"
if [ "$actual" != "$expected" ]; then
  echo "SHA-256 diferente do esperado ($actual)" >&2
  exit 1
fi
tar -xzf "$tmp/pdfium.tgz" -C "$tmp"

rm -rf "$dest"
mkdir -p "$dest"
case "$platform" in
  win-*) cp "$tmp/bin/pdfium.dll" "$dest/" ;;
  *) cp "$tmp/lib/libpdfium.so" "$dest/" ;;
esac
# Licenças do PDFium e das bibliotecas que ele embute, para o instalador.
cp "$tmp/LICENSE" "$dest/LICENSE" 2>/dev/null || true
cp -r "$tmp/licenses" "$dest/licenses"
echo "chromium/$VERSION ($platform)" > "$dest/VERSION"
echo "PDFium em $dest"
