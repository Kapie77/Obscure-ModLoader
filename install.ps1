<#
.SYNOPSIS
    Installs the Obscure 1 / Obscure 2 / Final Exam Mod Loader.

.DESCRIPTION
    The game folder is detected automatically (Steam libraries, GOG Galaxy,
    "App Paths", uninstall records and common folders) when -GamePath is not
    given (Obscure 2 first, then Obscure 1, then Final Exam).
    If the source code is present (Cargo.toml) and cargo is installed, it builds
    and installs the fresh DLL. Otherwise it uses the prebuilt dist\dinput8.dll
    (the release ZIP case, no Rust needed).
    For the Direct3D 8 retail build of Obscure 1 the optional d3d8to9 wrapper
    (dist\d3d8.dll) is installed as well; use -NoWrapper to skip it.

.EXAMPLE
    .\install.ps1
    .\install.ps1 -GamePath "D:\Steam\steamapps\common\Obscure2"
    .\install.ps1 -GamePath "D:\Steam\steamapps\common\Obscure"
    .\install.ps1 -GamePath "D:\Steam\steamapps\common\Final Exam"
    .\install.ps1 -SkipBuild
#>
param(
    [string]$GamePath = "",
    [switch]$SkipBuild,
    [switch]$NoWrapper
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$isXp = [Environment]::OSVersion.Version.Major -lt 6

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
    $informed = $GamePath
    $found = $null
    if (Get-Command Find-Obscure2 -ErrorAction SilentlyContinue) { $found = Find-Obscure2 }
    if (-not $found -and (Get-Command Find-Obscure1 -ErrorAction SilentlyContinue)) { $found = Find-Obscure1 }
    if (-not $found -and (Get-Command Find-FinalExam -ErrorAction SilentlyContinue)) { $found = Find-FinalExam }
    if ($found) {
        if ($informed) {
            Write-Host "==> '$informed' is not valid; using $found" -ForegroundColor Yellow
        } else {
            Write-Host "==> game found at $found" -ForegroundColor Cyan
        }
        $GamePath = $found
    } else {
        $GamePath = "C:\Program Files (x86)\Steam\steamapps\common\Obscure2"
        if (-not (Test-GameDir $GamePath)) {
            throw "Obscure.exe / Obscure2.exe / final_exam.exe was not found. Use -GamePath to point to the right folder, or run ObscureModLoader.exe (graphical installer)."
        }
    }
}

$gameLabel = Get-GameLabel $GamePath

$built = Join-Path $root "target\i686-pc-windows-msvc\release\dinput8.dll"
$dist  = Join-Path $root "dist\dinput8.dll"
if ($isXp) {
    # The normal build imports Vista+ APIs.  Windows XP needs the static-CRT
    # build whose kernel32 imports go through xpcompat.dll instead.
    $dist = Join-Path $root "dist\dinput8_xp.dll"
}

$build = (-not $SkipBuild) -and (-not $isXp)
if ($isXp) {
    Write-Host "==> Windows XP: using the prebuilt XP-compatible DLL." -ForegroundColor Cyan
}
if ($build -and -not (Test-Path (Join-Path $root "Cargo.toml"))) {
    Write-Host "==> source code not found (Cargo.toml); using the prebuilt DLL." -ForegroundColor Yellow
    $build = $false
}
if ($build -and -not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host "==> cargo not found; using the prebuilt DLL." -ForegroundColor Yellow
    $build = $false
}

