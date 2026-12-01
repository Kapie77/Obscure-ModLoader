#!/usr/bin/env bash
#
# Graphical installer for the Obscure 1 / Obscure 2 / Final Exam Mod Loader on
# Linux (Steam/Proton).
#
# Uses zenity (GNOME, Steam Deck) or kdialog (KDE). If neither is available,
# it falls back to the command line installer.
#
# Usage:
#   ./install-gui.sh
#   ./install-gui.sh --game-path "/path/to/Obscure2"
#   ./install-gui.sh --game-path "/path/to/Obscure"
#   ./install-gui.sh --game-path "/path/to/Final Exam"
#
set -euo pipefail
ROOT="$(cd "$(dirname "$0")" && pwd)"
cd "$ROOT"

. "$ROOT/tools/detect-game.sh"

# ---------------------------------------------------------------------------
# Pick a dialog toolkit
# ---------------------------------------------------------------------------
GUI=""
if [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
    if command -v zenity >/dev/null 2>&1; then
        GUI="zenity"
    elif command -v kdialog >/dev/null 2>&1; then
        GUI="kdialog"
    fi
fi

if [ -z "$GUI" ]; then
    echo "zenity/kdialog not found (or no desktop session); using the terminal installer."
    exec "$ROOT/install.sh" "$@"
fi

ICON="$ROOT/gui/icon.png"
ICON_ARGS=()
[ -f "$ICON" ] && ICON_ARGS=(--window-icon="$ICON")

if [ "$GUI" = "zenity" ]; then
    DIALOG_BIN="zenity"
else
    DIALOG_BIN="kdialog"
fi

esc() {
    printf '%s' "$1" | sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g'
}

gui_info() {
    local title="$1" text="$2"
    if [ "$GUI" = "zenity" ]; then
        zenity "${ICON_ARGS[@]}" --info --title="$title" --text="$(esc "$text")" --width=480
    else
        kdialog --title "$title" --icon "$ICON" --msgbox "$text"
    fi
}

gui_error() {
    local title="$1" text="$2"
    if [ "$GUI" = "zenity" ]; then
        zenity "${ICON_ARGS[@]}" --error --title="$title" --text="$(esc "$text")" --width=480
    else
        kdialog --title "$title" --icon "$ICON" --error "$text"
    fi
}

gui_yesno() {
    local title="$1" text="$2"
    if [ "$GUI" = "zenity" ]; then
        zenity "${ICON_ARGS[@]}" --question --title="$title" --text="$(esc "$text")" --width=460
    else
        kdialog --title "$title" --icon "$ICON" --yesno "$text"
    fi
}

gui_pick_folder() {
    if [ "$GUI" = "zenity" ]; then
        zenity "${ICON_ARGS[@]}" --file-selection --directory \
            --title="Select the game folder (the one with Obscure.exe, Obscure2.exe or final_exam.exe)"
    else
        kdialog --title "Select the game folder" --getexistingdirectory "$HOME"
    fi
}

gui_text() {
    local title="$1" text="$2" tmp
    tmp="$(mktemp)"
    printf '%s\n' "$text" > "$tmp"
    if [ "$GUI" = "zenity" ]; then
        zenity "${ICON_ARGS[@]}" --text-info --title="$title" --filename="$tmp" \
            --width=620 --height=400
    else
        kdialog --title "$title" --textbox "$tmp" 620 400
    fi
    rm -f "$tmp"
}

gui_choose_action() {
    local game="$1" label="$2" state="not installed" choice text
    [ -f "$game/dinput8.dll" ] && state="installed"
    printf -v text 'Game: %s\nFolder:\n%s\nMod loader: %s\n\nChoose an action:' "$label" "$game" "$state"

    if [ "$GUI" = "zenity" ]; then
        choice="$(zenity "${ICON_ARGS[@]}" --list --title="Obscure Mod Loader" \
            --text="$(esc "$text")" \
            --column="Action" --width=520 --height=360 \
            "Install" "Uninstall" "Open ~mods folder" "Quit")" || return 1
        printf '%s\n' "$choice"
    else
        choice="$(kdialog --title "Obscure Mod Loader" --icon "$ICON" \
            --menu "$text" \
            install "Install" uninstall "Uninstall" open "Open ~mods folder" quit "Quit")" || return 1
        printf '%s\n' "$choice"
    fi
}

gui_choose_mods() {
    local game="$1" choice text
    printf -v text 'Uninstall the mod loader from:\n%s\n\nWhat about the ~mods folder?' "$game"

    if [ "$GUI" = "zenity" ]; then
        choice="$(zenity "${ICON_ARGS[@]}" --list --title="Uninstall" \
            --text="$(esc "$text")" \
            --column="Choice" --width=520 --height=320 \
            "Keep my mods" "Delete ~mods and all mods" "Cancel")" || return 1
    else
        choice="$(kdialog --title "Uninstall" --icon "$ICON" \
            --menu "$text" \
            keep "Keep my mods" delete "Delete ~mods and all mods" cancel "Cancel")" || return 1
    fi

    case "$choice" in
        "Keep my mods"|keep) echo "keep" ;;
        "Delete ~mods and all mods"|delete) echo "delete" ;;
        *) echo "cancel" ;;
    esac
}

