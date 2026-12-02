#!/usr/bin/env bash
#
# Installs the Obscure 1 / Obscure 2 / Final Exam Mod Loader into a Linux Steam
# library (Proton/Wine).
#
# The games are Windows-only; on Linux they run through Proton and the DLL is
# the same. This script finds the game folder, copies dinput8.dll and creates
# the ~mods folder.
#
# Usage:
#   ./install.sh
#   ./install.sh --game-path "/mnt/games/SteamLibrary/steamapps/common/Obscure2"
#   ./install.sh --game-path "/mnt/games/SteamLibrary/steamapps/common/Obscure"
#   ./install.sh --game-path "/mnt/games/SteamLibrary/steamapps/common/Final Exam"
#   ./install.sh --dll dist/dinput8.dll
#
set -euo pipefail
cd "$(dirname "$0")"

GAME_PATH=""
DLL=""

usage() {
    sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --game-path) GAME_PATH="${2:-}"; shift 2 ;;
        --game-path=*) GAME_PATH="${1#*=}"; shift ;;
        --dll) DLL="${2:-}"; shift 2 ;;
        --dll=*) DLL="${1#*=}"; shift ;;
        -h|--help) usage; exit 0 ;;
        *) echo "unknown argument: $1" >&2; usage; exit 1 ;;
    esac
done

. "$(dirname "$0")/tools/detect-game.sh"

# ---------------------------------------------------------------------------
# Locate the game
# ---------------------------------------------------------------------------
if [ -z "$GAME_PATH" ]; then
    GAME_PATH="$(find_obscure2 || true)"
    [ -n "$GAME_PATH" ] || GAME_PATH="$(find_obscure1 || true)"
    [ -n "$GAME_PATH" ] || GAME_PATH="$(find_finalexam || true)"
    if [ -z "$GAME_PATH" ]; then
        cat >&2 <<'EOF'
error: could not find an Obscure folder automatically.

Pass the path manually, for example:
  ./install.sh --game-path "$HOME/.steam/steam/steamapps/common/Obscure2"
  ./install.sh --game-path "$HOME/.steam/steam/steamapps/common/Obscure"
  ./install.sh --game-path "$HOME/.steam/steam/steamapps/common/Final Exam"

You can find it in Steam: Library > Obscure / Obscure 2 / Final Exam >
Manage > Properties > Installed Files > Browse.
EOF
        exit 1
    fi
    echo "==> game found at: $GAME_PATH"
fi

GAME_PATH="${GAME_PATH%/}"
if [ -f "$GAME_PATH/Obscure2.exe" ] || [ -f "$GAME_PATH/obscure2.exe" ]; then
    GAME_LABEL="Obscure 2"
elif [ -f "$GAME_PATH/Obscure.exe" ] || [ -f "$GAME_PATH/obscure.exe" ]; then
    GAME_LABEL="Obscure 1"
elif [ -f "$GAME_PATH/final_exam.exe" ] || [ -f "$GAME_PATH/Final_Exam.exe" ]; then
    GAME_LABEL="Final Exam"
else
    echo "error: neither Obscure.exe, Obscure2.exe nor final_exam.exe was found in '$GAME_PATH'." >&2
    echo "       Use --game-path to point to the right folder." >&2
    exit 1
fi

# ---------------------------------------------------------------------------
# Pick the DLL
# ---------------------------------------------------------------------------
if [ -z "$DLL" ]; then
    for cand in \
        "dist/dinput8.dll" \
        "target/i686-pc-windows-msvc/release/dinput8.dll" \
        "target/i686-pc-windows-gnu/release/dinput8.dll"
    do
        if [ -f "$cand" ]; then
            DLL="$cand"
            break
        fi
    done
fi

if [ -z "$DLL" ] || [ ! -f "$DLL" ]; then
    cat >&2 <<'EOF'
error: dinput8.dll was not found.

Build it with ./build.sh (needs mingw-w64) or use the prebuilt DLL:
  ./install.sh --dll dist/dinput8.dll
EOF
    exit 1
fi

if pgrep -f "final_exam\.exe" >/dev/null 2>&1; then
    echo "error: $GAME_LABEL is running. Close the game before installing." >&2
    exit 1
fi
if pgrep -f "Obscure2?\.exe" >/dev/null 2>&1; then
    echo "error: $GAME_LABEL is running. Close the game before installing." >&2
    exit 1
fi

# ---------------------------------------------------------------------------
# Install
# ---------------------------------------------------------------------------
TARGET="$GAME_PATH/dinput8.dll"
if [ -f "$TARGET" ] && ! cmp -s "$DLL" "$TARGET"; then
    echo "==> backing up the existing dinput8.dll -> dinput8.dll.bak"
    cp -f "$TARGET" "$TARGET.bak"
fi

echo "==> copying $DLL -> $TARGET ($GAME_LABEL)"
cp -f "$DLL" "$TARGET"

MODS=""
for d in "$GAME_PATH"/*; do
    [ -d "$d" ] || continue
    if [ "$(basename "$d" | tr '[:upper:]' '[:lower:]')" = "~mods" ]; then
        MODS="$d"
        break
    fi
done
if [ -z "$MODS" ]; then
    MODS="$GAME_PATH/~mods"
    mkdir -p "$MODS"
fi

INI="$MODS/modloader.ini"
if [ ! -f "$INI" ]; then
    cat > "$INI" <<'EOF'
; Obscure Mod Loader
enabled  = 1
log      = 1
trace    = 0
videos   = 1
textures = 1
EOF
fi

echo
echo "Installed."
echo "  Game: $GAME_LABEL"
echo "  DLL : $TARGET"
echo "  Mods: $MODS"
echo
echo "Each subfolder of '$MODS' is a mod. Keep the game folder layout inside it."
if [ "$GAME_LABEL" = "Obscure 1" ]; then
    echo "  ~mods/My Mod/_common/gdatas.ini"
    echo "  ~mods/My Mod/_levels/a/a000/a000_npc/bark01.png"
    echo "  ~mods/My Mod/_videopc/cin01.bik"
elif [ "$GAME_LABEL" = "Final Exam" ]; then
    echo "  ~mods/My Mod/common/fonts/carton_six.ttf"
    echo "  ~mods/My Mod/common/ui/textures_hd/arrow.png  (overrides arrow.hvt)"
    echo "  ~mods/My Mod/common/videos/dash.ogv"
else
    echo "  ~mods/My Mod/menus/pause_pc.xmc"
    echo "  ~mods/HD Textures/characters/human.hoe"
fi
echo "If two mods provide the same file, the last one in alphabetical order wins."
echo "The log is written to:  ~mods/modloader.log"
echo
echo "IMPORTANT (Steam): add this to the game's launch options"
echo "  WINEDLLOVERRIDES=\"dinput8=n,b\" %command%"
echo "otherwise Proton may load its own dinput8 and ignore ours."
