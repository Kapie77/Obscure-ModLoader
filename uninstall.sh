#!/usr/bin/env bash
#
# Remove o mod loader do Obscure 2 numa instalação Linux (Proton/Wine).
#
# Uso:
#   ./uninstall.sh
#   ./uninstall.sh --game-path "/mnt/games/SteamLibrary/steamapps/common/Obscure2"
#   ./uninstall.sh --remove-mods
#
set -euo pipefail
cd "$(dirname "$0")"

GAME_PATH=""
REMOVE_MODS=0

usage() {
    sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --game-path) GAME_PATH="${2:-}"; shift 2 ;;
        --game-path=*) GAME_PATH="${1#*=}"; shift ;;
        --remove-mods) REMOVE_MODS=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *) echo "argumento desconhecido: $1" >&2; usage; exit 1 ;;
    esac
done

steam_libraries() {
    local roots=(
        "$HOME/.steam/steam"
        "$HOME/.steam/root"
        "$HOME/.local/share/Steam"
        "$HOME/.var/app/com.valvesoftware.Steam/.local/share/Steam"
        "$HOME/snap/steam/common/.local/share/Steam"
    )
    local r vdf p
    for r in "${roots[@]}"; do
        [ -d "$r/steamapps" ] || continue
        printf '%s\n' "$r"
        vdf="$r/steamapps/libraryfolders.vdf"
        [ -f "$vdf" ] || continue
        while IFS= read -r p; do
            p="${p//\\\\//}"
            [ -d "$p/steamapps" ] && printf '%s\n' "$p"
        done < <(grep -oE '"path"[[:space:]]+"[^"]+"' "$vdf" |
                 sed -E 's/.*"path"[[:space:]]+"([^"]+)"/\1/')
    done
}

find_in_common() {
    local common="$1" d
    [ -d "$common" ] || return 0
    for d in "$common"/*; do
        [ -d "$d" ] || continue
        if [ "$(basename "$d" | tr '[:upper:]' '[:lower:]')" = "obscure2" ]; then
            printf '%s\n' "$d"
        fi
    done
}

find_game() {
    local lib d
    while IFS= read -r lib; do
        d="$(find_in_common "$lib/steamapps/common")"
        if [ -n "$d" ]; then
            printf '%s\n' "$d"
            return 0
        fi
    done < <(steam_libraries)
    return 1
}

if [ -z "$GAME_PATH" ]; then
    GAME_PATH="$(find_game || true)"
    if [ -z "$GAME_PATH" ]; then
        echo "erro: nao encontrei a pasta do Obscure 2. Use --game-path." >&2
        exit 1
    fi
fi
GAME_PATH="${GAME_PATH%/}"

if pgrep -f "Obscure2\.exe" >/dev/null 2>&1; then
    echo "erro: o Obscure 2 esta rodando. Feche o jogo antes de desinstalar." >&2
    exit 1
fi

DLL="$GAME_PATH/dinput8.dll"
if [ -f "$DLL" ]; then
    rm -f "$DLL"
    echo "Removido: $DLL"
else
    echo "dinput8.dll nao encontrado em $GAME_PATH (nada a fazer)."
fi

if [ -f "$DLL.bak" ]; then
    mv -f "$DLL.bak" "$DLL"
    echo "Backup restaurado: $DLL"
fi

MODS=""
for d in "$GAME_PATH"/*; do
    [ -d "$d" ] || continue
    if [ "$(basename "$d" | tr '[:upper:]' '[:lower:]')" = "~mods" ]; then
        MODS="$d"
        break
    fi
done

if [ -n "$MODS" ]; then
    if [ "$REMOVE_MODS" -eq 1 ]; then
        rm -rf "$MODS"
        echo "Removido: $MODS"
    else
        echo "A pasta '$MODS' foi mantida (use --remove-mods para apagar)."
    fi
fi

echo
echo "Lembre de remover a opcao WINEDLLOVERRIDES=\"dinput8=n,b\" das"
echo "opcoes de inicializacao do jogo no Steam."