find_mods() {
    local game="$1" d
    for d in "$game"/*; do
        [ -d "$d" ] || continue
        if [ "$(basename "$d" | tr '[:upper:]' '[:lower:]')" = "~mods" ]; then
            printf '%s\n' "$d"
            return 0
        fi
    done
    return 1
}

# ---------------------------------------------------------------------------
# Initial game folder
# ---------------------------------------------------------------------------
GAME="${1:-}"
if [ "$GAME" = "--game-path" ]; then
    GAME="${2:-}"
fi

if [ -z "$GAME" ]; then
    GAME="$(find_obscure2 || true)"
    [ -n "$GAME" ] || GAME="$(find_obscure1 || true)"
    [ -n "$GAME" ] || GAME="$(find_finalexam || true)"
fi
if [ -z "$GAME" ]; then
    GAME="$(gui_pick_folder)" || exit 0
fi
GAME="${GAME%/}"

game_label() {
    if [ -f "$1/Obscure2.exe" ] || [ -f "$1/obscure2.exe" ]; then
        printf 'Obscure 2'
    elif [ -f "$1/final_exam.exe" ] || [ -f "$1/Final_Exam.exe" ]; then
        printf 'Final Exam'
    else
        printf 'Obscure 1'
    fi
}

# ---------------------------------------------------------------------------
# Main loop
# ---------------------------------------------------------------------------
while :; do
    if [ ! -f "$GAME/Obscure.exe" ] && [ ! -f "$GAME/obscure.exe" ] && \
       [ ! -f "$GAME/Obscure2.exe" ] && [ ! -f "$GAME/obscure2.exe" ] && \
       [ ! -f "$GAME/final_exam.exe" ] && [ ! -f "$GAME/Final_Exam.exe" ]; then
        printf -v msg 'Obscure.exe / Obscure2.exe / final_exam.exe was not found in:\n%s\n\nPick the folder that contains the game executable.' "$GAME"
        gui_error "Folder not valid" "$msg"
        GAME="$(gui_pick_folder)" || exit 0
        GAME="${GAME%/}"
        continue
    fi

    LABEL="$(game_label "$GAME")"
    action="$(gui_choose_action "$GAME" "$LABEL")" || exit 0

    case "$action" in
        "Install"|install)
            output="$(./install.sh --game-path "$GAME" 2>&1)" && code=0 || code=$?
            gui_text "Installation log" "$output"
            if [ "$code" -eq 0 ]; then
                printf -v msg 'The mod loader is installed for %s.\n\nPut your mods in:\n%s/~mods\n\nSteam launch option:\nWINEDLLOVERRIDES="dinput8=n,b" %%command%%' "$LABEL" "$GAME"
                gui_info "Installed" "$msg"
            else
                gui_error "Install failed" "The installer returned an error. See the log for details."
            fi
            ;;
        "Uninstall"|uninstall)
            mode="$(gui_choose_mods "$GAME")" || continue
            if [ "$mode" = "cancel" ]; then
                continue
            fi
            if [ "$mode" = "delete" ]; then
                gui_yesno "Delete all mods?" "This will delete the ~mods folder and ALL installed mods. Continue?" || continue
                extra="--remove-mods"
            else
                extra=""
            fi
            # shellcheck disable=SC2086
            output="$(./uninstall.sh --game-path "$GAME" $extra 2>&1)" && code=0 || code=$?
            gui_text "Uninstall log" "$output"
            if [ "$code" -eq 0 ]; then
                gui_info "Uninstalled" "The mod loader was removed."
            else
                gui_error "Uninstall failed" "The uninstaller returned an error. See the log for details."
            fi
            ;;
        "Open ~mods folder"|open)
            if mods="$(find_mods "$GAME")"; then
                if command -v xdg-open >/dev/null 2>&1; then
                    xdg-open "$mods" >/dev/null 2>&1 &
                else
                    gui_info "Mods folder" "$mods"
                fi
            else
                gui_info "Mods folder" "The ~mods folder does not exist yet.
Install the loader first."
            fi
            ;;
        *)
            exit 0
            ;;
    esac
done
