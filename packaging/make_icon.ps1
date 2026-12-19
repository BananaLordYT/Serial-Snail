# Draws the Serial Snail icon and writes packaging/icon.ico (16-256 px) and packaging/icon.png (256 px).
Add-Type -AssemblyName System.Drawing
$here = Split-Path -Parent $MyInvocation.MyCommand.Path

function New-SnailBitmap([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.Clear([System.Drawing.Color]::Transparent)
    $k = $size / 256.0
    # dark rounded tile
    $tile = New-Object System.Drawing.Drawing2D.GraphicsPath
    $r = 56 * $k; $w = $size - 1
    $tile.AddArc(0, 0, $r, $r, 180, 90); $tile.AddArc($w - $r, 0, $r, $r, 270, 90)
    $tile.AddArc($w - $r, $w - $r, $r, $r, 0, 90); $tile.AddArc(0, $w - $r, $r, $r, 90, 90); $tile.CloseFigure()
    $g.FillPath((New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 22, 38, 30))), $tile)
    # slime trail
    $g.FillRectangle((New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(90, 150, 230, 170))), 14 * $k, 186 * $k, 120 * $k, 16 * $k)
    # body
    $body = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 238, 226, 200))
    $g.FillEllipse($body, 40 * $k, 160 * $k, 190 * $k, 46 * $k)
    $g.FillEllipse($body, 176 * $k, 120 * $k, 56 * $k, 70 * $k)
    # eye stalks
    $pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255, 238, 226, 200)), (9 * $k)
    $g.DrawLine($pen, 196 * $k, 130 * $k, 186 * $k, 72 * $k)
    $g.DrawLine($pen, 214 * $k, 130 * $k, 228 * $k, 76 * $k)
    $dark = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 20, 20, 24))
    $g.FillEllipse($dark, 176 * $k, 60 * $k, 20 * $k, 20 * $k)
    $g.FillEllipse($dark, 219 * $k, 64 * $k, 20 * $k, 20 * $k)
    # shell with a spiral
    $g.FillEllipse((New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 255, 127, 110))), 44 * $k, 56 * $k, 140 * $k, 130 * $k)
    $sp = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255, 150, 50, 45)), (10 * $k)
    $sp.StartCap = 'Round'; $sp.EndCap = 'Round'
    $pts = @()
    for ($i = 0; $i -le 120; $i++) {
        $f = $i / 120.0
        $a = $f * 2.6 * 2 * [Math]::PI
        $rad = (4 + 54 * $f) * $k
        $pts += New-Object System.Drawing.PointF ([single](114 * $k + [Math]::Cos($a) * $rad)), ([single](121 * $k + [Math]::Sin($a) * $rad))
    }
    $g.DrawLines($sp, [System.Drawing.PointF[]]$pts)
    # angry brow (it's a *serial* snail)
    $bp = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(255, 200, 40, 40)), (8 * $k)
    $g.DrawLine($bp, 172 * $k, 50 * $k, 198 * $k, 62 * $k)
    $g.DrawLine($bp, 244 * $k, 54 * $k, 220 * $k, 66 * $k)
    $g.Dispose()
    return $bmp
}

# raw RGBA frames for the in-game window icon (macroquad wants 16, 32 and 64 px)
foreach ($s in 16, 32, 64) {
    $b = New-SnailBitmap $s
    $raw = New-Object byte[] ($s * $s * 4)
    for ($y = 0; $y -lt $s; $y++) {
        for ($x = 0; $x -lt $s; $x++) {
            $c = $b.GetPixel($x, $y); $o = ($y * $s + $x) * 4
            $raw[$o] = $c.R; $raw[$o + 1] = $c.G; $raw[$o + 2] = $c.B; $raw[$o + 3] = $c.A
        }
    }
    [System.IO.File]::WriteAllBytes((Join-Path $here "icon$s.rgba"), $raw)
    $b.Dispose()
}

$sizes = 16, 32, 48, 64, 128, 256
$pngs = @()
foreach ($s in $sizes) {
    $b = New-SnailBitmap $s
    $ms = New-Object System.IO.MemoryStream
    $b.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $pngs += , $ms.ToArray()
    if ($s -eq 256) { $b.Save((Join-Path $here 'icon.png'), [System.Drawing.Imaging.ImageFormat]::Png) }
    $b.Dispose()
}

# ICO container holding PNG frames
$out = New-Object System.IO.MemoryStream
$bw = New-Object System.IO.BinaryWriter $out
$bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]; $d = if ($s -ge 256) { 0 } else { $s }
    $bw.Write([byte]$d); $bw.Write([byte]$d); $bw.Write([byte]0); $bw.Write([byte]0)
    $bw.Write([uint16]1); $bw.Write([uint16]32)
    $bw.Write([uint32]$pngs[$i].Length); $bw.Write([uint32]$offset)
    $offset += $pngs[$i].Length
}
foreach ($p in $pngs) { $bw.Write($p) }
$bw.Flush()
[System.IO.File]::WriteAllBytes((Join-Path $here 'icon.ico'), $out.ToArray())
"wrote icon.ico and icon.png"
