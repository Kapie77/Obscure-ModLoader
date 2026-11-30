<#
.SYNOPSIS
    Interface grafica para instalar/desinstalar o mod loader do Obscure 2.

.DESCRIPTION
    Abra com duplo clique em Install.cmd, ou:

        powershell -NoProfile -ExecutionPolicy Bypass -File .\install-gui.ps1

    A pasta do jogo e detectada sozinha (Steam); se nao for encontrada, use
    "Procurar" ou arraste a pasta do jogo para a janela.

    Parametros extras (usados pelos testes, nao precisam de documentacao):
      -Screenshot <arquivo>  salva um print da janela e fecha
      -AutoInstall           instala na pasta informada e fecha
      -AutoUninstall         desinstala da pasta informada e fecha
#>
param(
    [string]$GamePath = "",
    [string]$Screenshot = "",
    [switch]$AutoInstall,
    [switch]$AutoUninstall
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $root "tools\detect-game.ps1")

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing

if (-not ("Win32Gui" -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class Win32Gui
{
    [DllImport("user32.dll")] public static extern bool ReleaseCapture();
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr hWnd, int msg, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
"@
}

[Win32Gui]::SetProcessDPIAware() | Out-Null
[System.Windows.Forms.Application]::EnableVisualStyles()

$g0 = [System.Drawing.Graphics]::FromHwnd([IntPtr]::Zero)
$script:scale = $g0.DpiX / 96.0
$g0.Dispose()

function S([double]$v) { [int][math]::Round($v * $script:scale) }

# ---------------------------------------------------------------------------
# Cores e fontes
# ---------------------------------------------------------------------------
$script:version = "v1.0.0"
$colBg        = [System.Drawing.Color]::FromArgb(255, 8, 9, 11)
$colText      = [System.Drawing.Color]::FromArgb(255, 236, 236, 238)
$colMuted     = [System.Drawing.Color]::FromArgb(255, 146, 150, 154)
$colDim       = [System.Drawing.Color]::FromArgb(255, 104, 108, 112)
$colAccent    = [System.Drawing.Color]::FromArgb(255, 168, 30, 34)
$colAccent2   = [System.Drawing.Color]::FromArgb(255, 198, 48, 46)
$colAccentDk  = [System.Drawing.Color]::FromArgb(255, 128, 22, 26)
$colGold      = [System.Drawing.Color]::FromArgb(255, 198, 164, 104)
$colOk        = [System.Drawing.Color]::FromArgb(255, 122, 200, 140)
$colErr       = [System.Drawing.Color]::FromArgb(255, 222, 96, 92)
$colField     = [System.Drawing.Color]::FromArgb(255, 13, 15, 17)
$colBorder    = [System.Drawing.Color]::FromArgb(255, 38, 42, 46)
$colGhost     = [System.Drawing.Color]::FromArgb(255, 22, 24, 27)
$colGhostHov  = [System.Drawing.Color]::FromArgb(255, 34, 37, 41)
$colLogBg     = [System.Drawing.Color]::FromArgb(255, 7, 8, 10)

function New-Font([string]$family, [double]$px, [string]$style = "Regular") {
    $fs = [System.Drawing.FontStyle]::$style
    return New-Object System.Drawing.Font($family, (S $px), $fs, [System.Drawing.GraphicsUnit]::Pixel)
}

# Fonte do titulo: gui\font.ttf (opcional) -> Palatino/Georgia/Segoe
$script:privateFonts = New-Object System.Drawing.Text.PrivateFontCollection
$script:titleFamily = $null
$customTtf = Join-Path $root "gui\font.ttf"
if (Test-Path $customTtf) {
    try {
        $script:privateFonts.AddFontFile($customTtf)
        $script:titleFamily = $script:privateFonts.Families[0]
    } catch { }
}
if (-not $script:titleFamily) {
    foreach ($name in @("Palatino Linotype", "Georgia", "Segoe UI")) {
        try {
            $script:titleFamily = New-Object System.Drawing.FontFamily($name)
            break
        } catch { }
    }
}
$script:titleFamilyName = $script:titleFamily.Name

$fontTitle    = New-Object System.Drawing.Font($script:titleFamily, (S 46), [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$fontSubtitle = New-Font "Segoe UI" 13 "Bold"
$fontTag      = New-Font "Segoe UI" 12
$fontLabel    = New-Font "Segoe UI" 10 "Bold"
$fontStatus   = New-Font "Segoe UI" 12
$fontButton   = New-Font "Segoe UI" 14 "Bold"
$fontField    = New-Font "Segoe UI" 14
$fontSmall    = New-Font "Segoe UI" 12
$fontLog      = New-Font "Consolas" 12
$fontVersion  = New-Font "Segoe UI" 10

# ---------------------------------------------------------------------------
# Fundo
# ---------------------------------------------------------------------------
$script:bg = $null
$bgFile = $null
foreach ($name in @("gui\background-custom.jpg", "gui\background-custom.png", "gui\background.jpg", "gui\background.png")) {
    $candidate = Join-Path $root $name
    if (Test-Path $candidate) { $bgFile = $candidate; break }
}
if ($bgFile) {
    try {
        $raw = [System.Drawing.Image]::FromFile($bgFile)
        $script:bg = New-Object System.Drawing.Bitmap($raw)
        $raw.Dispose()
    } catch { $script:bg = $null }
}

function Draw-Cover($g, $img, $size) {
    $iw = $img.Width
    $ih = $img.Height
    $sc = [math]::Max($size.Width / $iw, $size.Height / $ih)
    $dw = [int]($iw * $sc)
    $dh = [int]($ih * $sc)
    $dx = [int](($size.Width - $dw) / 2)
    $dy = [int](($size.Height - $dh) / 2)
    $g.DrawImage($img, $dx, $dy, $dw, $dh)
}

function Draw-Spaced($g, [string]$text, $font, $brush, [double]$x, [double]$y, [double]$spacing) {
    $fmt = [System.Drawing.StringFormat]::GenericTypographic
    $fmt.FormatFlags = [System.Drawing.StringFormatFlags]::NoWrap -bor [System.Drawing.StringFormatFlags]::MeasureTrailingSpaces
    $cx = $x
    foreach ($ch in $text.ToCharArray()) {
        $piece = [string]$ch
        $g.DrawString($piece, $font, $brush, [float]$cx, [float]$y, $fmt)
        $cx += $g.MeasureString($piece, $font, (New-Object System.Drawing.PointF(0, 0)), $fmt).Width + $spacing
    }
    return $cx
}

# ---------------------------------------------------------------------------
# Janela
# ---------------------------------------------------------------------------
$form = New-Object System.Windows.Forms.Form
$form.Text = "Obscure 2 Mod Loader"
$form.FormBorderStyle = [System.Windows.Forms.FormBorderStyle]::None
$form.StartPosition = [System.Windows.Forms.FormStartPosition]::CenterScreen
$form.ClientSize = New-Object System.Drawing.Size((S 900), (S 566))
$form.BackColor = $colBg
$form.KeyPreview = $true
$form.AllowDrop = $true
$form.ShowInTaskbar = $true

$script:statusText = ""
$script:statusColor = $colMuted
$script:logText = "Arraste a pasta do jogo para a janela ou clique em Procurar."

$btnCloseZone = New-Object System.Drawing.Rectangle((S 852), (S 14), (S 30), (S 30))
$linkZone = New-Object System.Drawing.Rectangle((S 56), (S 520), (S 330), (S 24))
$script:zones = @(
    @{ Name = "close"; Rect = $btnCloseZone; Hover = $false },
    @{ Name = "link"; Rect = $linkZone; Hover = $false }
)

$form.Add_Paint({
    $g = $args[1].Graphics
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit

    $cs = $form.ClientSize
    if ($script:bg) { Draw-Cover $g $script:bg $cs } else { $g.Clear($colBg) }

    # Escurece a esquerda (texto) e a base (log)
    $full = New-Object System.Drawing.Rectangle(0, 0, $cs.Width, $cs.Height)
    $overlay = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $full,
        [System.Drawing.Color]::FromArgb(255, 6, 7, 9),
        [System.Drawing.Color]::FromArgb(255, 6, 7, 9),
        0.0)
    $blend = New-Object System.Drawing.Drawing2D.ColorBlend(3)
    $blend.Colors = @(
        [System.Drawing.Color]::FromArgb(247, 6, 7, 9),
        [System.Drawing.Color]::FromArgb(214, 6, 7, 9),
        [System.Drawing.Color]::FromArgb(96, 6, 7, 9))
    $blend.Positions = @(0.0, 0.58, 1.0)
    $overlay.InterpolationColors = $blend
    $g.FillRectangle($overlay, $full)
    $overlay.Dispose()

    $bottomRect = New-Object System.Drawing.Rectangle(0, [int]($cs.Height * 0.55), $cs.Width, [int]($cs.Height * 0.45))
    $bottom = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $bottomRect,
        [System.Drawing.Color]::FromArgb(0, 4, 5, 7),
        [System.Drawing.Color]::FromArgb(232, 4, 5, 7),
        90.0)
    $g.FillRectangle($bottom, $bottomRect)
    $bottom.Dispose()

    # Moldura
    $penFrame = New-Object System.Drawing.Pen($colBorder, 1)
    $g.DrawRectangle($penFrame, 0, 0, $cs.Width - 1, $cs.Height - 1)
    $penFrame.Dispose()

    # Barra vermelha + titulo
    $bar = New-Object System.Drawing.SolidBrush($colAccent)
    $g.FillRectangle($bar, (S 36), (S 44), (S 4), (S 92))
    $bar.Dispose()

    $white = New-Object System.Drawing.SolidBrush($colText)
    Draw-Spaced $g "OBSCURE 2" $fontTitle $white (S 56) (S 38) (S 7) | Out-Null
    $white.Dispose()

    $gold = New-Object System.Drawing.SolidBrush($colGold)
    Draw-Spaced $g "MOD LOADER" $fontSubtitle $gold (S 58) (S 102) (S 5) | Out-Null
    $gold.Dispose()

    $muted = New-Object System.Drawing.SolidBrush($colMuted)
    $g.DrawString("carrega mods sem recompactar os .hvp", $fontTag, $muted, [float](S 58), [float](S 128))
    $muted.Dispose()

    # Rotulo do caminho
    $dim = New-Object System.Drawing.SolidBrush($colDim)
    Draw-Spaced $g "PASTA DO JOGO" $fontLabel $dim (S 58) (S 216) (S 2) | Out-Null
    $dim.Dispose()

    # Status
    $statusBrush = New-Object System.Drawing.SolidBrush($script:statusColor)
    $g.DrawString($script:statusText, $fontStatus, $statusBrush, [float](S 58), [float](S 292))
    $statusBrush.Dispose()

    # Fechar
    $closeHover = $script:zones[0].Hover
    if ($closeHover) {
        $hb = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 120, 24, 26))
        $g.FillRectangle($hb, $btnCloseZone)
        $hb.Dispose()
    }
    $cp = New-Object System.Drawing.Pen($(if ($closeHover) { [System.Drawing.Color]::White } else { $colDim }), 1.7)
    $x0 = $btnCloseZone.X + (S 9)
    $y0 = $btnCloseZone.Y + (S 9)
    $x1 = $btnCloseZone.Right - (S 9)
    $y1 = $btnCloseZone.Bottom - (S 9)
    $g.DrawLine($cp, $x0, $y0, $x1, $y1)
    $g.DrawLine($cp, $x1, $y0, $x0, $y1)
    $cp.Dispose()

    # Rodape
    $linkHover = $script:zones[1].Hover
    $linkColor = if ($linkHover) { $colText } else { $colDim }
    $lb = New-Object System.Drawing.SolidBrush($linkColor)
    $g.DrawString("github.com/Kapie77/Obscure-ModLoader", $fontVersion, $lb, [float](S 56), [float](S 524))
    $lb.Dispose()
    $vb = New-Object System.Drawing.SolidBrush($colDim)
    $vw = $g.MeasureString($script:version, $fontVersion).Width
    $g.DrawString($script:version, $fontVersion, $vb, [float]($cs.Width - (S 40) - $vw), [float](S 524))
    $vb.Dispose()
})

