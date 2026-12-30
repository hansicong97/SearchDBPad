# Optional offline screen checks via Windows PowerShell 5.1 WinRT projections.
# v102-screen.cjs supplies only PNG paths from an isolated test manifest.
# Keep the file ASCII so Windows PowerShell need not guess its encoding.
[Console]::InputEncoding=[Text.UTF8Encoding]::new($false)
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName System.Runtime.WindowsRuntime
Add-Type -AssemblyName System.Drawing
[void][Windows.Storage.Streams.IRandomAccessStream,Windows.Storage.Streams,ContentType=WindowsRuntime]
[void][Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime]
[void][Windows.Media.Ocr.OcrResult,Windows.Foundation,ContentType=WindowsRuntime]
[void][Windows.Graphics.Imaging.BitmapDecoder,Windows.Foundation,ContentType=WindowsRuntime]
[void][Windows.Graphics.Imaging.BitmapTransform,Windows.Foundation,ContentType=WindowsRuntime]
[void][Windows.Graphics.Imaging.BitmapBounds,Windows.Foundation,ContentType=WindowsRuntime]
[void][Windows.Graphics.Imaging.SoftwareBitmap,Windows.Foundation,ContentType=WindowsRuntime]
[void][Windows.Globalization.Language,Windows.Foundation,ContentType=WindowsRuntime]
$method=[System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.IsGenericMethod -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } | Select-Object -First 1
function Wait-Recognition($Operation,[Type]$Type) {
 $task=$method.MakeGenericMethod($Type).Invoke($null,@($Operation))
 $task.GetAwaiter().GetResult()
}
$engine=[Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage([Windows.Globalization.Language]::new('zh-Hans-CN'))
if(!$engine){throw 'Chinese OCR unavailable'}

function Read-CaptureText([string]$Path, $Region) {
    $bitmap=$null
    $inputStream=$null
    $stream=[IO.File]::OpenRead((Resolve-Path -LiteralPath $Path).Path)
    try {
        $inputStream=[IO.WindowsRuntimeStreamExtensions]::AsRandomAccessStream($stream)
        $decoder=Wait-Recognition ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($inputStream)) ([Windows.Graphics.Imaging.BitmapDecoder])
        $transform=[Windows.Graphics.Imaging.BitmapTransform]::new()
        $scale = if ($Region) { 3 } else { 2 }
        $transform.ScaledWidth=$decoder.PixelWidth*$scale
        $transform.ScaledHeight=$decoder.PixelHeight*$scale
        if ($Region) {
            $bounds = [Windows.Graphics.Imaging.BitmapBounds]::new()
            $bounds.X = $Region[0] * $scale
            $bounds.Y = $Region[1] * $scale
            $bounds.Width = $Region[2] * $scale
            $bounds.Height = $Region[3] * $scale
            $transform.Bounds = $bounds
        }
        $bitmap=Wait-Recognition ($decoder.GetSoftwareBitmapAsync([Windows.Graphics.Imaging.BitmapPixelFormat]::Bgra8,[Windows.Graphics.Imaging.BitmapAlphaMode]::Premultiplied,$transform,[Windows.Graphics.Imaging.ExifOrientationMode]::IgnoreExifOrientation,[Windows.Graphics.Imaging.ColorManagementMode]::DoNotColorManage)) ([Windows.Graphics.Imaging.SoftwareBitmap])
        $read=Wait-Recognition ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
        return ($read.Text -replace '\s+','')
    }finally{
        if($bitmap){$bitmap.Dispose()}
        if($inputStream){$inputStream.Dispose()}
        $stream.Dispose()
    }
}

$images = ConvertFrom-Json -InputObject ([Console]::In.ReadToEnd())
foreach ($item in $images) {
    $text = Read-CaptureText $item.path $item.region
    $rgb = $null
    $lightPixels = 0
    if ($item.probe) {
        $capture = [Drawing.Bitmap]::FromFile($item.path)
        try {
            $color = $capture.GetPixel($item.probe[0], $item.probe[1])
            $rgb = @($color.R, $color.G, $color.B)
            # The label is inside the control, just right of the solid blue sample.
            for ($x = $item.probe[0] + 8; $x -lt $item.probe[0] + 42; $x++) {
                for ($y = $item.probe[1] - 8; $y -lt $item.probe[1] + 10; $y++) {
                    $p = $capture.GetPixel($x, $y)
                    if ($p.R -gt 200 -and $p.G -gt 200 -and $p.B -gt 200) { $lightPixels++ }
                }
            }
        } finally {
            $capture.Dispose()
        }
    }
    [PSCustomObject]@{ name = $item.name; text = $text; rgb = $rgb; lightPixels = $lightPixels } | ConvertTo-Json -Compress
}
