param([string]$PreviewPath)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

function Fill-RoundedRectangle($Graphics, $Brush, $X, $Y, $Width, $Height, $Radius) {
    $path = [System.Drawing.Drawing2D.GraphicsPath]::new()
    try {
        $diameter = $Radius * 2
        $path.AddArc($X, $Y, $diameter, $diameter, 180, 90)
        $path.AddArc(($X + $Width - $diameter), $Y, $diameter, $diameter, 270, 90)
        $path.AddArc(($X + $Width - $diameter), ($Y + $Height - $diameter), $diameter, $diameter, 0, 90)
        $path.AddArc($X, ($Y + $Height - $diameter), $diameter, $diameter, 90, 90)
        $path.CloseFigure()
        $Graphics.FillPath($Brush, $path)
    } finally {
        $path.Dispose()
    }
}

$source = [System.Drawing.Bitmap]::new(1024, 1024)
$graphics = [System.Drawing.Graphics]::FromImage($source)
$blue = [System.Drawing.SolidBrush]::new([System.Drawing.ColorTranslator]::FromHtml('#07559A'))
$cyan = [System.Drawing.SolidBrush]::new([System.Drawing.ColorTranslator]::FromHtml('#29C2EF'))
$white = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::White)
try {
    $graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $graphics.ScaleTransform(4, 4)
    Fill-RoundedRectangle $graphics $blue 12 28 190 150 10
    $graphics.FillRectangle($cyan, 28, 44, 158, 118)
    $graphics.FillRectangle($blue, 81, 172, 44, 39)
    Fill-RoundedRectangle $graphics $blue 48 207 110 17 8
    Fill-RoundedRectangle $graphics $blue 125 130 123 82 10
    Fill-RoundedRectangle $graphics $white 135 140 103 62 3
    $graphics.FillEllipse($blue, 147, 151, 18, 18)
    Fill-RoundedRectangle $graphics $blue 144 173 24 19 8
    Fill-RoundedRectangle $graphics $cyan 179 153 47 7 3
    Fill-RoundedRectangle $graphics $cyan 179 175 47 7 3

    $sizes = @(16, 20, 24, 32, 40, 48, 64, 128, 256)
    $images = [System.Collections.Generic.List[byte[]]]::new()
    foreach ($size in $sizes) {
        $bitmap = [System.Drawing.Bitmap]::new($size, $size)
        $scaled = [System.Drawing.Graphics]::FromImage($bitmap)
        $stream = [System.IO.MemoryStream]::new()
        try {
            $scaled.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $scaled.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
            $scaled.DrawImage($source, 0, 0, $size, $size)
            $bitmap.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
            $images.Add($stream.ToArray())
            if ($PreviewPath -and $size -eq 256) {
                $bitmap.Save($PreviewPath, [System.Drawing.Imaging.ImageFormat]::Png)
            }
        } finally {
            $stream.Dispose()
            $scaled.Dispose()
            $bitmap.Dispose()
        }
    }

    $file = [System.IO.File]::Create((Join-Path $PSScriptRoot 'taskbarinfo.ico'))
    $writer = [System.IO.BinaryWriter]::new($file)
    try {
        $writer.Write([uint16]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]$sizes.Count)
        $offset = 6 + 16 * $sizes.Count
        for ($i = 0; $i -lt $sizes.Count; $i++) {
            $dimension = if ($sizes[$i] -eq 256) { 0 } else { $sizes[$i] }
            $writer.Write([byte]$dimension)
            $writer.Write([byte]$dimension)
            $writer.Write([byte]0)
            $writer.Write([byte]0)
            $writer.Write([uint16]1)
            $writer.Write([uint16]32)
            $writer.Write([uint32]$images[$i].Length)
            $writer.Write([uint32]$offset)
            $offset += $images[$i].Length
        }
        foreach ($image in $images) {
            $writer.Write($image)
        }
    } finally {
        $writer.Dispose()
    }
} finally {
    $white.Dispose()
    $cyan.Dispose()
    $blue.Dispose()
    $graphics.Dispose()
    $source.Dispose()
}