# ---------------------------------------------------------------------------
# Controles
# ---------------------------------------------------------------------------
$pathPanel = New-Object System.Windows.Forms.Panel
$pathPanel.SetBounds((S 58), (S 238), (S 620), (S 40))
$pathPanel.BackColor = $colField
$pathPanel.Add_Paint({
    $p = New-Object System.Drawing.Pen($colBorder, 1)
    $args[1].Graphics.DrawRectangle($p, 0, 0, $pathPanel.Width - 1, $pathPanel.Height - 1)
    $p.Dispose()
})

$txtPath = New-Object System.Windows.Forms.TextBox
$txtPath.BorderStyle = [System.Windows.Forms.BorderStyle]::None
$txtPath.BackColor = $colField
$txtPath.ForeColor = $colText
$txtPath.Font = $fontField
$txtPath.AutoSize = $false
$txtPath.SetBounds((S 12), (S 9), (S 596), (S 22))
$pathPanel.Controls.Add($txtPath)

function New-Button([string]$text, [int]$x, [int]$y, [int]$w, [int]$h, [bool]$accent) {
    $b = New-Object System.Windows.Forms.Button
    $b.Text = $text
    $b.SetBounds($x, $y, $w, $h)
    $b.FlatStyle = [System.Windows.Forms.FlatStyle]::Flat
    $b.Font = $fontButton
    $b.Cursor = [System.Windows.Forms.Cursors]::Hand
    $b.UseVisualStyleBackColor = $false
    if ($accent) {
        $b.BackColor = $colAccent
        $b.ForeColor = [System.Drawing.Color]::White
        $b.FlatAppearance.BorderSize = 0
        $b.FlatAppearance.MouseOverBackColor = $colAccent2
        $b.FlatAppearance.MouseDownBackColor = $colAccentDk
    } else {
        $b.BackColor = $colGhost
        $b.ForeColor = $colText
        $b.FlatAppearance.BorderSize = 1
        $b.FlatAppearance.BorderColor = $colBorder
        $b.FlatAppearance.MouseOverBackColor = $colGhostHov
        $b.FlatAppearance.MouseDownBackColor = $colGhostHov
    }
    return $b
}

