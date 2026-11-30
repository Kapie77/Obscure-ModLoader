<#
.SYNOPSIS
    Gera o fundo padrao da interface grafica (gui\background.jpg).

.DESCRIPTION
    Desenha uma cena abstrata de neblina/floresta noturna com GDI+, sem usar
    nenhuma imagem de terceiros. O resultado e deterministico (mesma seed =
    mesmo arquivo), entao pode ser regerado a qualquer momento.

    Se voce quiser usar outra imagem (por exemplo um print do jogo), salve em
    gui\background-custom.jpg: a interface prefere esse arquivo e ele esta no
    .gitignore (nao vai para o repositorio).

.EXAMPLE
    .\tools\make-background.ps1
    .\tools\make-background.ps1 -Out C:\temp\bg.jpg -Width 1920 -Height 1080
#>
param(
    [string]$Out = "",
    [int]$Width = 1280,
    [int]$Height = 720,
    [int]$Seed = 20261129,
    [int]$Quality = 88
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

if (-not $Out) {
    $Out = Join-Path (Split-Path -Parent $PSScriptRoot) "gui\background.jpg"
}

# Ruido rapido: per-pixel em PowerShell seria lento, entao o grao e gerado
# num helper C# compilado na hora.
if (-not ("Grain" -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Drawing;
using System.Drawing.Imaging;

public static class Grain
{
    public static Bitmap Make(int w, int h, int seed, int amount, int alpha)
    {
        var bmp = new Bitmap(w, h, PixelFormat.Format32bppArgb);
        var rect = new Rectangle(0, 0, w, h);
        var data = bmp.LockBits(rect, ImageLockMode.WriteOnly, PixelFormat.Format32bppArgb);
        var rnd = new Random(seed);
        var bytes = new byte[data.Stride * h];
        for (int i = 0; i < bytes.Length; i += 4)
        {
            int v = rnd.Next(-amount, amount + 1);
            byte c = (byte)Math.Max(0, Math.Min(255, 128 + v));
            bytes[i + 0] = c;
            bytes[i + 1] = c;
            bytes[i + 2] = c;
            bytes[i + 3] = (byte)alpha;
        }
        System.Runtime.InteropServices.Marshal.Copy(bytes, 0, data.Scan0, bytes.Length);
        bmp.UnlockBits(data);
        return bmp;
    }
}
"@ -ReferencedAssemblies "System.Drawing"
}

$rnd = New-Object System.Random($Seed)
$w = $Width
$h = $Height

$bmp = New-Object System.Drawing.Bitmap($w, $h, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
$g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
$g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality

function New-RadialBrush {
    param([System.Drawing.RectangleF]$Rect, [System.Drawing.Color]$Center, [System.Drawing.Color]$Edge)
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddEllipse($Rect)
    $brush = New-Object System.Drawing.Drawing2D.PathGradientBrush($path)
    $brush.CenterColor = $Center
    $brush.SurroundColors = @($Edge)
    return @{ Brush = $brush; Path = $path }
}

# ---------------------------------------------------------------------------
# Ceu/base
# ---------------------------------------------------------------------------
$rect = New-Object System.Drawing.Rectangle(0, 0, $w, $h)
$sky = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
    $rect,
    [System.Drawing.Color]::FromArgb(255, 5, 7, 9),
    [System.Drawing.Color]::FromArgb(255, 8, 14, 15),
    [System.Drawing.Drawing2D.LinearGradientMode]::Vertical)
$blend = New-Object System.Drawing.Drawing2D.ColorBlend(3)
$blend.Colors = @(
    [System.Drawing.Color]::FromArgb(255, 5, 7, 9),
    [System.Drawing.Color]::FromArgb(255, 10, 17, 18),
    [System.Drawing.Color]::FromArgb(255, 4, 6, 8))
$blend.Positions = @(0.0, 0.55, 1.0)
$sky.InterpolationColors = $blend
$g.FillRectangle($sky, $rect)
$sky.Dispose()

# Lua fria, fora do centro para a esquerda ficar escura
$moonX = [int]($w * 0.76)
$moonY = [int]($h * 0.24)
$moonR = [int]($h * 0.42)
$moon = New-RadialBrush -Rect (New-Object System.Drawing.RectangleF(($moonX - $moonR), ($moonY - $moonR), ($moonR * 2), ($moonR * 2))) `
    -Center ([System.Drawing.Color]::FromArgb(46, 168, 196, 200)) `
    -Edge ([System.Drawing.Color]::FromArgb(0, 168, 196, 200))
$g.FillPath($moon.Brush, $moon.Path)
$moon.Brush.Dispose(); $moon.Path.Dispose()

# Neblina: varias elipses suaves, mais densas no meio/baixo
for ($i = 0; $i -lt 70; $i++) {
    $rx = $rnd.Next([int]($w * 0.06), [int]($w * 0.26))
    $ry = [int]($rx * (0.35 + $rnd.NextDouble() * 0.35))
    $cx = $rnd.Next(-$rx / 2, $w + $rx / 2)
    $cy = [int]($h * (0.32 + $rnd.NextDouble() * 0.62))
    $alpha = $rnd.Next(6, 22)
    $warm = $rnd.NextDouble() -lt 0.12
    $color = if ($warm) {
        [System.Drawing.Color]::FromArgb($alpha, 122, 96, 58)
    } else {
        [System.Drawing.Color]::FromArgb($alpha, 96, 132, 132)
    }
    $b = New-RadialBrush -Rect (New-Object System.Drawing.RectangleF(($cx - $rx), ($cy - $ry), ($rx * 2), ($ry * 2))) `
        -Center $color -Edge ([System.Drawing.Color]::FromArgb(0, $color.R, $color.G, $color.B))
    $g.FillPath($b.Brush, $b.Path)
    $b.Brush.Dispose(); $b.Path.Dispose()
}

# Feixes de luz atravessando a neblina
for ($i = 0; $i -lt 3; $i++) {
    $topX = $moonX + $rnd.Next(-60, 60)
    $topW = $rnd.Next(40, 90)
    $botX = $topX - $rnd.Next(180, 420)
    $botW = $topW + $rnd.Next(120, 260)
    $pts = @(
        (New-Object System.Drawing.PointF($topX, 0)),
        (New-Object System.Drawing.PointF(($topX + $topW), 0)),
        (New-Object System.Drawing.PointF(($botX + $botW), $h)),
        (New-Object System.Drawing.PointF($botX, $h)))
    $shaft = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        (New-Object System.Drawing.PointF(0, 0)),
        (New-Object System.Drawing.PointF(0, $h)),
        [System.Drawing.Color]::FromArgb(16, 176, 198, 190),
        [System.Drawing.Color]::FromArgb(0, 176, 198, 190))
    $g.FillPolygon($shaft, $pts)
    $shaft.Dispose()
}

# Silhuetas de troncos (bem apagadas, so para dar profundidade)
function New-Taper {
    param($X1, $Y1, $W1, $X2, $Y2, $W2, $Color)
    $pts = @(
        (New-Object System.Drawing.PointF(($X1 - $W1), $Y1)),
        (New-Object System.Drawing.PointF(($X1 + $W1), $Y1)),
        (New-Object System.Drawing.PointF(($X2 + $W2), $Y2)),
        (New-Object System.Drawing.PointF(($X2 - $W2), $Y2)))
    return $pts
}

for ($i = 0; $i -lt 16; $i++) {
    $baseX = $rnd.Next([int]($w * 0.45), $w + 60)
    $baseW = $rnd.Next(7, 17)
    $topY = $rnd.Next(-30, [int]($h * 0.45))
    $topX = $baseX + $rnd.Next(-40, 40)
    $alpha = $rnd.Next(90, 170)
    $shade = [System.Drawing.Color]::FromArgb($alpha, 3, 5, 6)

    $trunk = New-Taper -X1 $baseX -Y1 ($h + 20) -W1 $baseW `
        -X2 $topX -Y2 $topY -W2 ([int]($baseW * 0.25)) -Color $shade
    $g.FillPolygon((New-Object System.Drawing.SolidBrush($shade)), $trunk)

    # galhos saindo do tronco
    for ($b = 0; $b -lt $rnd.Next(2, 5); $b++) {
        $t = $rnd.NextDouble()
        $px = $baseX + ($topX - $baseX) * $t
        $py = ($h + 20) + ($topY - ($h + 20)) * $t
        $len = $rnd.Next(30, 110)
        $bx = $px + ($rnd.NextDouble() * 2 - 1) * $len
        $by = $py - $rnd.Next(20, 90)
        $branch = New-Taper -X1 $px -Y1 $py -W1 ([int]($baseW * 0.35)) `
            -X2 $bx -Y2 $by -W2 1 -Color $shade
        $g.FillPolygon((New-Object System.Drawing.SolidBrush($shade)), $branch)
    }
}

# Grao de filme (gerado pequeno e ampliado, fica mais organico)
$grain = [Grain]::Make([int]($w / 4), [int]($h / 4), $Seed, 34, 9)
$g.DrawImage($grain, $rect)
$grain.Dispose()

# Vinheta: escurece as bordas e principalmente a esquerda (onde fica o texto)
$vigRect = New-Object System.Drawing.RectangleF((- $w * 0.25), (- $h * 0.35), ($w * 1.5), ($h * 1.7))
$vigPath = New-Object System.Drawing.Drawing2D.GraphicsPath
$vigPath.AddEllipse($vigRect)
$vig = New-Object System.Drawing.Drawing2D.PathGradientBrush($vigPath)
$vig.CenterColor = [System.Drawing.Color]::FromArgb(0, 0, 0, 0)
$vig.SurroundColors = @([System.Drawing.Color]::FromArgb(215, 0, 0, 0))
$g.FillRectangle($vig, $rect)
$vig.Dispose(); $vigPath.Dispose()

$leftRect = New-Object System.Drawing.Rectangle(0, 0, [int]($w * 0.55), $h)
$left = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
    $leftRect,
    [System.Drawing.Color]::FromArgb(150, 4, 5, 7),
    [System.Drawing.Color]::FromArgb(0, 4, 5, 7),
    [System.Drawing.Drawing2D.LinearGradientMode]::Horizontal)
$g.FillRectangle($left, $leftRect)
$left.Dispose()

$g.Dispose()

# ---------------------------------------------------------------------------
# Salvar
# ---------------------------------------------------------------------------
$dir = Split-Path -Parent $Out
if ($dir) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
if ($Out -match '\.png$') {
    $bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
} else {
    $codec = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() |
        Where-Object { $_.MimeType -eq 'image/jpeg' }
    $enc = New-Object System.Drawing.Imaging.EncoderParameters(1)
    $enc.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter(
        [System.Drawing.Imaging.Encoder]::Quality, [long]$Quality)
    $bmp.Save($Out, $codec, $enc)
}
$bmp.Dispose()

$item = Get-Item $Out
Write-Host "gerado: $($item.FullName) ($($item.Length) bytes)"



