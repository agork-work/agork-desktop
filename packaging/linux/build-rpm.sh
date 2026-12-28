#!/usr/bin/env bash
# Gera dist/Agork-<versão>-1.x86_64.rpm com o build do Tauri (apps/desktop).
# Requisitos: Linux x86_64, Rust stable, Node.js com npm, rpm e as bibliotecas do WebKitGTK:
#   sudo apt-get install -y libwebkit2gtk-4.1-dev librsvg2-dev libdbus-1-dev build-essential file rpm
#
# O Tauri monta o pacote RPM (atalho .desktop, ícones de src-tauri/icons e metadados do
# tauri.conf.json).
set -euo pipefail

RAIZ="$(cd "$(dirname "$0")/../.." && pwd)"
APP_DESKTOP="$RAIZ/apps/desktop"
cd "$RAIZ"

if [[ "$(uname -s)" != "Linux" || "$(uname -m)" != "x86_64" ]]; then
    echo "Este script gera o .rpm apenas em Linux x86_64." >&2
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

if [[ ! -d "$APP_DESKTOP/node_modules" ]]; then
    npm --prefix "$APP_DESKTOP" ci
fi

npm --prefix "$APP_DESKTOP" run tauri -- build --ci --bundles rpm --config '{"bundle":{"createUpdaterArtifacts":false}}'

shopt -s nullglob
GERADOS=("$RAIZ"/target/release/bundle/rpm/*.rpm)
if [[ ${#GERADOS[@]} -eq 0 ]]; then
    echo "O Tauri não gerou nenhum pacote .rpm em target/release/bundle/rpm/." >&2
    exit 1
fi

mkdir -p "$RAIZ/dist"
for arquivo in "${GERADOS[@]}"; do
    cp "$arquivo" "$RAIZ/dist/"
    echo "Gerado: dist/$(basename "$arquivo")"
done