$btnBrowse = New-Button "Procurar..." (S 686) (S 238) (S 112) (S 40) $false
$btnBrowse.Font = New-Font "Segoe UI" 12
$btnInstall = New-Button "INSTALAR" (S 58) (S 330) (S 190) (S 48) $true
$btnUninstall = New-Button "Desinstalar" (S 256) (S 330) (S 168) (S 48) $false
$btnMods = New-Button "Abrir ~mods" (S 432) (S 330) (S 160) (S 48) $false
$btnMods.Font = New-Font "Segoe UI" 13 "Bold"

$chkRemove = New-Object System.Windows.Forms.CheckBox
$chkRemove.Text = "apagar tambem a pasta ~mods (todos os mods)"
$chkRemove.SetBounds((S 58), (S 392), (S 420), (S 22))
$chkRemove.FlatStyle = [System.Windows.Forms.FlatStyle]::Flat
$chkRemove.BackColor = $colBg
$chkRemove.ForeColor = $colMuted
$chkRemove.Font = New-Font "Segoe UI" 12
$chkRemove.Cursor = [System.Windows.Forms.Cursors]::Hand

$logPanel = New-Object System.Windows.Forms.Panel
$logPanel.SetBounds((S 58), (S 426), (S 784), (S 84))
$logPanel.BackColor = $colLogBg
$logPanel.Add_Paint({
    $p = New-Object System.Drawing.Pen($colBorder, 1)
    $args[1].Graphics.DrawRectangle($p, 0, 0, $logPanel.Width - 1, $logPanel.Height - 1)
    $p.Dispose()
})

