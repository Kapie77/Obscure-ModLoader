#!/usr/bin/env bash
#
# Removes the Obscure 1 / Obscure 2 / Final Exam Mod Loader from a Linux Steam
# library (Proton/Wine).
#
# Usage:
#   ./uninstall.sh
#   ./uninstall.sh --game-path "/mnt/games/SteamLibrary/steamapps/common/Obscure2"
#   ./uninstall.sh --game-path "/mnt/games/SteamLibrary/steamapps/common/Obscure"
#   ./uninstall.sh --game-path "/mnt/games/SteamLibrary/steamapps/common/Final Exam"
#   ./uninstall.sh --remove-mods
#
set -euo pipefail
cd "$(dirname "$0")"

GAME_PATH=""
REMOVE_MODS=0

usage() {
    sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --game-path) GAME_PATH="${2:-}"; shift 2 ;;
        --game-path=*) GAME_PATH="${1#*=}"; shift ;;
        --remove-mods) REMOVE_MODS=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *) echo "unknown argument: $1" >&2; usage; exit 1 ;;
    esac
done

. "$(dirname "$0")/tools/detect-game.sh"

if [ -z "$GAME_PATH" ]; then
    GAME_PATH="$(find_obscure2 || true)"
    [ -n "$GAME_PATH" ] || GAME_PATH="$(find_obscure1 || true)"
    [ -n "$GAME_PATH" ] || GAME_PATH="$(find_finalexam || true)"
    if [ -z "$GAME_PATH" ]; then
        echo "error: could not find an Obscure folder. Use --game-path." >&2
        exit 1
    fi
fi
GAME_PATH="${GAME_PATH%/}"

if [ -f "$GAME_PATH/Obscure2.exe" ] || [ -f "$GAME_PATH/obscure2.exe" ]; then
    GAME_LABEL="Obscure 2"
elif [ -f "$GAME_PATH/final_exam.exe" ] || [ -f "$GAME_PATH/Final_Exam.exe" ]; then
    GAME_LABEL="Final Exam"
else
    GAME_LABEL="Obscure 1"
fi

if pgrep -f "final_exam\.exe" >/dev/null 2>&1; then
    echo "error: $GAME_LABEL is running. Close the game before uninstalling." >&2
    exit 1
fi
if pgrep -f "Obscure2?\.exe" >/dev/null 2>&1; then
    echo "error: $GAME_LABEL is running. Close the game before uninstalling." >&2
    exit 1
fi

DLL="$GAME_PATH/dinput8.dll"
if [ -f "$DLL" ]; then
    rm -f "$DLL"
    echo "Removed: $DLL"
else
    echo "dinput8.dll was not installed in $GAME_PATH (nothing to do)."
fi

if [ -f "$DLL.bak" ]; then
    mv -f "$DLL.bak" "$DLL"
    echo "Backup restored: $DLL"
fi

# Windows XP support file (only present when the XP-compatible DLL was used).
if [ -f "$GAME_PATH/xpcompat.dll" ]; then
    rm -f "$GAME_PATH/xpcompat.dll"
    echo "Removed: $GAME_PATH/xpcompat.dll"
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
        echo "Removed: $MODS"
    else
        echo "Kept:    $MODS (your mods are safe; use --remove-mods to delete)"
    fi
fi

echo
echo "If you added WINEDLLOVERRIDES=\"dinput8=n,b\" to the launch options,"
echo "remove it to go back to the original configuration."
