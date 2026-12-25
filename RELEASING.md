# Windows releases

## Repository settings

Configure GitHub rules before accepting contributions or pushing release tags.

- Protect master against direct pushes, deletion and force pushes. Require a pull request, a current **verify** check, resolved conversations and a reviewer where team size permits. Enable squash merges using the PR title.
- Restrict creation of v* tags to release maintainers and prevent updates and deletion. Protect the **release** environment with required reviewers and a tag deployment rule for v*. Enable private vulnerability reporting.
- Keep default workflow token permissions read-only. Only the draft job gets contents write access. Review workflow changes and pinned action revisions. The draft job consumes artifacts without checking out repository code.

## Build locally

Use the [development prerequisites](CONTRIBUTING.md) and NSIS 3 with Modern UI 2. Run from the repository root. If makensis.exe is on PATH, omit -Compiler.

```powershell
./scripts/check.ps1
./scripts/package.ps1 -Compiler "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
Get-FileHash dist/*.exe -Algorithm SHA256
Get-Content dist/SHA256SUMS
```

The script builds the locked x86_64-pc-windows-msvc target, stages riftclips.exe, embeds it in the per-user installer and hashes both final files. Use a clean checkout for distribution. Pick only the two current binaries and SHA256SUMS. Older builds may remain in dist.

### Signing

Default builds and CI artifacts are unsigned. For private development add `-SelfSign` once to create a non-exportable SHA-256 signing certificate in CurrentUser\My. Reuse it with `-Thumbprint <40-hex-digits>`. The script signs the app before packaging and the installer afterwards. Inspect with `Get-AuthenticodeSignature dist/*.exe | Format-List Path,Status,StatusMessage,SignerCertificate`.

A self-signed key does not establish public trust. Windows may report UnknownError with an untrusted root. Check the exact certificate and message. Never ask users to disable protection or install a development root. The script does not timestamp signatures. For public signed releases use a trusted code-signing identity and timestamping in a protected signing process, then rebuild the installer around the signed app, sign the installer and recompute the checksums. Label unsigned previews explicitly.

## Cut a release

1. On a release topic branch update the numeric major.minor.patch in Cargo.toml and README, run `cargo check` to refresh Cargo.lock and review the diff. Summarise changes, known issues and migration steps in the PR. Pass checks and merge.
2. Fetch master and tags. Verify the intended commit, clean tree and unused tag name. A maintainer creates a signed annotated tag on the reviewed commit, for example `git tag -s v0.1.0 origin/master -m "RiftClips 0.1.0"`, verifies it with `git tag -v v0.1.0` and pushes only that tag with `git push origin refs/tags/v0.1.0`.
3. The Windows job checks version equality and membership in master history, runs validation and builds. After environment approval the draft job verifies SHA256SUMS and creates a GitHub draft with generated notes. Tag signing and Windows executable signing are independent.
4. Download the draft files. Compare SHA-256 hashes, inspect signature status and run the checklist below. Review third-party licence notices and distribution rights. Add release notes and mark preview builds as pre-releases. Publish manually only after review.
5. For a regression, withdraw affected artifacts, explain the risk and release a new patch tag. Keep published tags immutable. Back up settings before reverting versions.

## Manual acceptance

- On a fresh standard Windows account test welcome, install, Start menu, tray reopen, quit, upgrade and uninstall. Check scaling at 100% and 150%. Confirm settings, credentials, unrelated files and footage survive.
- Check missing FFmpeg, invalid OBS password, disabled replay buffer and reconnection. Test an already running buffer and one started by RiftClips.
- Use a private practice game to check one kill, multikill, death, delayed capture, match grouping and rank text. Verify automatic capture stays off by default.
- Play trimmed footage, review audio, prepare a capped MP4 and paste into a private unsent draft. Verify originals remain when export fails. Check low disk space and duplicate names.
