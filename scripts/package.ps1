[CmdletBinding()]
param(
    [switch]$SelfSign,
    [ValidatePattern('^[a-fA-F0-9]{40}$')][string]$Thumbprint,
    [string]$Compiler = "makensis.exe"
)
$ErrorActionPreference = "Stop"
Push-Location "$PSScriptRoot/.."
try {
    if ($SelfSign -and $Thumbprint) { throw "Choose one signing method" }
    $meta = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE) { throw "Cannot read Cargo metadata" }
    $version = $meta.packages[0].version
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "Expected a numeric release version" }
    $nsis = (Get-Command $Compiler -CommandType Application -ErrorAction Stop).Source
    if ((rustc -vV) -notcontains 'host: x86_64-pc-windows-msvc' -or $env:CARGO_BUILD_TARGET) { throw 'Use native x64 Windows MSVC without a target override' }
    & "$PSScriptRoot\ffmpeg.ps1"
    & "$PSScriptRoot\llama.ps1"
    cargo build --locked --release
    if ($LASTEXITCODE) { throw "Build failed" }
    New-Item -ItemType Directory -Force dist | Out-Null
    $app = "$pwd\dist\riftclips.exe"
    $installer = "$pwd\dist\RiftClips-$version-windows-x64.exe"
    Copy-Item "$($meta.target_directory)\release\riftclips.exe" $app
    if ($SelfSign) {
        $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject 'CN=RiftClips Local Development' -KeyAlgorithm RSA -KeyLength 3072 -HashAlgorithm SHA256 -KeyExportPolicy NonExportable -CertStoreLocation Cert:\CurrentUser\My
        $Thumbprint = $cert.Thumbprint
        Write-Host "Local development certificate $Thumbprint"
    }
    function Set-ReleaseSignature([string]$Path) {
        if (!$Thumbprint) { return }
        $cert = Get-Item "Cert:\CurrentUser\My\$Thumbprint"
        $signature = Set-AuthenticodeSignature -FilePath $Path -Certificate $cert -HashAlgorithm SHA256
        $check = Get-AuthenticodeSignature -FilePath $Path
        # CERT_E_UNTRUSTEDROOT is expected only for a local development key.
        $localRoot = $cert.Subject -eq $cert.Issuer -and
            $check.StatusMessage.Trim() -eq [ComponentModel.Win32Exception]::new(-2146762487).Message.Trim()
        if ($check.SignerCertificate.Thumbprint -ne $Thumbprint -or
            ($check.Status -ne 'Valid' -and !$localRoot)) {
            throw "Signing failed. $($signature.StatusMessage)"
        }
        Write-Host "$Path  $($check.StatusMessage)"
    }
    Set-ReleaseSignature $app
    & $nsis /V2 "/DVERSION=$version" installer\setup.nsi
    if ($LASTEXITCODE) { throw "NSIS failed" }
    Set-ReleaseSignature $installer
    $portable = "$pwd\dist\RiftClips-$version-portable-x64.zip"
    tar.exe -a -cf $portable -C "$pwd\dist" riftclips.exe -C "$pwd\target" media/ffmpeg.exe media/ffplay.exe media/LICENSE media/README.txt llama-b13918-bin-win-cpu-x64.zip -C "$pwd\installer" llama-LICENSE.txt -C "$pwd" LICENSE README.md COACHING.md
    if ($LASTEXITCODE) { throw 'Portable packaging failed' }
    Get-FileHash -Algorithm SHA256 $app,$installer,$portable | ForEach-Object {
        "$($_.Hash.ToLowerInvariant())  $(Split-Path $_.Path -Leaf)"
    } | Set-Content dist/SHA256SUMS -Encoding ascii
} finally { Pop-Location }
