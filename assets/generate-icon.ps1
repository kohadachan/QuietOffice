$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

Add-Type -AssemblyName System.Drawing

$assetDirectory = Split-Path -Parent $MyInvocation.MyCommand.Path
$sizes = @(16, 20, 24, 32, 40, 48, 64, 128, 256)
$pngImages = [System.Collections.Generic.List[byte[]]]::new()

function New-IconBitmap([int] $size) {
    $bitmap = [System.Drawing.Bitmap]::new(
        $size,
        $size,
        [System.Drawing.Imaging.PixelFormat]::Format32bppArgb
    )
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.Clear([System.Drawing.Color]::Transparent)
    $graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $graphics.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $graphics.ScaleTransform($size / 256.0, $size / 256.0)

    # Page silhouette: identical to QuietMD.
    $page = [System.Drawing.Drawing2D.GraphicsPath]::new()
    $page.StartFigure()
    $page.AddLine(60, 20, 152, 20)
    $page.AddLine(152, 20, 216, 84)
    $page.AddLine(216, 84, 216, 216)
    $page.AddBezier(216, 216, 216, 227, 207, 236, 196, 236)
    $page.AddLine(196, 236, 60, 236)
    $page.AddBezier(60, 236, 49, 236, 40, 227, 40, 216)
    $page.AddLine(40, 216, 40, 40)
    $page.AddBezier(40, 40, 40, 29, 49, 20, 60, 20)
    $page.CloseFigure()

    $fold = [System.Drawing.Drawing2D.GraphicsPath]::new()
    $fold.StartFigure()
    $fold.AddLine(152, 20, 216, 84)
    $fold.AddLine(216, 84, 176, 84)
    $fold.AddBezier(176, 84, 163, 84, 152, 73, 152, 60)
    $fold.CloseFigure()

    # O and C are stroked ellipses; F is a polygon with the same 14 px weight.
    $f = [System.Drawing.Drawing2D.GraphicsPath]::new()
    $f.AddPolygon([System.Drawing.PointF[]] @(
        [System.Drawing.PointF]::new(115, 177),
        [System.Drawing.PointF]::new(115, 119),
        [System.Drawing.PointF]::new(146, 119),
        [System.Drawing.PointF]::new(146, 133),
        [System.Drawing.PointF]::new(129, 133),
        [System.Drawing.PointF]::new(129, 143),
        [System.Drawing.PointF]::new(143, 143),
        [System.Drawing.PointF]::new(143, 157),
        [System.Drawing.PointF]::new(129, 157),
        [System.Drawing.PointF]::new(129, 177)
    ))

    $purple = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(255, 122, 91, 181))
    $foldPurple = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(255, 190, 170, 226))
    $white = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::White)
    $pen = [System.Drawing.Pen]::new([System.Drawing.Color]::White, 14)

    $graphics.FillPath($purple, $page)
    $graphics.FillPath($foldPurple, $fold)
    $graphics.DrawEllipse($pen, 65, 126, 34, 44)
    $graphics.FillPath($white, $f)
    $graphics.DrawArc($pen, 159, 126, 36, 44, 55.5, 249)

    foreach ($disposable in @($purple, $foldPurple, $white, $pen, $page, $fold, $f, $graphics)) {
        $disposable.Dispose()
    }
    return $bitmap
}

foreach ($size in $sizes) {
    $bitmap = New-IconBitmap $size
    $stream = [System.IO.MemoryStream]::new()
    $bitmap.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
    $pngImages.Add($stream.ToArray())
    if ($size -eq 256) {
        $bitmap.Save(
            (Join-Path $assetDirectory "app-icon.png"),
            [System.Drawing.Imaging.ImageFormat]::Png
        )
    }
    $stream.Dispose()
    $bitmap.Dispose()
}

$iconPath = Join-Path $assetDirectory "app-icon.ico"
$iconStream = [System.IO.File]::Create($iconPath)
$writer = [System.IO.BinaryWriter]::new($iconStream)
$writer.Write([uint16] 0)
$writer.Write([uint16] 1)
$writer.Write([uint16] $sizes.Count)

$offset = 6 + 16 * $sizes.Count
for ($index = 0; $index -lt $sizes.Count; $index++) {
    $size = $sizes[$index]
    $image = $pngImages[$index]
    $writer.Write([byte] $(if ($size -eq 256) { 0 } else { $size }))
    $writer.Write([byte] $(if ($size -eq 256) { 0 } else { $size }))
    $writer.Write([byte] 0)
    $writer.Write([byte] 0)
    $writer.Write([uint16] 1)
    $writer.Write([uint16] 32)
    $writer.Write([uint32] $image.Length)
    $writer.Write([uint32] $offset)
    $offset += $image.Length
}

foreach ($image in $pngImages) {
    $writer.Write($image)
}

$writer.Dispose()
$iconStream.Dispose()

Write-Host "Generated: $iconPath"
Write-Host "Sizes: $($sizes -join ', ')"
