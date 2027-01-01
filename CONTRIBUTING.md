# Contributing

If you use an AI coding tool, have it read [AGENTS.md](AGENTS.md) before editing. The guide covers recording performance, safe Git operations and PR evidence.

Use 64-bit Windows, Git for Windows, Visual Studio Build Tools with Desktop development with C++ and the Windows SDK, and stable Rust MSVC with rustfmt and Clippy. Run `./scripts/ffmpeg.ps1` before media tests to extract the pinned FFmpeg and FFplay binaries and add them to PATH for this session.

## Work on a change

Start from the active version branch (currently `v1.6.4`). Feature and fix PRs target that branch. Only a version branch can enter `master`. Review the scripts in .githooks before enabling them once per clone. Preserve any existing company hook policy.

```powershell
git fetch origin
git switch --detach origin/v1.6.4
git config --local core.hooksPath .githooks
git switch -c feat/assist-window
./dev.cmd
```

New debug profiles use a separate video library. Existing profiles retain their saved paths. When testing capture, quit the installed app, use a separate library folder and verify a test clip in each supported mode on available hardware. Check CPU, GPU video encode and memory in Task Manager during a game and after leaving it. Record the GPU model and FFmpeg version with results.

### Updating champion art and queues

Run `./scripts/portraits.ps1 -Patch 16.24.1` with the desired Data Dragon version. Check the generated roster and all six sprite sheets together, review any layout changes in `src/catalog.rs` and run the catalog tests. Update queue labels against [Riot's queue list](https://static.developer.riotgames.com/docs/lol/queues.json). Keep unknown modes distinguishable from ranked queues.

### Before opening a pull request

Use short-lived branches such as feat/assist-window, fix/obs-reconnect or docs/setup. Keep one purpose per pull request. Commit Cargo.lock with dependency changes and review new packages, licences and build scripts.

```powershell
cargo install cargo-audit --locked --version 0.23.0
./scripts/ffmpeg.ps1
cargo fmt --all
./scripts/check.ps1
git diff --check
git status --short
```

Stage explicit paths and review `git diff --cached`. Use a Conventional Commit subject like `fix(obs): handle a restarted replay buffer`. Use the same format for the PR title. Push your topic branch with `git push -u origin HEAD` and open a PR with `v1.6.4` as the base. Include test evidence, sanitised screenshots for UI changes and migration notes for storage changes. Use a merge commit.

Keep topic history linear. The required **version-source** check normally rejects new merge commits and accepts merges inherited from the target branch. GitHub blocks force pushes. If your topic needs an update, start a fresh branch from the version tip and cherry-pick your commits.

Hooks check whitespace, common private file names, formatting and commit subjects. Pre-push blocks writes to master/main and runs Clippy and fast tests. Hooks are local guardrails. CI runs the full checks and builds an installer. See [repository rules](RELEASING.md).

## Preview your local branch

1. Check out the branch in Git and save your edits. Review the checkout, including Cargo configuration and build scripts, before running it. Use a standard Windows account.
2. In an installed or release build, open **Settings → Developer tools**. Paste the absolute path to the repository root, then choose **Check branch**. Linked worktrees are supported. A detached HEAD needs a local branch.
3. Confirm the branch and choose **Open development build**. Leave the checkout on that branch while Cargo builds. The launcher runs `cargo run --locked --bin riftclips` in that folder without fetching, switching branches or creating commits. The first build can take several minutes.
4. Look for **Development** and the branch name in the sidebar. Use **Quit RiftClips** in the development window or tray before rebuilding. Closing the window can leave it running. If the build fails, repeat the Cargo command in a terminal for diagnostics.

Current debug builds share one development profile across branches, with separate settings, OBS credential and app lock. New profiles default to `%USERPROFILE%\Videos\RiftClips Dev`. Check the saved library path before testing, and quit the installed app while testing OBS. Older checkouts control their own settings and may use the production profile. You can also run the Cargo command directly without installing RiftClips.

## Where to change things

| Module | Responsibility |
| --- | --- |
| main | Single instance lock, startup and native viewport |
| ui | egui pages, tray, settings draft and thumbnail cache |
| worker | Capture state, bounded work queues, rank polling and shutdown |
| league | Local HTTPS, live snapshots and League client access |
| rank, overlay | Rank selection, visible-player averages and embedded OBS browser source |
| events | Player identity, event classification, deduplication and timed jobs |
| obs | OBS v5 authentication, requests and output events |
| replay, audio | Lightweight capture, replay buffering, process audio and mixing |
| banners, tft | Local OCR and TFT match results |
| media | Library scan, FFmpeg, safe output naming and Explorer |
| media/highlights, media/annotation, media/removal | Reel assembly, annotations and library deletion |
| catalog | Champion artwork and queue labels |
| development, updater | Local branch preview and release checks |
| config | Validated settings, atomic writes and Credential Manager |

Keep network and media work off the UI thread. Send commands through Task or Work and return Update messages. Capture polls about every 750 ms. After a trigger the tracker waits for the after-window before requesting a replay. The media worker trims the tail of that replay. After 15 seconds without game data and once pending jobs finish, capture releases its buffer.

**Adding an event** — append to EVENTS and the corresponding defaults in events.rs. Keep existing names stable because they are settings keys and appear in filenames. Return the matching index from classify. Test a positive event, another player's event, repeated IDs and late arrival. Verify the automatic settings row and library filter. Preserve the kill range used by multikill merging.

**Adding a setting** — extend Settings and Default, validate ranges in config.rs, expose the draft in ui.rs and test loading older JSON. Keep secrets out of serialised structures and error messages.

**Artwork** — edit assets/mark.svg using filled paths in the existing 64-unit view box. Run `powershell -NoProfile -File scripts/art.ps1` to rebuild the PNG, multi-size ICO and NSIS bitmap.

## GPU compatibility

After running `./scripts/ffmpeg.ps1`, run `./scripts/gpu-matrix.ps1 | Format-Table`. Pass `-Encoder nvenc` or `-Encoder amf` for one vendor. Each row tests a short synthetic H.264 encode and software decode at a supported resolution and frame rate. A missing vendor normally reports False. Record the GPU, driver and failing rows. Verify sustained capture, HDR and frame pacing separately in a practice game.

## Test layers

- `cargo test --release --locked` runs deterministic cases including loopback WebSocket simulations.
- `./scripts/check.ps1` adds formatting, strict Clippy, media integration tests, banner recognition and RustSec audit. Install English OCR in Windows and run `./scripts/ffmpeg.ps1` in the same PowerShell session first. Audit needs network access. Treat warnings as review items.
- Follow the [release checklist](RELEASING.md) for changes affecting OBS, League, installation or tray behaviour. Never commit real client payloads or recordings.
