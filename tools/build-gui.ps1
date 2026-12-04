<#
.SYNOPSIS
    Builds the Windows GUI installer (dist\ObscureModLoader.exe).

.DESCRIPTION
    Uses the C# compiler that ships with .NET Framework 4.x, so no SDK is
    needed on Windows 10/11. The background artwork is embedded in the EXE.

.EXAMPLE
    .\tools\build-gui.ps1
    .\tools\build-gui.ps1 -OutDir C:\temp\out
#>
param(
    [string]$OutDir = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

$csc = Join-Path $env:WINDIR "Microsoft.NET\Framework\v4.0.30319\csc.exe"
if (-not (Test-Path $csc)) {
    throw "csc.exe not found. Install .NET Framework 4.x or use the prebuilt EXE from the release ZIP."
}

$out = if ($OutDir) { $OutDir } else { Join-Path $root "dist" }
New-Item -ItemType Directory -Force -Path $out | Out-Null
$exe = Join-Path $out "ObscureModLoader.exe"

$source = Join-Path $root "gui\Installer.cs"
$manifest = Join-Path $root "gui\app.manifest"
$icon = Join-Path $root "gui\app.ico"
$background = Join-Path $root "gui\background.jpg"
$default = Join-Path $root "gui\default.png"
$obscure1 = Join-Path $root "gui\obscure.png"
$finalexam = Join-Path $root "gui\finalexam.png"

foreach ($f in @($source, $manifest, $icon, $background, $default, $obscure1, $finalexam)) {
    if (-not (Test-Path $f)) { throw "missing file: $f" }
}

$cscArgs = @(
    "/nologo",
    "/target:winexe",
    "/platform:anycpu",
    "/optimize+",
    "/reference:System.dll",
    "/reference:System.Core.dll",
    "/reference:System.Drawing.dll",
    "/reference:System.Windows.Forms.dll",
    "/win32icon:$icon",
    "/win32manifest:$manifest",
    "/resource:$background,Background.jpg",
    "/resource:$default,Default.png",
    "/resource:$obscure1,Obscure1.png",
    "/resource:$finalexam,FinalExam.png",
    "/out:$exe",
    $source
)

& $csc $cscArgs
if ($LASTEXITCODE -ne 0) { throw "csc failed with exit code $LASTEXITCODE" }

Write-Host "EXE : $exe"
Write-Host "Size: $((Get-Item $exe).Length) bytes"
Write-Host "SHA : $((Get-FileHash $exe -Algorithm SHA256).Hash)"
