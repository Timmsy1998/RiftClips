# Run after ./scripts/ffmpeg.ps1. No game, display capture or player files required.
[CmdletBinding()]
param([ValidateSet('nvenc','amf','both')][string]$Encoder = 'both')
$ErrorActionPreference = 'Stop'
$binary = (Resolve-Path -LiteralPath "$PSScriptRoot/../target/media/ffmpeg.exe").Path
function Invoke-EncoderCheck([string]$Arguments) {
    $process = Start-Process -FilePath $binary -ArgumentList "-nostdin -v quiet -xerror $Arguments" -PassThru -WindowStyle Hidden
    try {
        if (!$process.WaitForExit(10000)) {
            $process.Kill()
            $process.WaitForExit()
            return $false
        }
        return $process.ExitCode -eq 0
    } finally {
        $process.Dispose()
    }
}
$profiles = @{
    nvenc = 'h264_nvenc -preset p1 -tune ll'
    amf = 'h264_amf -quality speed -usage lowlatency'
}
foreach ($name in 'nvenc','amf') {
    if ($Encoder -ne 'both' -and $Encoder -ne $name) { continue }
    foreach ($size in '960x540','1280x720','1920x1080','2560x1440') {
        foreach ($fps in 24,30,60) {
            $file = [IO.Path]::GetTempFileName()
            try {
                $inputFilter = "testsrc2=size=$size`:rate=$fps,format=nv12"
                $encoded = Invoke-EncoderCheck "-f lavfi -i $inputFilter -frames:v 12 -c:v $($profiles[$name]) -f mpegts -y `"$file`""
                $decoded = $encoded -and (Invoke-EncoderCheck "-protocol_whitelist file -f mpegts -i `"$file`" -map 0:v:0 -abort_on empty_output -f null -")
                [pscustomobject]@{ Encoder=$name; Resolution=$size; FPS=$fps; Encoded=$encoded; Decoded=$decoded }
            } finally {
                Remove-Item -LiteralPath $file
            }
        }
    }
}