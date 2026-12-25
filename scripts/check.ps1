$ErrorActionPreference = 'Stop'
Push-Location "$PSScriptRoot/.."
try {
    cargo fmt --all --check
    if ($LASTEXITCODE) { throw 'Formatting failed' }
    cargo clippy --locked --release --all-targets -- -D warnings
    if ($LASTEXITCODE) { throw 'Clippy failed' }
    cargo test --locked --release -- --include-ignored
    if ($LASTEXITCODE) { throw 'Tests failed' }
    cargo audit
    if ($LASTEXITCODE) { throw 'Audit failed' }
} finally { Pop-Location }
