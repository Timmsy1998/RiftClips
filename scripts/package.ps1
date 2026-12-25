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
    cargo build --locked --release --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE) { throw "Build failed" }
    New-Item -ItemType Directory -Force dist | Out-Null
    $app = "$pwd\dist\riftclips.exe"
    $installer = "$pwd\dist\RiftClips-$version-windows-x64.exe"
    Copy-Item "$($meta.target_directory)\x86_64-pc-windows-msvc\release\riftclips.exe" $app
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
    Get-FileHash -Algorithm SHA256 $app,$installer | ForEach-Object {
        "$($_.Hash.ToLowerInvariant())  $(Split-Path $_.Path -Leaf)"
    } | Set-Content dist/SHA256SUMS -Encoding ascii
} finally { Pop-Location }
