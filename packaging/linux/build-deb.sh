#!/usr/bin/env bash
# Gera dist/Agork_<versão>_amd64.deb com o build do Tauri (apps/desktop).
# Requisitos: Linux x86_64, Rust stable, Node.js com npm e as bibliotecas do WebKitGTK:
#   sudo apt-get install -y libwebkit2gtk-4.1-dev librsvg2-dev libdbus-1-dev build-essential file
#
# O Tauri monta o pacote (atalho .desktop, ícones de src-tauri/icons e as dependências do
# WebKitGTK); os metadados ficam em bundle.linux.deb no tauri.conf.json.
set -euo pipefail

RAIZ="$(cd "$(dirname "$0")/../.." && pwd)"
APP_DESKTOP="$RAIZ/apps/desktop"
cd "$RAIZ"

if [[ "$(uname -s)" != "Linux" || "$(uname -m)" != "x86_64" ]]; then
    echo "Este script gera o .deb apenas em Linux x86_64." >&2
    exit 1
fi
if ! command -v npm >/dev/null; then
    echo "npm não encontrado no PATH (o build do Tauri usa o frontend em apps/desktop)." >&2
    exit 1
fi
if ! pkg-config --exists webkit2gtk-4.1; then
    echo "WebKitGTK 4.1 não encontrado. Instale: sudo apt-get install -y libwebkit2gtk-4.1-dev librsvg2-dev libdbus-1-dev" >&2
    exit 1
fi

VERSAO="$(node -p "require('$APP_DESKTOP/src-tauri/tauri.conf.json').version")"

if [[ ! -d "$APP_DESKTOP/node_modules" ]]; then
    npm --prefix "$APP_DESKTOP" ci
fi

npm --prefix "$APP_DESKTOP" run tauri -- build --ci --bundles deb --config '{"bundle":{"createUpdaterArtifacts":false}}'

GERADO="$RAIZ/target/release/bundle/deb/Agork_${VERSAO}_amd64.deb"
if [[ ! -f "$GERADO" ]]; then
    echo "O Tauri não gerou $GERADO." >&2
    exit 1
fi

mkdir -p "$RAIZ/dist"
cp "$GERADO" "$RAIZ/dist/"
echo "Gerado: dist/$(basename "$GERADO")"
