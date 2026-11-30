#!/usr/bin/env bash
#
# Locates the Obscure 2 folder inside the Steam libraries (Linux).
#
# Source this file and call find_obscure2:
#
#   . "$(dirname "$0")/tools/detect-game.sh"
#   game="$(find_obscure2 || true)"
#
# Works with native Steam, the Flatpak build and the Snap build.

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
            return 0
        fi
    done
    return 0
}

find_obscure2() {
    local lib d
    while IFS= read -r lib; do
        [ -n "$lib" ] || continue
        d="$(find_in_common "$lib/steamapps/common")"
        if [ -n "$d" ]; then
            printf '%s\n' "$d"
            return 0
        fi
    done < <(steam_libraries)
    return 1
}
