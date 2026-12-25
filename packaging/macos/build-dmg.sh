#!/usr/bin/env bash
# Gera dist/Agork-<versão>-macos-arm64.dmg com o build do Tauri (apps/desktop).
# Requisitos: macOS arm64, Rust stable e Node.js com npm. O app não é assinado nem notarizado.
#
# O Tauri monta o Agork.app (Info.plist, ícones de src-tauri/icons). O .dmg é feito aqui com
# `hdiutil create -srcfolder`, sem montar o volume: o bundle de .dmg do Tauri monta o disco,
# arruma a janela pelo Finder e falha de forma intermitente ao desmontar ("Resource busy").
set -euo pipefail

RAIZ="$(cd "$(dirname "$0")/../.." && pwd)"
APP_DESKTOP="$RAIZ/apps/desktop"
cd "$RAIZ"

if [[ "$(uname -s)" != "Darwin" || "$(uname -m)" != "arm64" ]]; then
    echo "Este script gera o .dmg apenas em macOS arm64." >&2
    exit 1
fi
if ! command -v npm >/dev/null; then
    echo "npm não encontrado no PATH (o build do Tauri usa o frontend em apps/desktop)." >&2
    exit 1
fi

VERSAO="$(node -p "require('$APP_DESKTOP/src-tauri/tauri.conf.json').version")"

# Dependências do frontend e da CLI do Tauri, travadas pelo package-lock.json.
if [[ ! -d "$APP_DESKTOP/node_modules" ]]; then
    npm --prefix "$APP_DESKTOP" ci
fi

# O beforeBuildCommand do tauri.conf.json compila o frontend antes do Rust.
npm --prefix "$APP_DESKTOP" run tauri -- build --ci --bundles app

APP="$RAIZ/target/release/bundle/macos/Agork.app"
if [[ ! -d "$APP" ]]; then
    echo "O Tauri não gerou $APP." >&2
    exit 1
fi

DIST="$RAIZ/dist"
STAGING="$DIST/staging"
DESTINO="$DIST/Agork-$VERSAO-macos-arm64.dmg"
rm -rf "$STAGING"
mkdir -p "$STAGING"
cp -R "$APP" "$STAGING/"
ln -s /Applications "$STAGING/Applications"

hdiutil create \
    -volname "Agork $VERSAO" \
    -srcfolder "$STAGING" \
    -ov -format UDZO \
    "$DESTINO"

rm -rf "$STAGING"
echo "Gerado: dist/$(basename "$DESTINO")"

UPDATER_TAR="$RAIZ/target/release/bundle/macos/Agork.app.tar.gz"
if [[ -f "$UPDATER_TAR" ]]; then
    cp "$UPDATER_TAR" "$DIST/Agork-$VERSAO-macos-arm64.app.tar.gz"
    echo "Gerado: dist/Agork-$VERSAO-macos-arm64.app.tar.gz"
fi
if [[ -f "${UPDATER_TAR}.sig" ]]; then
    cp "${UPDATER_TAR}.sig" "$DIST/Agork-$VERSAO-macos-arm64.app.tar.gz.sig"
    echo "Gerado: dist/Agork-$VERSAO-macos-arm64.app.tar.gz.sig"
fi
