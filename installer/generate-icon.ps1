param(
    [string]$OutPath = (Join-Path $PSScriptRoot "voxlink.ico")
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

function New-VoxLinkPngBytes {
    param([int]$Size)

    $bmp = New-Object System.Drawing.Bitmap($Size, $Size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    try {
        $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
        $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $g.Clear([System.Drawing.Color]::Transparent)

        $pad = [float]($Size * 0.06)
        $w = [float]($Size - 2 * $pad)
        $r = [float]($Size * 0.22)

        # Rounded dark background (#111318) with subtle blurple border (#5865F2)
        $path = New-Object System.Drawing.Drawing2D.GraphicsPath
        $d = $r * 2
        $path.AddArc($pad, $pad, $d, $d, 180, 90)
        $path.AddArc($pad + $w - $d, $pad, $d, $d, 270, 90)
        $path.AddArc($pad + $w - $d, $pad + $w - $d, $d, $d, 0, 90)
        $path.AddArc($pad, $pad + $w - $d, $d, $d, 90, 90)
        $path.CloseFigure()

        $bgBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 17, 19, 24))
        $g.FillPath($bgBrush, $path)
        $bgBrush.Dispose()

        $borderWidth = [Math]::Max(1.2, $Size * 0.05)
        $borderPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 88, 101, 242), $borderWidth)
        $g.DrawPath($borderPen, $path)
        $borderPen.Dispose()
        $path.Dispose()

        # Stylized 3-bar gaming voice waveform (blurple left/right, emerald center)
        $barWidth = [Math]::Max(2.0, $Size * 0.12)
        $gap = $Size * 0.075
        $cx = $Size / 2.0
        $cy = $Size / 2.0

        $bars = @(
            @{ X = $cx - $barWidth * 1.5 - $gap; H = $Size * 0.30; Color = [System.Drawing.Color]::FromArgb(255, 88, 101, 242) },
            @{ X = $cx - $barWidth * 0.5;        H = $Size * 0.50; Color = [System.Drawing.Color]::FromArgb(255, 34, 197, 94) },
            @{ X = $cx + $barWidth * 0.5 + $gap; H = $Size * 0.34; Color = [System.Drawing.Color]::FromArgb(255, 88, 101, 242) }
        )

        foreach ($bar in $bars) {
            $pen = New-Object System.Drawing.Pen($bar.Color, $barWidth)
            $pen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
            $pen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
            $x = [float]($bar.X + $barWidth * 0.5)
            $halfH = [float]($bar.H * 0.5)
            $g.DrawLine($pen, $x, [float]($cy - $halfH), $x, [float]($cy + $halfH))
            $pen.Dispose()
        }

        $ms = New-Object System.IO.MemoryStream
        $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
        return ,([byte[]]$ms.ToArray())
    } finally {
        $g.Dispose()
        $bmp.Dispose()
    }
}

$sizes = @(16, 32, 48, 256)
$images = foreach ($s in $sizes) {
    [PSCustomObject]@{
        Size = $s
        Data = (New-VoxLinkPngBytes -Size $s)
    }
}

$outDir = Split-Path -Parent $OutPath
if ($outDir -and -not (Test-Path $outDir)) {
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
}

$fs = [System.IO.File]::Open($OutPath, [System.IO.FileMode]::Create)
$bw = New-Object System.IO.BinaryWriter($fs)
try {
    # ICONDIR header: reserved (0), type (1 = ICO), count
    $bw.Write([uint16]0)
    $bw.Write([uint16]1)
    $bw.Write([uint16]$images.Count)

    $offset = 6 + (16 * $images.Count)
    foreach ($img in $images) {
        $dimByte = if ($img.Size -ge 256) { [byte]0 } else { [byte]$img.Size }
        $bw.Write($dimByte)                   # bWidth
        $bw.Write($dimByte)                   # bHeight
        $bw.Write([byte]0)                    # bColorCount
        $bw.Write([byte]0)                    # bReserved
        $bw.Write([uint16]1)                  # wPlanes
        $bw.Write([uint16]32)                 # wBitCount
        $bw.Write([uint32]$img.Data.Length)   # dwBytesInRes
        $bw.Write([uint32]$offset)            # dwImageOffset
        $offset += $img.Data.Length
    }

    foreach ($img in $images) {
        [byte[]]$bytes = $img.Data
        $fs.Write($bytes, 0, $bytes.Length)
    }
} finally {
    $bw.Dispose()
    $fs.Dispose()
}

Write-Host "Generated icon: $OutPath ($((Get-Item $OutPath).Length) bytes)"
