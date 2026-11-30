# Localiza a pasta do Obscure 2 nas Steam Libraries (Windows).
#
# Uso:
#   . "$PSScriptRoot\detect-game.ps1"
#   $game = Find-Obscure2      # $null se nao encontrar
#
# Le o caminho do Steam no registro, as bibliotecas extras do
# libraryfolders.vdf e confere se existe Obscure2.exe em cada uma.
function Find-Obscure2 {
    [CmdletBinding()]
    param()

    # Devolve o caminho com as maiusculas/minusculas reais do disco (o registro
    # do Steam costuma gravar tudo em minusculas).
    function Resolve-PathCase([string]$path) {
        $full = [System.IO.Path]::GetFullPath($path)
        $root = [System.IO.Path]::GetPathRoot($full)
        $current = $root
        foreach ($part in $full.Substring($root.Length).Split('\')) {
            if (-not $part) { continue }
            $dir = Get-ChildItem -LiteralPath $current -Directory -ErrorAction SilentlyContinue |
                Where-Object { $_.Name -ieq $part } |
                Select-Object -First 1
            if (-not $dir) { return $full }
            $current = Join-Path $current $dir.Name
        }
        return $current
    }

    $roots = New-Object System.Collections.Generic.List[string]

    foreach ($key in @(
            'HKCU:\Software\Valve\Steam',
            'HKLM:\SOFTWARE\WOW6432Node\Valve\Steam',
            'HKLM:\SOFTWARE\Valve\Steam')) {
        try {
            $item = Get-ItemProperty -Path $key -ErrorAction Stop
            foreach ($prop in @('SteamPath', 'InstallPath')) {
                $value = $item.$prop
                if ($value) { $roots.Add(($value -replace '/', '\')) }
            }
        } catch { }
    }

    foreach ($guess in @(
            (Join-Path $env:ProgramFiles 'Steam'),
            (Join-Path ${env:ProgramFiles(x86)} 'Steam'))) {
        if ($guess) { $roots.Add($guess) }
    }

    $seen = @{}
    $libraries = New-Object System.Collections.Generic.List[string]

    foreach ($rootPath in $roots) {
        if (-not $rootPath) { continue }
        $rootPath = $rootPath.TrimEnd('\')
        $key = $rootPath.ToLower()
        if ($seen.ContainsKey($key)) { continue }
        $seen[$key] = $true

        if (Test-Path (Join-Path $rootPath 'steamapps')) { $libraries.Add((Resolve-PathCase $rootPath)) }

        $vdf = Join-Path $rootPath 'steamapps\libraryfolders.vdf'
        if (-not (Test-Path $vdf)) { continue }
        foreach ($line in (Get-Content $vdf -ErrorAction SilentlyContinue)) {
            if ($line -match '"path"\s+"([^"]+)"') {
                $lib = $matches[1] -replace '\\\\', '\'
                $libKey = $lib.ToLower()
                if (-not $seen.ContainsKey($libKey) -and (Test-Path (Join-Path $lib 'steamapps'))) {
                    $seen[$libKey] = $true
                    $libraries.Add((Resolve-PathCase $lib))
                }
            }
        }
    }

    foreach ($lib in $libraries) {
        $common = Join-Path $lib 'steamapps\common'
        if (-not (Test-Path $common)) { continue }
        $dir = Get-ChildItem -Path $common -Directory -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -ieq 'Obscure2' } |
            Select-Object -First 1
        if (-not $dir) { continue }
        foreach ($exe in @('Obscure2.exe', 'obscure2.exe')) {
            if (Test-Path (Join-Path $dir.FullName $exe)) { return $dir.FullName }
        }
    }

    return $null
}
