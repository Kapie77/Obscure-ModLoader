<#
.SYNOPSIS
    Instala o mod loader do Obscure 2.

.DESCRIPTION
    A pasta do jogo e detectada sozinha (Steam) quando -GamePath nao e dado.
    Se o codigo-fonte estiver presente (Cargo.toml) e o cargo instalado, compila
    e instala a DLL recem-compilada. Caso contrario usa a DLL pronta em
    dist\dinput8.dll (caso do ZIP de release, que nao precisa de Rust).

.EXAMPLE
    .\install.ps1
    .\install.ps1 -GamePath "D:\Steam\steamapps\common\Obscure2"
    .\install.ps1 -SkipBuild
#>
param(
    [string]$GamePath = "",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path

$detect = Join-Path $root "tools\detect-game.ps1"
if (Test-Path $detect) { . $detect }

function Test-GameDir([string]$dir) {
    if (-not $dir) { return $false }
    foreach ($name in @("Obscure2.exe", "obscure2.exe")) {
        if (Test-Path (Join-Path $dir $name)) { return $true }
    }
    return $false
}

if (-not (Test-GameDir $GamePath)) {
    $informed = $GamePath
    $found = $null
    if (Get-Command Find-Obscure2 -ErrorAction SilentlyContinue) { $found = Find-Obscure2 }
    if ($found) {
        if ($informed) {
            Write-Host "==> '$informed' invalido; usando $found" -ForegroundColor Yellow
        } else {
            Write-Host "==> jogo encontrado em $found" -ForegroundColor Cyan
        }
        $GamePath = $found
    } else {
        $GamePath = "C:\Program Files (x86)\Steam\steamapps\common\Obscure2"
        if (-not (Test-GameDir $GamePath)) {
            throw "Obscure2.exe nao encontrado. Use -GamePath para apontar a pasta certa ou rode o Install.cmd (interface grafica)."
        }
    }
}

$built = Join-Path $root "target\i686-pc-windows-msvc\release\dinput8.dll"
$dist  = Join-Path $root "dist\dinput8.dll"

$build = -not $SkipBuild
if ($build -and -not (Test-Path (Join-Path $root "Cargo.toml"))) {
    Write-Host "==> Codigo-fonte nao encontrado (Cargo.toml); usando a DLL pronta." -ForegroundColor Yellow
    $build = $false
}
if ($build -and -not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host "==> cargo nao encontrado; usando a DLL pronta." -ForegroundColor Yellow
    $build = $false
}

if ($build) {
    Write-Host "==> Compilando..." -ForegroundColor Cyan
    # rustup/cargo escrevem progresso no stderr; com ErrorActionPreference=Stop
    # isso viraria excecao. Redireciona tudo pelo cmd e guarda o log.
    if (Get-Command rustup -ErrorAction SilentlyContinue) {
        & cmd.exe /c "rustup target add i686-pc-windows-msvc >nul 2>&1" | Out-Null
    }
    $buildLog = Join-Path ([System.IO.Path]::GetTempPath()) "obscure2-modloader-build.log"
    Push-Location $root
    try {
        & cmd.exe /c "cargo build --release --target i686-pc-windows-msvc > `"$buildLog`" 2>&1"
        $code = $LASTEXITCODE
    } finally {
        Pop-Location
    }
    if ($code -ne 0) {
        Write-Host "==> cargo build falhou (codigo $code). Ultimas linhas:" -ForegroundColor Yellow
        Get-Content $buildLog -Tail 15 -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "    $_" }
        if (Test-Path $dist) {
            Write-Host "==> usando a DLL pronta em dist\dinput8.dll" -ForegroundColor Yellow
        } else {
            throw "cargo build falhou (codigo $code) e nao existe dist\dinput8.dll."
        }
    }
}

$dll = $built
if (-not (Test-Path $dll)) { $dll = $dist }
if (-not (Test-Path $dll)) {
    throw "dinput8.dll nao encontrado. Compile com cargo ou coloque a DLL pronta em dist\dinput8.dll."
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
enabled  = 1
log      = 1
trace    = 0
videos   = 1
textures = 1
"@ | Set-Content -Encoding ASCII $ini
}

$hash = (Get-FileHash $target -Algorithm SHA256).Hash

Write-Host ""
Write-Host "Instalado!" -ForegroundColor Green
Write-Host "  DLL : $target"
Write-Host "  SHA : $hash"
Write-Host "  Mods: $mods"
Write-Host ""
Write-Host "Cada subpasta de '$mods' e um mod. Dentro dela use a estrutura do jogo:"
Write-Host "  ~mods\Meu Mod\menus\pause_pc.xmc"
Write-Host "  ~mods\HD Textures\characters\human.hoe"
Write-Host "Varios mods com o mesmo arquivo: vence o ultimo em ordem alfabetica."
Write-Host "O log fica em:  ~mods\modloader.log"
