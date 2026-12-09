<#
.SYNOPSIS
    Builds the release ZIP for the mod loader (Windows + Linux).

.DESCRIPTION
    The ZIP contains everything needed to install without compiling:

        ObscureModLoader.exe          Windows GUI installer
        README.md  README.pt.md  docs/gui.png
        install.ps1  uninstall.ps1    Windows command line
        install.sh  uninstall.sh      Linux command line
        install-gui.sh                 Linux GUI (zenity/kdialog)
        dist/dinput8.dll              Windows Vista/7/8/10/11 build
        dist/dinput8_xp.dll           Windows XP build (SafeDisc retail)
        dist/xpcompat.dll             XP shim required by dinput8_xp.dll
        dist/d3d8.dll                 d3d8to9 wrapper (Obscure 1 retail, optional)
        dist/d3d8to9-LICENSE.txt      BSD 2-Clause license of d3d8to9
        gui/icon.png
        tools/detect-game.ps1
        tools/detect-game.sh
        tools/hvp.py
        tools/hvp1.py
        tools/hvpfe.py

    Paths use "/" (works with the Linux unzip) and .sh files are marked as
    executable (0100755).

.EXAMPLE
    .\tools\make_release.ps1
    .\tools\make_release.ps1 -Version 1.4.1 -OutDir C:\Users\User\Downloads
#>
param(
    [string]$Version = "1.4.4",
    [string]$OutDir = (Split-Path -Parent $PSScriptRoot)
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

$files = @(
    "README.md",
    "README.pt.md",
    "dist/ObscureModLoader.exe",
    "install.ps1",
    "uninstall.ps1",
    "install.sh",
    "uninstall.sh",
    "install-gui.sh",
    "dist/dinput8.dll",
    "dist/dinput8_xp.dll",
    "dist/xpcompat.dll",
    "dist/d3d8.dll",
    "dist/d3d8to9-LICENSE.txt",
    "gui/icon.png",
    "docs/gui.png",
    "tools/detect-game.ps1",
    "tools/detect-game.sh",
    "tools/hvp.py",
    "tools/hvp1.py",
    "tools/hvpfe.py"
)

# Source path -> name inside the ZIP (the EXE goes to the root).
$renames = @{
    "dist/ObscureModLoader.exe" = "ObscureModLoader.exe"
}

foreach ($rel in $files) {
    $path = Join-Path $root ($rel -replace '/', '\')
    if (-not (Test-Path $path)) {
        throw "missing file: $rel (run tools\build-gui.ps1 and check dist\dinput8.dll, dist\dinput8_xp.dll and dist\xpcompat.dll)"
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
        $entryName = if ($renames.ContainsKey($rel)) { $renames[$rel] } else { $rel }
        $entry = $archive.CreateEntry($entryName, [System.IO.Compression.CompressionLevel]::Optimal)
        if ($entryName.EndsWith(".sh")) {
            # 0100755 -> executable after unzip on Linux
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
