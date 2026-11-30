#!/usr/bin/env bash
#
# Compila o mod loader como uma DLL 32-bit do Windows.
# No Linux o jogo roda via Proton/Wine, então a DLL é a mesma.
#
# Uso:
#   ./build.sh
#   TARGET=i686-pc-windows-gnu ./build.sh
#
set -euo pipefail
cd "$(dirname "$0")"

TARGET="${TARGET:-i686-pc-windows-gnu}"

if ! command -v cargo >/dev/null 2>&1; then
    echo "erro: cargo nao encontrado. Instale o Rust: https://rustup.rs" >&2
    exit 1
fi

if ! rustup target list --installed 2>/dev/null | grep -qx "$TARGET"; then
    echo "==> adicionando target $TARGET"
    rustup target add "$TARGET"
fi

if [ "$TARGET" = "i686-pc-windows-gnu" ] && ! command -v i686-w64-mingw32-gcc >/dev/null 2>&1; then
    cat >&2 <<'EOF'
erro: falta o mingw-w64 (i686-w64-mingw32-gcc).

  Debian/Ubuntu : sudo apt install mingw-w64
  Arch          : sudo pacman -S mingw-w64-gcc
  Fedora        : sudo dnf install mingw32-gcc
  openSUSE      : sudo zypper install cross-i686-w64-mingw32-gcc

Se preferir nao compilar, use a DLL pronta em dist/dinput8.dll.
EOF
    exit 1
fi

cargo build --release --target "$TARGET"

OUT="target/$TARGET/release/dinput8.dll"
echo
echo "OK -> $OUT"
echo "Instale com:  ./install.sh"
