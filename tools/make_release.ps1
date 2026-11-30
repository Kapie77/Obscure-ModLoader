<#
.SYNOPSIS
    Gera o ZIP de release do mod loader (Windows + Linux).

.DESCRIPTION
    O ZIP contem apenas o necessario para instalar sem compilar:

        README.md  README.pt.md  docs/gui.png
        Install.cmd  install.ps1  install-gui.ps1
        install.sh   uninstall.ps1  uninstall.sh
        dist/dinput8.dll
        gui/background.jpg
        tools/detect-game.ps1

    Os caminhos usam "/" (funciona no unzip do Linux) e os .sh sao marcados
    como executaveis (0100755).

.EXAMPLE
    .\tools\make_release.ps1
    .\tools\make_release.ps1 -Version 1.0.0 -OutDir C:\Users\User\Downloads
#>
param(
    [string]$Version = "1.0.0",
    [string]$OutDir = (Split-Path -Parent $PSScriptRoot)
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

$files = @(
    "README.md",
    "README.pt.md",
    "Install.cmd",
    "install.ps1",
    "install-gui.ps1",
    "install.sh",
    "uninstall.ps1",
    "uninstall.sh",
    "dist/dinput8.dll",
    "gui/background.jpg",
    "docs/gui.png",
    "tools/detect-game.ps1"
)

foreach ($rel in $files) {
    $path = Join-Path $root ($rel -replace '/', '\')
    if (-not (Test-Path $path)) {
        throw "arquivo ausente: $rel (rode a build e copie para dist\dinput8.dll)"
    }
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$zip = Join-Path $OutDir "Obscure-ModLoader-v$Version.zip"
Remove-Item $zip -Force -ErrorAction SilentlyContinue

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

$stream = [System.IO.File]::Open($zip, [System.IO.FileMode]::Create)
$archive = New-Object System.IO.Compression.ZipArchive(
    $stream, [System.IO.Compression.ZipArchiveMode]::Create)
try {
    foreach ($rel in $files) {
        $path = Join-Path $root ($rel -replace '/', '\')
        $entry = $archive.CreateEntry($rel, [System.IO.Compression.CompressionLevel]::Optimal)
        if ($rel.EndsWith(".sh")) {
            # 0100755 -> executavel no unzip do Linux
            $entry.ExternalAttributes = (0x81ED -shl 16)
        }
        $out = $entry.Open()
        try {
            $bytes = [System.IO.File]::ReadAllBytes($path)
            $out.Write($bytes, 0, $bytes.Length)
        } finally {
            $out.Dispose()
        }
    }
} finally {
    $archive.Dispose()
    $stream.Dispose()
}

$item = Get-Item $zip
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash
Write-Host "ZIP : $($item.FullName)"
Write-Host "Size: $($item.Length) bytes"
Write-Host "SHA : $hash"
