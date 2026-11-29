<#
.SYNOPSIS
    Remove o mod loader do Obscure 2 (o dinput8.dll e, opcionalmente, a pasta ~mods).
#>
param(
    [string]$GamePath = "C:\Program Files (x86)\Steam\steamapps\common\Obscure2",
    [switch]$RemoveMods
)

$ErrorActionPreference = "Stop"

if (Get-Process Obscure2 -ErrorAction SilentlyContinue) {
    throw "Feche o Obscure2 antes de desinstalar."
}

$dll = Join-Path $GamePath "dinput8.dll"
if (Test-Path $dll) {
    Remove-Item $dll -Force
    Write-Host "Removido: $dll" -ForegroundColor Green
} else {
    Write-Host "dinput8.dll nao encontrado em $GamePath (nada a fazer)." -ForegroundColor Yellow
}

$bak = "$dll.bak"
if (Test-Path $bak) {
    Move-Item $bak $dll -Force
    Write-Host "Backup restaurado: $dll" -ForegroundColor Green
}

$mods = Join-Path $GamePath "~mods"
if ($RemoveMods -and (Test-Path $mods)) {
    Remove-Item $mods -Recurse -Force
    Write-Host "Removido: $mods" -ForegroundColor Green
} elseif (Test-Path $mods) {
    Write-Host "A pasta '$mods' foi mantida (use -RemoveMods para apagar)."
}
