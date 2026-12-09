<#
.SYNOPSIS
    Removes the Obscure 1 / Obscure 2 / Final Exam Mod Loader (dinput8.dll and,
    optionally, ~mods).

.DESCRIPTION
    The game folder is detected automatically when -GamePath is not given
    (Obscure 2 first, then Obscure 1, then Final Exam).
    If the installer added the optional d3d8to9 wrapper to a Direct3D 8
    Obscure 1 build, it is removed too (a previous d3d8.dll is restored).

.EXAMPLE
    .\uninstall.ps1
    .\uninstall.ps1 -GamePath "D:\Steam\steamapps\common\Obscure2"
    .\uninstall.ps1 -GamePath "D:\Steam\steamapps\common\Obscure" -RemoveMods
    .\uninstall.ps1 -GamePath "D:\Steam\steamapps\common\Final Exam"
#>
param(
    [string]$GamePath = "",
    [switch]$RemoveMods
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path

$detect = Join-Path $root "tools\detect-game.ps1"
if (Test-Path $detect) { . $detect }

function Test-GameDir([string]$dir) {
    if (-not $dir) { return $false }
    foreach ($name in @("Obscure.exe", "obscure.exe", "Obscure2.exe", "obscure2.exe", "final_exam.exe", "Final_Exam.exe")) {
        if (Test-Path (Join-Path $dir $name)) { return $true }
    }
    return $false
}

function Get-GameLabel([string]$dir) {
    foreach ($name in @("Obscure.exe", "obscure.exe")) {
        if (Test-Path (Join-Path $dir $name)) { return "Obscure 1" }
    }
    foreach ($name in @("final_exam.exe", "Final_Exam.exe")) {
        if (Test-Path (Join-Path $dir $name)) { return "Final Exam" }
    }
    return "Obscure 2"
}

if (-not (Test-GameDir $GamePath)) {
    $found = $null
    if (Get-Command Find-Obscure2 -ErrorAction SilentlyContinue) { $found = Find-Obscure2 }
    if (-not $found -and (Get-Command Find-Obscure1 -ErrorAction SilentlyContinue)) { $found = Find-Obscure1 }
    if (-not $found -and (Get-Command Find-FinalExam -ErrorAction SilentlyContinue)) { $found = Find-FinalExam }
    if (-not $found) {
        throw "Obscure.exe / Obscure2.exe / final_exam.exe was not found. Use -GamePath to point to the right folder."
    }
    $GamePath = $found
}

$gameLabel = Get-GameLabel $GamePath

foreach ($proc in @("Obscure", "Obscure2", "final_exam")) {
    if (Get-Process $proc -ErrorAction SilentlyContinue) {
        throw "Close $gameLabel before uninstalling."
    }
}

$dll = Join-Path $GamePath "dinput8.dll"
if (Test-Path $dll) {
    Remove-Item $dll -Force
    Write-Host "Removed: $dll" -ForegroundColor Green
} else {
    Write-Host "dinput8.dll was not installed in $GamePath (nothing to remove)." -ForegroundColor Yellow
}

$bak = "$dll.bak"
if (Test-Path $bak) {
    Move-Item $bak $dll -Force
    Write-Host "Backup restored: $dll" -ForegroundColor Green
}

# Optional d3d8to9 wrapper, marked by the installer only for the
# Direct3D 8 retail build of Obscure 1.
$wrapDst = Join-Path $GamePath "d3d8.dll"
$wrapMarker = "$wrapDst.modloader"
$wrapBak = "$wrapDst.modloader-bak"
if (Test-Path $wrapMarker) {
    $wrapSrc = Join-Path $root "dist\d3d8.dll"
    $ours = $true
    if ((Test-Path $wrapDst) -and -not (Test-Path $wrapBak) -and (Test-Path $wrapSrc)) {
        try { $ours = (Get-FileHash $wrapDst).Hash -eq (Get-FileHash $wrapSrc).Hash } catch { $ours = $true }
    }
    if (Test-Path $wrapDst) {
        if ($ours) {
            Remove-Item $wrapDst -Force
            Write-Host "Removed: $wrapDst" -ForegroundColor Green
        } else {
            Write-Host "Kept:    $wrapDst (changed after install)" -ForegroundColor Yellow
        }
    }
    if ((Test-Path $wrapBak) -and -not (Test-Path $wrapDst)) {
        Move-Item $wrapBak $wrapDst -Force
        Write-Host "Backup restored: $wrapDst" -ForegroundColor Green
    }
    Remove-Item $wrapMarker -Force
} elseif (Test-Path $wrapDst) {
    Write-Host "Kept:    $wrapDst (not installed by this tool)" -ForegroundColor Yellow
}

# Windows XP support files (only present when the XP-compatible DLL was used).
$shim = Join-Path $GamePath "xpcompat.dll"
if (Test-Path $shim) {
    Remove-Item $shim -Force
    Write-Host "Removed: $shim" -ForegroundColor Green
}

$mods = Join-Path $GamePath "~mods"
if ($RemoveMods -and (Test-Path $mods)) {
    Remove-Item $mods -Recurse -Force
    Write-Host "Removed: $mods" -ForegroundColor Green
} elseif (Test-Path $mods) {
    Write-Host "Kept:    $mods (your mods are safe; use -RemoveMods to delete)"
}
