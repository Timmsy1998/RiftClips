# Windows releases

## Branch policy

Open topic PRs against the active version branch. For example, `feat/game-replays` goes into `v1.6.0`, then `v1.6.0` goes into `master` once the whole release is ready.

- GitHub allows merge commits only. Keep the topic ruleset active with force pushes blocked. The required **version-source** job rejects merge commits in the PR's `base..head` range. This lets new topics inherit version merges. Enabling GitHub's linear history rule on topic pushes can block branch creation after a version merge.
- Both release destinations require PRs, resolved conversations and the Windows **verify** job. Force pushes and deletion are blocked. Version branches require **version-source**. Master requires **release-source** and a current branch. Keep these check names in sync with GitHub rulesets.
- The policy checks the exact numeric branch name and Cargo package version. Only a newer version from this repository can enter master. Review workflow and policy edits carefully. Run `python -B .github/scripts/test_release.py` with Python 3.11 or later when changing them.
- Only the publish job requests contents write access. The release environment allows deployments from master. Published version tags are protected against updates and deletion.

## Build locally

Use the [development prerequisites](CONTRIBUTING.md) and NSIS 3 with Modern UI 2. Run from the repository root. If makensis.exe is on PATH, omit -Compiler.

```powershell
./scripts/ffmpeg.ps1
./scripts/check.ps1
./scripts/package.ps1 -Compiler "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
Get-FileHash dist/*.exe -Algorithm SHA256
Get-Content dist/SHA256SUMS
```

The script builds the locked x86_64-pc-windows-msvc target, stages riftclips.exe, embeds it in the per-user installer and hashes the app, installer and portable ZIP. Use a clean checkout for distribution. Pick only the two current binaries, portable ZIP and SHA256SUMS. Older builds may remain in dist.

Before distribution, verify corresponding source availability for the GPL build including linked libraries and build scripts. When updating FFmpeg, verify the upstream archive digest in scripts/ffmpeg.ps1 and executable digest in src/config.rs, then update source links in README and the release workflow.

### Signing

Default builds and CI artifacts are unsigned. For private development add `-SelfSign` once to create a non-exportable SHA-256 signing certificate in CurrentUser\My. Reuse it with `-Thumbprint <40-hex-digits>`. The script signs the app before packaging and the installer afterwards. Inspect with `Get-AuthenticodeSignature dist/*.exe | Format-List Path,Status,StatusMessage,SignerCertificate`.

A self-signed key does not establish public trust. Windows may report UnknownError with an untrusted root. Check the exact certificate and message. Never ask users to disable protection or install a development root. The script does not timestamp signatures. For public signed releases use a trusted code-signing identity and timestamping in a protected signing process, then rebuild the installer around the signed app, sign the installer and recompute the checksums. Label unsigned previews explicitly.

## Cut a release

1. Merge the selected topic PRs into the version branch. Review user-facing version references, migration notes, known issues and third-party licences. Run manual acceptance on the Windows artifact before approving the release.
2. Open a PR from the version branch into master. For example, run `gh pr create --base master --head v1.6.0 --title "chore(release): publish v1.6.0" --web`. Merge only when ready for public distribution.
3. Windows CI verifies the master merge against its merged PR and both Git parents, checks the version, runs validation and rebuilds the installer. The publish job checks all three hashes, creates the matching lightweight tag at the merge commit and publishes a GitHub Release with generated notes, links to included PRs, the unsigned installer, portable ZIP, standalone executable and SHA256SUMS. Branch creation and tag pushes never publish a release.
4. Verify the published files against the checksums. If publishing fails, inspect Actions, the tag and any partial draft before retrying the failed job. A retry can reuse a tag pointing at this exact commit. Never move a published tag. For a regression, explain the risk and ship a new patch version.

## Start the next version

Create the new branch from the latest released master commit, for example with `git push origin refs/remotes/origin/master:refs/heads/v1.7.0` after `git fetch origin`. Start a topic branch from that commit, update Cargo.toml to 1.7.0, run `cargo check` to refresh Cargo.lock and update the active branch in CONTRIBUTING.md. Submit this preparation PR to v1.7.0 first. Use explicit refs for Git commands because the release tag and version branch share a name.

## Manual acceptance

For versions containing Coach, complete the [Coach evaluation and Riot feature audit](COACHING.md#release-checklist) before distribution. Review the bundled llama.cpp CPU archive and its notices, the optional Vulkan runtime and the separately downloaded model. Verify startup with a clean profile and a saved AI opt-out.

### 1.6.0 feature checks

Run these checks as each topic lands on the version branch.

- #80 — Export the same clip with Free, Nitro Classic and Nitro. Verify each file fits its plan and the original stays intact.
- #81 and #82 — Finish a League match and compare the result, KDA and CS with the scoreboard. Dismiss the summary and reopen the library. Check an older recording without CS and a new one with zero CS.
- #83 — Add two non-overlapping trims from one recording in reverse order. Verify chronological playback, audio sync and marker timing in the reel. Try an overlapping selection and remove a trim.
- #84 — Test manual selection first. Enable Lightweight game detection, open two supported games and check that capture waits for a single target. Test League and TFT separately, then switch back to manual and confirm the saved choice.

### Distribution and regression checks

- On a fresh standard Windows account test welcome, install, Start menu, upgrade and uninstall. Check scaling at 100% and 150%. Confirm settings, credentials, unrelated files and footage survive.
- Close the window to the tray and select Open RiftClips twice in succession, closing the window after each reopen. Confirm it hides each time. Select Quit RiftClips while hidden and verify the process exits.
- Check missing FFmpeg, invalid OBS password, disabled replay buffer and reconnection. Test an already running buffer and one started by RiftClips.
- Use a private practice game to check one kill, multikill, death, delayed capture, match grouping and rank text. Verify full-match recording and OCR are off on a fresh profile.
- Play trimmed footage, review audio, prepare a capped MP4 and paste into a private unsent draft. Verify originals remain when export fails. Check low disk space and duplicate names.
