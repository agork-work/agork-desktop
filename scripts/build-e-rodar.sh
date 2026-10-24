#!/usr/bin/env bash
# Gera o build de release do app e, no macOS, o .dmg atualizado; abre o app por padrão.
#
# Uso (de qualquer pasta):
#   ./scripts/build-e-rodar.sh            # build, .dmg no macOS e abre o app
#   ./scripts/build-e-rodar.sh --so-build # build e .dmg no macOS, sem abrir
#   ./scripts/build-e-rodar.sh --dev      # modo de desenvolvimento, com recarga automática
#
# No macOS gera o .app e o .dmg versionado em dist/, depois abre com `open`, fechando antes uma
# instância aberta do Agork para que a janela seja do build novo. No Linux roda o binário
# target/release/agork-desktop. O --dev roda `tauri dev`: o frontend recarrega ao salvar e o
# backend Rust recompila; encerre com Ctrl+C.
set -euo pipefail

SCRIPT="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
RAIZ="$(cd "$(dirname "$SCRIPT")/.." && pwd)"
APP_DESKTOP="$RAIZ/apps/desktop"
cd "$RAIZ"

ABRIR=1
DEV=0
case "${1:-}" in
    "") ;;
    --so-build) ABRIR=0 ;;
    --dev) DEV=1 ;;
    -h | --help)
        sed -n '2,12p' "$SCRIPT" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    *)
        echo "Opção desconhecida: $1 (use --so-build, --dev ou --help)" >&2
        exit 1
        ;;
esac

# O rustup do Homebrew deixa os atalhos do cargo fora do PATH padrão.
if ! command -v cargo >/dev/null; then
    for pasta in /opt/homebrew/opt/rustup/bin /usr/local/opt/rustup/bin "$HOME/.cargo/bin"; do
        if [[ -x "$pasta/cargo" ]]; then
            export PATH="$pasta:$PATH"
            break
        fi
    done
fi
for comando in cargo npm node; do
    if ! command -v "$comando" >/dev/null; then
        echo "$comando não encontrado no PATH." >&2
        exit 1
    fi
done

# Dependências do frontend e da CLI do Tauri, travadas pelo package-lock.json.
if [[ ! -d "$APP_DESKTOP/node_modules" ]]; then
    echo "Instalando as dependências do frontend..."
    npm --prefix "$APP_DESKTOP" ci
fi

if [[ "$DEV" == 1 ]]; then
    # O beforeDevCommand do tauri.conf.json sobe o Vite na porta 1420.
    exec npm --prefix "$APP_DESKTOP" run tauri -- dev
fi

case "$(uname -s)" in
    Darwin)
        # O beforeBuildCommand do tauri.conf.json compila o frontend antes do Rust.
        npm --prefix "$APP_DESKTOP" run tauri -- build --ci --bundles app
        APP="$RAIZ/target/release/bundle/macos/Agork.app"
        if [[ ! -d "$APP" ]]; then
            echo "O Tauri não gerou $APP." >&2
            exit 1
        fi
        echo "Build pronto: $APP"
        "$RAIZ/packaging/macos/build-dmg.sh"
        [[ "$ABRIR" == 1 ]] || exit 0

        if pgrep -f "Agork.app/Contents/MacOS/agork-desktop" >/dev/null; then
            echo "Fechando o Agork aberto..."
            osascript -e 'quit app "Agork"' >/dev/null 2>&1 || true
            for _ in $(seq 1 20); do
                pgrep -f "Agork.app/Contents/MacOS/agork-desktop" >/dev/null || break
                sleep 0.25
            done
        fi
        open "$APP"
        echo "Agork aberto."
        ;;
    Linux)
        npm --prefix "$APP_DESKTOP" run tauri -- build --ci --no-bundle
        BINARIO="$RAIZ/target/release/agork-desktop"
        echo "Build pronto: $BINARIO"
        [[ "$ABRIR" == 1 ]] || exit 0
        exec "$BINARIO"
        ;;
    *)
        echo "Sistema não suportado: $(uname -s) (use macOS ou Linux)." >&2
        exit 1
        ;;
esac
