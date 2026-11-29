<#
.SYNOPSIS
    Compila e instala o mod loader do Obscure 2.

.EXAMPLE
    .\install.ps1
    .\install.ps1 -GamePath "D:\Steam\steamapps\common\Obscure2"
#>
param(
    [string]$GamePath = "C:\Program Files (x86)\Steam\steamapps\common\Obscure2",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path

$exe = Join-Path $GamePath "Obscure2.exe"
if (-not (Test-Path $exe)) {
    throw "Obscure2.exe nao encontrado em '$GamePath'. Use -GamePath para apontar a pasta certa."
}

if (-not $SkipBuild) {
    Write-Host "==> Compilando..." -ForegroundColor Cyan
    rustup target add i686-pc-windows-msvc 2>&1 | Out-Null
    Push-Location $root
    try {
        cargo build --release --target i686-pc-windows-msvc
        if ($LASTEXITCODE -ne 0) { throw "cargo build falhou (codigo $LASTEXITCODE)" }
    } finally {
        Pop-Location
    }
}

$dll = Join-Path $root "target\i686-pc-windows-msvc\release\dinput8.dll"
if (-not (Test-Path $dll)) {
    $fallback = Join-Path $root "dist\dinput8.dll"
    if (Test-Path $fallback) {
        Write-Host "==> Build nao encontrada, usando $fallback" -ForegroundColor Yellow
        $dll = $fallback
    } else {
        throw "dinput8.dll nao encontrado. Compile com cargo ou use a DLL pronta em dist\dinput8.dll."
    }
}

if (Get-Process Obscure2 -ErrorAction SilentlyContinue) {
    throw "Feche o Obscure2 antes de instalar."
}

$target = Join-Path $GamePath "dinput8.dll"
if (Test-Path $target) {
    Write-Host "==> Backup do dinput8.dll existente..." -ForegroundColor Yellow
    Copy-Item $target "$target.bak" -Force
}

Write-Host "==> Instalando em $GamePath" -ForegroundColor Cyan
Copy-Item $dll $target -Force

$mods = Join-Path $GamePath "~mods"
New-Item -ItemType Directory -Force -Path $mods | Out-Null
$ini = Join-Path $mods "modloader.ini"
if (-not (Test-Path $ini)) {
    @"
; Obscure 2 Mod Loader
enabled = 1
log     = 1
trace   = 0
videos  = 1
textures = 1
"@ | Set-Content -Encoding ASCII $ini
}

Write-Host ""
Write-Host "Instalado!" -ForegroundColor Green
Write-Host "  DLL : $target"
Write-Host "  Mods: $mods"
Write-Host ""
Write-Host "Cada subpasta de '$mods' e um mod. Dentro dela use a estrutura do jogo:"
Write-Host "  ~mods\Meu Mod\menus\pause_pc.xmc"
Write-Host "  ~mods\HD Textures\characters\human.hoe"
Write-Host "Varios mods com o mesmo arquivo: vence o ultimo em ordem alfabetica."
Write-Host "O log fica em:  ~mods\modloader.log"