$txtLog = New-Object System.Windows.Forms.TextBox
$txtLog.Multiline = $true
$txtLog.ReadOnly = $true
$txtLog.WordWrap = $true
$txtLog.BorderStyle = [System.Windows.Forms.BorderStyle]::None
$txtLog.BackColor = $colLogBg
$txtLog.ForeColor = [System.Drawing.Color]::FromArgb(255, 132, 158, 148)
$txtLog.Font = $fontLog
$txtLog.ScrollBars = [System.Windows.Forms.ScrollBars]::None
$txtLog.SetBounds((S 9), (S 7), (S 766), (S 68))
$txtLog.Text = $script:logText
$logPanel.Controls.Add($txtLog)

$form.Controls.AddRange(@($pathPanel, $btnBrowse, $btnInstall, $btnUninstall, $btnMods, $chkRemove, $logPanel))

# ---------------------------------------------------------------------------
# Estado e acoes
# ---------------------------------------------------------------------------
function Get-GameExe([string]$dir) {
    if (-not $dir) { return $null }
    foreach ($name in @("Obscure2.exe", "obscure2.exe")) {
        $p = Join-Path $dir $name
        if (Test-Path $p) { return $p }
    }
    return $null
}

function Set-Log([string]$text) {
    # O log nao tem barra de rolagem (a do Windows e clara e quebra o tema),
    # entao mostra apenas o final, que e onde esta o resultado.
    $lines = @($text -split "`r?`n" | Where-Object { $_.Trim() -ne "" })
    if ($lines.Count -gt 6) { $lines = $lines[($lines.Count - 6)..($lines.Count - 1)] }
    $script:logText = ($lines -join "`r`n")
    $txtLog.Text = $script:logText
    $txtLog.SelectionStart = 0
    $txtLog.SelectionLength = 0
}

