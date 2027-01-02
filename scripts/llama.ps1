# Stage the unmodified Windows CPU archive. RiftClips checks the same digest
# again before extracting the completion executable and its matching DLLs.
$ErrorActionPreference = 'Stop'
$name = 'llama-b13918-bin-win-cpu-x64.zip'
$sha256 = '4b7618063ae02a49925dc62a1561362bababd22e7f0130443bf6a4016b51f51f'
$target = Join-Path $PSScriptRoot '..\target'
New-Item -ItemType Directory -Force -Path $target | Out-Null
$archive = Join-Path $target $name
if (Test-Path -LiteralPath $archive) {
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $sha256) {
        throw 'Invalid cached llama.cpp archive. Inspect the file before retrying.'
    }
    return
}
$temp = Join-Path $target ([System.IO.Path]::GetRandomFileName())
try {
    curl.exe -fsSL --proto '=https' --proto-redir '=https' --max-time 240 --retry 2 -o $temp "https://github.com/ggml-org/llama.cpp/releases/download/b13918/$name"
    if ($LASTEXITCODE -or (Get-FileHash -LiteralPath $temp -Algorithm SHA256).Hash -ne $sha256) {
        throw 'llama.cpp download or verification failed'
    }
    Move-Item -LiteralPath $temp -Destination $archive
} finally {
    if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp }
}
