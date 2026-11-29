#!/usr/bin/env bash
#
# Instala o mod loader do Obscure 2 numa instalação Linux (Proton/Wine).
#
# O jogo é Windows-only; no Linux ele roda via Proton, e a DLL é a mesma.
# Este script localiza a pasta do jogo nas Steam Libraries, copia o
# dinput8.dll e cria a pasta ~mods.
#
# Uso:
#   ./install.sh
#   ./install.sh --game-path "/mnt/games/SteamLibrary/steamapps/common/Obscure2"
#   ./install.sh --dll dist/dinput8.dll
#
set -euo pipefail
cd "$(dirname "$0")"

GAME_PATH=""
DLL=""

usage() {
    sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --game-path) GAME_PATH="${2:-}"; shift 2 ;;
        --game-path=*) GAME_PATH="${1#*=}"; shift ;;
        --dll) DLL="${2:-}"; shift 2 ;;
        --dll=*) DLL="${1#*=}"; shift ;;
        -h|--help) usage; exit 0 ;;
        *) echo "argumento desconhecido: $1" >&2; usage; exit 1 ;;
    esac
done

# ---------------------------------------------------------------------------
# Localizar a pasta do jogo
# ---------------------------------------------------------------------------

# Lista as Steam Libraries conhecidas (nativas, Flatpak, Snap) e as que
# aparecem em libraryfolders.vdf.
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

# Procura "Obscure2" sem diferenciar maiúsculas dentro de steamapps/common.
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
        cat >&2 <<'EOF'
erro: nao encontrei a pasta do Obscure 2 automaticamente.

Informe o caminho manualmente, por exemplo:
  ./install.sh --game-path "$HOME/.steam/steam/steamapps/common/Obscure2"

Ou descubra o caminho no Steam: Biblioteca > Obscure 2 > Gerenciar >
Propriedades > Arquivos locais > Procurar.
EOF
        exit 1
    fi
    echo "==> jogo encontrado em: $GAME_PATH"
fi

GAME_PATH="${GAME_PATH%/}"
if [ ! -f "$GAME_PATH/Obscure2.exe" ] && [ ! -f "$GAME_PATH/obscure2.exe" ]; then
    echo "erro: Obscure2.exe nao encontrado em '$GAME_PATH'." >&2
    echo "      Use --game-path para apontar a pasta certa." >&2
    exit 1
fi

# ---------------------------------------------------------------------------
# Escolher a DLL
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
erro: dinput8.dll nao encontrada.

Compile com  ./build.sh  (precisa de mingw-w64) ou use a DLL pronta:
  ./install.sh --dll dist/dinput8.dll
EOF
    exit 1
fi

# O jogo nao pode estar rodando (a DLL fica travada).
if pgrep -f "Obscure2\.exe" >/dev/null 2>&1; then
    echo "erro: o Obscure 2 esta rodando. Feche o jogo antes de instalar." >&2
    exit 1
fi

# ---------------------------------------------------------------------------
# Instalar
# ---------------------------------------------------------------------------

TARGET="$GAME_PATH/dinput8.dll"
if [ -f "$TARGET" ] && ! cmp -s "$DLL" "$TARGET"; then
    echo "==> backup do dinput8.dll existente -> dinput8.dll.bak"
    cp -f "$TARGET" "$TARGET.bak"
fi

echo "==> copiando $DLL -> $TARGET"
cp -f "$DLL" "$TARGET"

# Pasta ~mods (aceita variacao de maiusculas ja existente).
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

INI=""
for f in "$MODS"/*; do
    [ -f "$f" ] || continue
    if [ "$(basename "$f" | tr '[:upper:]' '[:lower:]')" = "modloader.ini" ]; then
        INI="$f"
        break
    fi
done
if [ -z "$INI" ]; then
    INI="$MODS/modloader.ini"
    cat > "$INI" <<'EOF'
; Obscure 2 Mod Loader
enabled = 1
log     = 1
trace   = 0
videos  = 1
textures = 1
EOF
fi

echo
echo "Instalado!"
echo "  DLL : $TARGET"
echo "  Mods: $MODS"
echo
echo "Cada subpasta de '$MODS' e um mod. Dentro dela use a estrutura do jogo:"
echo "  ~mods/Meu Mod/menus/pause_pc.xmc"
echo "  ~mods/HD Textures/characters/human.hoe"
echo "Varios mods com o mesmo arquivo: vence o ultimo em ordem alfabetica."
echo "O log fica em:  ~mods/modloader.log"
echo
echo "IMPORTANTE (Steam): adicione nas opcoes de inicializacao do jogo"
echo "  WINEDLLOVERRIDES=\"dinput8=n,b\" %command%"
echo "sem isso o Proton pode usar a dinput8 dele e ignorar a nossa."