function Update-State {
    $path = $txtPath.Text.Trim()
    $exe = Get-GameExe $path
    $installed = $false
    if ($exe) { $installed = Test-Path (Join-Path $path "dinput8.dll") }

    if (-not $path) {
        $script:statusText = "Escolha a pasta do Obscure 2."
        $script:statusColor = $colMuted
    } elseif (-not $exe) {
        $script:statusText = "X Obscure2.exe nao encontrado nessa pasta."
        $script:statusColor = $colErr
    } elseif ($installed) {
        $script:statusText = "OK Mod loader instalado (dinput8.dll presente)."
        $script:statusColor = $colOk
    } else {
        $script:statusText = "OK Pasta valida, pronto para instalar."
        $script:statusColor = $colGold
    }

    $btnInstall.Enabled = [bool]$exe
    $btnUninstall.Enabled = [bool]($exe -and $installed)
    $btnMods.Enabled = [bool]$exe
    $chkRemove.Enabled = [bool]($exe -and $installed)
    $form.Invalidate()
}

function Invoke-SubScript([string]$scriptName, [string[]]$extra) {
    $ps = Join-Path $env:SystemRoot "System32\WindowsPowerShell\v1.0\powershell.exe"
    $list = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", (Join-Path $root $scriptName), "-GamePath", $txtPath.Text.Trim()) + $extra
    $argLine = ($list | ForEach-Object { '"' + ($_ -replace '"', '\"') + '"' }) -join " "

    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $ps
    $psi.Arguments = $argLine
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true

    $proc = [System.Diagnostics.Process]::Start($psi)
    # Espera sem congelar a janela (a saida e pequena, cabe no pipe).
    while (-not $proc.HasExited) {
        [System.Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 60
    }
    $out = $proc.StandardOutput.ReadToEnd()
    $err = $proc.StandardError.ReadToEnd()

    $text = ($out + $err).Trim()
    return @{ Code = $proc.ExitCode; Text = $text }
}

function Set-Busy([bool]$busy) {
    foreach ($c in @($btnInstall, $btnUninstall, $btnMods, $btnBrowse, $chkRemove)) { $c.Enabled = -not $busy }
    $form.Cursor = if ($busy) { [System.Windows.Forms.Cursors]::WaitCursor } else { [System.Windows.Forms.Cursors]::Default }
    if ($busy) {
        $script:statusText = "Trabalhando..."
        $script:statusColor = $colGold
        $form.Invalidate()
        [System.Windows.Forms.Application]::DoEvents()
    }
}

$btnBrowse.Add_Click({
    $dialog = New-Object System.Windows.Forms.FolderBrowserDialog
    $dialog.Description = "Selecione a pasta do Obscure 2 (onde esta o Obscure2.exe)"
    $dialog.ShowNewFolderButton = $false
    if ($txtPath.Text -and (Test-Path $txtPath.Text.Trim())) { $dialog.SelectedPath = $txtPath.Text.Trim() }
    if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
        $txtPath.Text = $dialog.SelectedPath
        Update-State
    }
})

