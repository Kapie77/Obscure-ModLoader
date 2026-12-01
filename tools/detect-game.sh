#!/usr/bin/env bash
#
# Locates an Obscure game folder inside the Steam libraries (Linux).
#
# Source this file and call one of:
#
#   . "$(dirname "$0")/tools/detect-game.sh"
#   game="$(find_obscure2 || true)"   # Obscure 2 (Obscure2.exe)
#   game="$(find_obscure1 || true)"   # Obscure 1 (Obscure.exe)
#   game="$(find_finalexam || true)"  # Final Exam (final_exam.exe)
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

# Case-insensitive `test -f "$dir/$exe"` (Proton may expose either casing).
has_exe() {
    local dir="$1" exe="$2" f base want
    want="$(printf '%s' "$exe" | tr '[:upper:]' '[:lower:]')"
    for f in "$dir"/*; do
        [ -f "$f" ] || continue
        base="$(basename "$f" | tr '[:upper:]' '[:lower:]')"
        [ "$base" = "$want" ] && return 0
    done
    return 1
}

find_in_common() {
    local common="$1" folder="$2" exe="$3" d name fallback=""
    [ -d "$common" ] || return 0
    for d in "$common"/*; do
        [ -d "$d" ] || continue
        has_exe "$d" "$exe" || continue
        name="$(basename "$d" | tr '[:upper:]' '[:lower:]')"
        if [ "$name" = "$folder" ]; then
            printf '%s\n' "$d"
            return 0
        fi
        [ -n "$fallback" ] || fallback="$d"
    done
    [ -n "$fallback" ] && printf '%s\n' "$fallback"
    return 0
}

find_obscure_dir() {
    local folder="$1" exe="$2" lib d
    while IFS= read -r lib; do
        [ -n "$lib" ] || continue
        d="$(find_in_common "$lib/steamapps/common" "$folder" "$exe")"
        if [ -n "$d" ]; then
            printf '%s\n' "$d"
            return 0
        fi
    done < <(steam_libraries)
    return 1
}

find_obscure2() {
    find_obscure_dir "obscure2" "Obscure2.exe"
}

find_obscure1() {
    find_obscure_dir "obscure" "Obscure.exe"
}

find_finalexam() {
    find_obscure_dir "final exam" "final_exam.exe"
}
