# Rasterise the editable mark for Win32, the tray and the installer.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName PresentationCore,WindowsBase
Set-Location "$PSScriptRoot/../assets"
[xml]$svg = Get-Content mark.svg
function Draw-Mark($dc,$x,$y,$size) {
    $dc.PushTransform([Windows.Media.TranslateTransform]::new($x,$y))
    $dc.PushTransform([Windows.Media.ScaleTransform]::new($size/64,$size/64))
    foreach ($path in $svg.svg.path) {
        $dc.DrawGeometry([Windows.Media.BrushConverter]::new().ConvertFromString($path.fill),$null,[Windows.Media.Geometry]::Parse($path.d))
    }
    $dc.Pop()
    $dc.Pop()
}
function Render-Art($width,$height,$encoder,$paint) {
    $visual = [Windows.Media.DrawingVisual]::new()
    $dc = $visual.RenderOpen()
    & $paint $dc
    $dc.Close()
    $bmp = [Windows.Media.Imaging.RenderTargetBitmap]::new($width,$height,96,96,[Windows.Media.PixelFormats]::Pbgra32)
    $bmp.Render($visual)
    $encoder.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bmp))
    $stream = [IO.MemoryStream]::new()
    $encoder.Save($stream)
    return ,$stream.ToArray()
}
$sizes = 16,24,32,48,64,128,256
$writer = [IO.BinaryWriter]::new([IO.MemoryStream]::new())
$writer.Write([byte[]](0,0,1,0,$sizes.Count,0))
$offset = 6 + 16*$sizes.Count
$frames = foreach ($s in $sizes) {
    $data = Render-Art $s $s ([Windows.Media.Imaging.PngBitmapEncoder]::new()) {param($dc) Draw-Mark $dc 0 0 $s}
    if ($s -eq 128) { [IO.File]::WriteAllBytes("$pwd/mark.png",$data) }
    $n = $s % 256
    $writer.Write([byte[]]($n,$n,0,0,1,0,32,0))
    $writer.Write($data.Length)
    $writer.Write($offset)
    $offset += $data.Length
    ,$data
}
foreach ($frame in $frames) { $writer.Write($frame) }
[IO.File]::WriteAllBytes("$pwd/mark.ico",$writer.BaseStream.ToArray())
$writer.Dispose()
$banner = Render-Art 328 628 ([Windows.Media.Imaging.BmpBitmapEncoder]::new()) {
    param($dc)
    $brush = [Windows.Media.BrushConverter]::new()
    $dc.DrawRectangle($brush.ConvertFromString('#15171D'),$null,[Windows.Rect]::new(0,0,328,628))
    foreach ($y in 0..22) {
        $dc.DrawLine([Windows.Media.Pen]::new($brush.ConvertFromString('#2D3335'),2),[Windows.Point]::new(0,($y*19+330)),[Windows.Point]::new(328,($y*19+90)))
    }
    Draw-Mark $dc 46 182 236
    $dc.DrawRectangle($brush.ConvertFromString('#BFF872'),$null,[Windows.Rect]::new(0,618,328,10))
}
[IO.File]::WriteAllBytes("$pwd/setup.bmp",$banner)