$btnInstall.Add_Click({
    try {
        Set-Busy $true
        $r = Invoke-SubScript "install.ps1" @()
        if ($form.IsDisposed) { return }
        Set-Log $r.Text
        if ($r.Code -ne 0) {
            $script:statusText = "X Falha ao instalar. Veja o log."
            $script:statusColor = $colErr
        }
    } catch {
        if (-not $form.IsDisposed) {
            Set-Log "$_"
            $script:statusText = "X Falha inesperada. Veja o log."
            $script:statusColor = $colErr
        }
    } finally {
        if (-not $form.IsDisposed) {
            Set-Busy $false
            Update-State
        }
    }
})

$btnUninstall.Add_Click({
    try {
        if ($chkRemove.Checked) {
            $answer = [System.Windows.Forms.MessageBox]::Show(
                "Isso vai apagar a pasta ~mods e TODOS os mods instalados. Continuar?",
                "Obscure 2 Mod Loader",
                [System.Windows.Forms.MessageBoxButtons]::YesNo,
                [System.Windows.Forms.MessageBoxIcon]::Warning)
            if ($answer -ne [System.Windows.Forms.DialogResult]::Yes) { return }
        }

        Set-Busy $true
        $extra = @()
        if ($chkRemove.Checked) { $extra += "-RemoveMods" }
        $r = Invoke-SubScript "uninstall.ps1" $extra
        if ($form.IsDisposed) { return }
        Set-Log $r.Text
        if ($r.Code -ne 0) {
            $script:statusText = "X Falha ao desinstalar. Veja o log."
            $script:statusColor = $colErr
        }
    } catch {
        if (-not $form.IsDisposed) {
            Set-Log "$_"
            $script:statusText = "X Falha inesperada. Veja o log."
            $script:statusColor = $colErr
        }
    } finally {
        if (-not $form.IsDisposed) {
            Set-Busy $false
            Update-State
        }
    }
})

$btnMods.Add_Click({
    $mods = Join-Path $txtPath.Text.Trim() "~mods"
    if (Test-Path $mods) {
        Start-Process explorer.exe $mods
    } else {
        Set-Log "A pasta ~mods ainda nao existe. Instale o mod loader primeiro."
    }
})

$txtPath.Add_TextChanged({ Update-State })

