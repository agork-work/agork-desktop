#!/usr/bin/env bash
# Gera dist/Agork-<versão>-linux-x86_64.AppImage com o build do Tauri (apps/desktop).
# Requisitos: Linux x86_64, Rust stable, Node.js com npm e as bibliotecas do WebKitGTK:
#   sudo apt-get install -y libwebkit2gtk-4.1-dev librsvg2-dev libdbus-1-dev build-essential file patchelf
#
# O Tauri baixa o linuxdeploy na primeira vez e monta o AppDir (AppRun, .desktop, ícones de
# src-tauri/icons e as bibliotecas do WebKitGTK); não precisa de appimagetool.
set -euo pipefail

RAIZ="$(cd "$(dirname "$0")/../.." && pwd)"
APP_DESKTOP="$RAIZ/apps/desktop"
cd "$RAIZ"

if [[ "$(uname -s)" != "Linux" || "$(uname -m)" != "x86_64" ]]; then
    echo "Este script gera o AppImage apenas em Linux x86_64." >&2
    exit 1
fi
if ! command -v npm >/dev/null; then
    echo "npm não encontrado no PATH (o build do Tauri usa o frontend em apps/desktop)." >&2
    exit 1
fi
if ! pkg-config --exists webkit2gtk-4.1; then
    echo "WebKitGTK 4.1 não encontrado. Instale: sudo apt-get install -y libwebkit2gtk-4.1-dev librsvg2-dev libdbus-1-dev patchelf" >&2
    exit 1
fi

VERSAO="$(node -p "require('$APP_DESKTOP/src-tauri/tauri.conf.json').version")"

if [[ ! -d "$APP_DESKTOP/node_modules" ]]; then
    npm --prefix "$APP_DESKTOP" ci
fi

npm --prefix "$APP_DESKTOP" run tauri -- build --ci --bundles appimage

GERADO="$RAIZ/target/release/bundle/appimage/Agork_${VERSAO}_amd64.AppImage"
if [[ ! -f "$GERADO" ]]; then
    echo "O Tauri não gerou $GERADO." >&2
    exit 1
fi

mkdir -p "$RAIZ/dist"
DESTINO="$RAIZ/dist/Agork-$VERSAO-linux-x86_64.AppImage"
cp "$GERADO" "$DESTINO"
chmod +x "$DESTINO"
echo "Gerado: dist/$(basename "$DESTINO")"

if [[ -f "${GERADO}.sig" ]]; then
    cp "${GERADO}.sig" "${DESTINO}.sig"
    echo "Gerado: dist/$(basename "${DESTINO}.sig")"
fi
