$ErrorActionPreference = 'Stop'
$root = (New-Item -ItemType Directory -Force "$PSScriptRoot\..\target\media").FullName
$name = 'ffmpeg-9.1-essentials_build'
$sha = 'b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd'
$zip = "$root\ffmpeg.zip"
if (!(Test-Path -LiteralPath $zip) -or (Get-FileHash $zip).Hash -ne $sha) {
    curl.exe --proto '=https' --proto-redir '=https' -fsSL --max-time 240 --retry 2 -o "$zip.part" "https://github.com/GyanD/codexffmpeg/releases/download/9.1/$name.zip"
    if ($LASTEXITCODE -or (Get-FileHash "$zip.part").Hash -ne $sha) { throw 'FFmpeg download or checksum failed' }
    Move-Item -LiteralPath "$zip.part" -Destination $zip -Force
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::OpenRead($zip)
try {
    foreach ($file in 'bin/ffmpeg.exe','bin/ffplay.exe','LICENSE','README.txt') {
        $entry = $archive.GetEntry("$name/$file")
        if (!$entry) { throw "Missing FFmpeg file $file" }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, "$root\$($entry.Name)", $true)
    }
} finally { $archive.Dispose() }
$env:Path = "$root;$env:Path"