$form.Add_MouseMove({
    $pt = $args[1].Location
    $changed = $false
    foreach ($z in $script:zones) {
        $h = $z.Rect.Contains($pt)
        if ($h -ne $z.Hover) { $z.Hover = $h; $changed = $true }
    }
    if ($changed) { $form.Invalidate() }
    $over = @($script:zones | Where-Object { $_.Hover }).Count -gt 0
    $form.Cursor = if ($over) { [System.Windows.Forms.Cursors]::Hand } else { [System.Windows.Forms.Cursors]::Default }
})

$form.Add_MouseDown({
    $e = $args[1]
    foreach ($z in $script:zones) {
        if ($z.Rect.Contains($e.Location)) {
            if ($z.Name -eq "close") { $form.Close() }
            if ($z.Name -eq "link") { Start-Process "https://github.com/Kapie77/Obscure-ModLoader" }
            return
        }
    }
    if ($e.Button -eq [System.Windows.Forms.MouseButtons]::Left) {
        [Win32Gui]::ReleaseCapture() | Out-Null
        [Win32Gui]::SendMessage($form.Handle, 0xA1, [IntPtr]2, [IntPtr]::Zero) | Out-Null
    }
})

$form.Add_KeyDown({
    if ($args[1].KeyCode -eq [System.Windows.Forms.Keys]::Escape) { $form.Close() }
})

$form.Add_DragEnter({
    if ($args[1].Data.GetDataPresent([System.Windows.Forms.DataFormats]::FileDrop)) {
        $args[1].Effect = [System.Windows.Forms.DragDropEffects]::Copy
    }
})

$form.Add_DragDrop({
    $items = $args[1].Data.GetData([System.Windows.Forms.DataFormats]::FileDrop)
    if (-not $items) { return }
    $path = $items[0]
    if (Test-Path $path -PathType Leaf) { $path = Split-Path -Parent $path }
    if ($path) {
        $txtPath.Text = $path
        Update-State
    }
})

$form.Add_FormClosed({
    if ($script:bg) { $script:bg.Dispose() }
})

# ---------------------------------------------------------------------------
# Estado inicial
# ---------------------------------------------------------------------------
$detectedBySteam = $false
if (-not $GamePath) {
    $found = Find-Obscure2
    if ($found) {
        $GamePath = $found
        $detectedBySteam = $true
    } else {
        $GamePath = "C:\Program Files (x86)\Steam\steamapps\common\Obscure2"
    }
}
$txtPath.Text = $GamePath
$txtPath.SelectionStart = $txtPath.Text.Length
$txtPath.SelectionLength = 0
Update-State

if ($detectedBySteam) {
    Set-Log "Jogo encontrado automaticamente pela Steam:`r`n$GamePath`r`n`r`nClique em INSTALAR."
} elseif (Get-GameExe $GamePath) {
    Set-Log "Pasta informada:`r`n$GamePath`r`n`r`nClique em INSTALAR."
}

# ---------------------------------------------------------------------------
# Modos de teste (-Screenshot / -AutoInstall / -AutoUninstall)
# ---------------------------------------------------------------------------
if ($Screenshot -or $AutoInstall -or $AutoUninstall) {
    $script:timer = New-Object System.Windows.Forms.Timer
    $script:timer.Interval = 900
    $script:timer.Add_Tick({
        $script:timer.Stop()
        if ($Screenshot) {
            $b = $form.Bounds
            $bmp = New-Object System.Drawing.Bitmap($b.Width, $b.Height)
            $gb = [System.Drawing.Graphics]::FromImage($bmp)
            $gb.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
            $gb.Dispose()
            $bmp.Save($Screenshot, [System.Drawing.Imaging.ImageFormat]::Png)
            $bmp.Dispose()
            Set-Log "print salvo em $Screenshot"
        }
        if ($AutoInstall) {
            $btnInstall.PerformClick()
            $form.Close()
        }
        if ($AutoUninstall) {
            $btnUninstall.PerformClick()
            $form.Close()
        }
        if ($Screenshot -and -not $AutoInstall -and -not $AutoUninstall) {
            $form.Close()
        }
    })
    $script:timer.Start()
}

[void]$form.ShowDialog()



