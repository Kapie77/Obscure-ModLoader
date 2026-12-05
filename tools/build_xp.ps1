<#
.SYNOPSIS
    Builds the Windows XP-compatible dinput8.dll and xpcompat.dll.

.DESCRIPTION
    The normal build targets Vista+.  The Chinese retail release of Obscure 1
    runs on Windows XP and is SafeDisc-packed, so it needs a DLL built with the
    static CRT whose KERNEL32 imports are redirected to a small xpcompat.dll.

    Requirements:
      * Rust with the i686-pc-windows-msvc target
      * Visual Studio Build Tools (cl.exe for x86)
      * Python 3 with pefile (`pip install pefile`)

    Outputs:
      dist/dinput8_xp.dll   copy to the game folder as dinput8.dll
      dist/xpcompat.dll     copy next to it

.EXAMPLE
    .\tools\build_xp.ps1
#>

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

function Require-Command([string]$name, [string]$hint) {
    if (-not (Get-Command $name -ErrorAction SilentlyContinue)) {
        throw "$name was not found. $hint"
    }
}

Require-Command cargo "Install Rust from https://rustup.rs"
Require-Command python "Install Python 3 and run: pip install pefile"

& cmd.exe /c 'python -c "import pefile" >nul 2>&1'
if ($LASTEXITCODE -ne 0) {
    throw "Python module 'pefile' is missing. Run: pip install pefile"
}

$vcvars = $null
$vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
if (Test-Path $vswhere) {
    $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if ($vs) {
        $candidate = Join-Path $vs "VC\Auxiliary\Build\vcvars32.bat"
        if (Test-Path $candidate) { $vcvars = $candidate }
    }
}
if (-not $vcvars) {
    foreach ($candidate in @(
        "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars32.bat",
        "C:\Program Files\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars32.bat"
    )) {
        if (Test-Path $candidate) { $vcvars = $candidate; break }
    }
}
if (-not $vcvars) {
    throw "vcvars32.bat was not found. Install the Visual Studio C++ build tools."
}

# --- main DLL -------------------------------------------------------------
$env:RUSTFLAGS = "-C target-feature=+crt-static"
$env:CARGO_TARGET_DIR = Join-Path $root "target_xp"
Push-Location $root
try {
    Write-Host "==> building dinput8.dll (static CRT)" -ForegroundColor Cyan
    $log = Join-Path ([System.IO.Path]::GetTempPath()) "obscure-build-xp.log"
    & cmd.exe /c "cargo build --release --target i686-pc-windows-msvc > `"$log`" 2>&1"
    $code = $LASTEXITCODE
} finally {
    Pop-Location
}
if ($code -ne 0) {
    Get-Content $log -Tail 20 -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "    $_" }
    throw "cargo build failed ($code)"
}

$built = Join-Path $env:CARGO_TARGET_DIR "i686-pc-windows-msvc\release\dinput8.dll"
if (-not (Test-Path $built)) { throw "built DLL not found: $built" }

# --- xpcompat.def ---------------------------------------------------------
Write-Host "==> generating xpcompat.def" -ForegroundColor Cyan
& python (Join-Path $root "tools\make_xpcompat_def.py") $built (Join-Path $root "xpcompat\xpcompat.def")
if ($LASTEXITCODE -ne 0) { throw "make_xpcompat_def.py failed ($LASTEXITCODE)" }

# --- xpcompat.dll ---------------------------------------------------------
Write-Host "==> compiling xpcompat.dll" -ForegroundColor Cyan
$bat = Join-Path ([System.IO.Path]::GetTempPath()) "obscure_build_xpcompat.bat"
@"
@echo off
call "$vcvars" >nul
cd /d "$root\xpcompat"
cl /nologo /LD /Od /W3 /GS- xpcompat.c /link /NODEFAULTLIB /DEF:xpcompat.def /MACHINE:X86 /OUT:xpcompat.dll /ENTRY:DllMain kernel32.lib
"@ | Set-Content -Encoding ASCII $bat
& cmd.exe /c $bat
Remove-Item $bat -Force -ErrorAction SilentlyContinue
if (-not (Test-Path (Join-Path $root "xpcompat\xpcompat.dll"))) {
    throw "xpcompat.dll was not produced"
}

# --- redirect imports -----------------------------------------------------
Write-Host "==> redirecting imports to xpcompat.dll" -ForegroundColor Cyan
$dist = Join-Path $root "dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null
& python (Join-Path $root "tools\patch_xp_imports.py") $built (Join-Path $dist "dinput8_xp.dll")
if ($LASTEXITCODE -ne 0) { throw "patch_xp_imports.py failed ($LASTEXITCODE)" }

Copy-Item (Join-Path $root "xpcompat\xpcompat.dll") (Join-Path $dist "xpcompat.dll") -Force

Write-Host ""
Write-Host "OK" -ForegroundColor Green
Write-Host "  dist\dinput8_xp.dll"
Write-Host "  dist\xpcompat.dll"
Write-Host "Copy both to the game folder; dinput8_xp.dll must be renamed to dinput8.dll."