if ($build) {
    Write-Host "==> Building..." -ForegroundColor Cyan
    # rustup/cargo write progress to stderr; with ErrorActionPreference=Stop
    # that would become an exception. Redirect everything through cmd.
    if (Get-Command rustup -ErrorAction SilentlyContinue) {
        & cmd.exe /c "rustup target add i686-pc-windows-msvc >nul 2>&1" | Out-Null
    }
    $buildLog = Join-Path ([System.IO.Path]::GetTempPath()) "obscure-modloader-build.log"
    Push-Location $root
    try {
        & cmd.exe /c "cargo build --release --target i686-pc-windows-msvc > `"$buildLog`" 2>&1"
        $code = $LASTEXITCODE
    } finally {
        Pop-Location
    }
    if ($code -ne 0) {
        Write-Host "==> cargo build failed (code $code). Last lines:" -ForegroundColor Yellow
        Get-Content $buildLog -Tail 15 -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "    $_" }
        if (Test-Path $dist) {
            Write-Host "==> using the prebuilt dist\dinput8.dll" -ForegroundColor Yellow
        } else {
            throw "cargo build failed (code $code) and dist\dinput8.dll does not exist."
        }
    }
}

if ($isXp) {
    $dll = $dist
} else {
    $dll = $built
    if (-not (Test-Path $dll)) { $dll = $dist }
}
if (-not (Test-Path $dll)) {
    throw "dinput8.dll was not found. Build it with cargo or put the prebuilt DLL in $dist."
}

foreach ($proc in @("Obscure", "Obscure2", "final_exam")) {
    if (Get-Process $proc -ErrorAction SilentlyContinue) {
        throw "Close $gameLabel before installing."
    }
}

$target = Join-Path $GamePath "dinput8.dll"
if (Test-Path $target) {
    Write-Host "==> Backing up the existing dinput8.dll..." -ForegroundColor Yellow
    Copy-Item $target "$target.bak" -Force
}

Write-Host "==> Installing into $GamePath ($gameLabel)" -ForegroundColor Cyan
Copy-Item $dll $target -Force

$xpShim = Join-Path $GamePath "xpcompat.dll"
if ($isXp) {
    $shim = Join-Path $root "dist\xpcompat.dll"
    if (-not (Test-Path $shim)) {
        throw "xpcompat.dll was not found in dist. It is required by the XP-compatible dinput8.dll."
    }
    Copy-Item $shim $xpShim -Force
}

# Optional d3d8to9 wrapper for the Direct3D 8 retail build of Obscure 1.
# Skipped on Windows XP (the SafeDisc Chinese build keeps its native path) and
# not used by the Linux/Proton installers.
function Test-ImportsDll([string]$exe, [string]$dll) {
    if (-not $exe -or -not (Test-Path $exe)) { return $false }
    $bytes = [System.IO.File]::ReadAllBytes($exe)
    $needle = [System.Text.Encoding]::ASCII.GetBytes($dll)
    $last = $bytes.Length - $needle.Length
    for ($i = 0; $i -le $last; $i++) {
        $j = 0
        while ($j -lt $needle.Length -and $bytes[$i + $j] -eq $needle[$j]) { $j++ }
        if ($j -eq $needle.Length) { return $true }
    }
    return $false
}

$exe = $null
foreach ($name in @("Obscure.exe", "obscure.exe")) {
    $candidate = Join-Path $GamePath $name
    if (Test-Path $candidate) { $exe = $candidate; break }
}
$wrapperSrc = Join-Path $root "dist\d3d8.dll"
if ($gameLabel -eq "Obscure 1" -and -not $isXp -and $exe -and (Test-ImportsDll $exe "d3d8.dll")) {
    if ($NoWrapper) {
        Write-Host "==> D3D9 wrapper skipped (-NoWrapper)." -ForegroundColor Yellow
    } elseif (-not (Test-Path $wrapperSrc)) {
        Write-Host "==> d3d8.dll (d3d8to9) not found in dist; skipping the wrapper." -ForegroundColor Yellow
    } else {
        $wrapDst = Join-Path $GamePath "d3d8.dll"
        $wrapBak = "$wrapDst.modloader-bak"
        if ((Test-Path $wrapDst) -and -not (Test-Path $wrapBak)) {
            $same = $false
            try { $same = (Get-FileHash $wrapDst).Hash -eq (Get-FileHash $wrapperSrc).Hash } catch { }
            if (-not $same) {
                Write-Host "==> Backing up the existing d3d8.dll..." -ForegroundColor Yellow
                Copy-Item $wrapDst $wrapBak -Force
            }
        }
        Copy-Item $wrapperSrc $wrapDst -Force
        "d3d8to9 1.9.2 (crosire) - BSD 2-Clause`r`nhttps://github.com/crosire/d3d8to9`r`n" |
            Set-Content -Encoding ASCII "$wrapDst.modloader"
        Write-Host "==> D3D8 -> D3D9 wrapper installed (d3d8to9, fixes retail stutter)." -ForegroundColor Cyan
    }
}

$mods = Join-Path $GamePath "~mods"
New-Item -ItemType Directory -Force -Path $mods | Out-Null
# Installs under Program Files inherit a read-only ACL: the loader's log then
# goes to VirtualStore and adding a mod needs elevation. Grant Users write
# access to the mods folder so the normal workflow works.
try {
    $acl = Get-Acl $mods
    $users = New-Object System.Security.Principal.SecurityIdentifier("S-1-5-32-545")
    $rule = New-Object System.Security.AccessControl.FileSystemAccessRule(
        $users, "Modify", "ContainerInherit,ObjectInherit", "None", "Allow")
    $acl.AddAccessRule($rule)
    Set-Acl -Path $mods -AclObject $acl
    Write-Host "==> Users can now add mods and write the log in '$mods'." -ForegroundColor Cyan
} catch {
    Write-Host "==> Could not change ~mods permissions: $($_.Exception.Message)" -ForegroundColor Yellow
}
$ini = Join-Path $mods "modloader.ini"
if (-not (Test-Path $ini)) {
    @"
; Obscure Mod Loader
enabled  = 1
log      = 1
trace    = 0
videos   = 1
textures = 1
"@ | Set-Content -Encoding ASCII $ini
}

$hash = if (Get-Command Get-FileHash -ErrorAction SilentlyContinue) {
    (Get-FileHash $target -Algorithm SHA256).Hash
} else {
    "(SHA-256 unavailable on Windows PowerShell 2.0)"
}

Write-Host ""
Write-Host "Installed." -ForegroundColor Green
Write-Host "  Game: $gameLabel"
Write-Host "  DLL : $target"
if ($isXp) { Write-Host "  Shim: $xpShim" }
Write-Host "  SHA : $hash"
Write-Host "  Mods: $mods"
Write-Host ""
Write-Host "Each subfolder of '$mods' is a mod. Keep the game layout inside it."
if ($gameLabel -eq "Obscure 1") {
    Write-Host "  ~mods\My Mod\_common\gdatas.ini"
    Write-Host "  ~mods\My Mod\_levels\a\a000\a000_npc\bark01.png"
    Write-Host "  ~mods\My Mod\_videopc\cin01.bik"
} elseif ($gameLabel -eq "Final Exam") {
    Write-Host "  ~mods\My Mod\common\fonts\carton_six.ttf"
    Write-Host "  ~mods\My Mod\common\ui\textures_hd\arrow.png  (overrides arrow.hvt)"
    Write-Host "  ~mods\My Mod\common\videos\dash.ogv"
} else {
    Write-Host "  ~mods\My Mod\menus\pause_pc.xmc"
    Write-Host "  ~mods\HD Textures\characters\human.hoe"
}
Write-Host "If two mods provide the same file, the last one alphabetically wins."
Write-Host "The log is written to:  ~mods\modloader.log"
