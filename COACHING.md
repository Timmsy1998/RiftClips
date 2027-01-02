# Post-game coaching

## Local evaluation

Build on Windows using [the development prerequisites](CONTRIBUTING.md). Coach and local AI default to on. Saved choices take precedence. Change either in **Settings → Coaching** at any time. Keep RiftClips open through the end of a Summoner’s Rift match. Full-match recording is optional. On **Dashboard**, select a completed match and expand **Coach**. Use **Correct role** if League reported the wrong position. **Watch moment** opens the existing player with 15 seconds of lead-in when the full interval maps to verified footage.

To evaluate without League, use a fresh PowerShell session in a disposable Windows test profile. Close League and RiftClips first. The test creates a new temporary directory, enables offline coaching there and saves a synthetic review. The environment changes redirect profile paths for this shell only. They do not isolate Windows credentials, startup settings or running services. Skip integrations and startup registration. Exit the app and shell after testing.

```powershell
cargo build --release --locked
if ($LASTEXITCODE) { throw 'Build failed' }
$env:RIFTCLIPS_COACH_PREVIEW = Join-Path ([System.IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
cargo test --release --locked preview_coach
if ($LASTEXITCODE) { throw 'Preview failed' }
$env:LOCALAPPDATA = $env:RIFTCLIPS_COACH_PREVIEW
$env:USERPROFILE = $env:LOCALAPPDATA
& .\target\release\riftclips.exe
```

In the Skarner jungle example, death at 19:42 overlaps an enemy dragon at 20:06. His team also took Baron at 19:50. Skarner is observed alive again at 20:16. The feed cannot show whether a contest was possible or whether the death cost dragon. Review what the team could gain for the risk. If no trade was available, look for an earlier exit. Compare overlapping deaths per enemy take with known status in similar games. This preview has no footage. The mapping test checks 19:27 on a covered timeline.

## Data and controls

The recorder can pass existing public game observations through a bounded queue. Without that feed the coach samples the verified local League service. Collection needs a game identity and positive end evidence. A disconnect, timeout, process exit or lost session cannot unlock a review. Lost observations can leave gaps or prevent a review entirely. Short matches can be excluded. If nothing appears, check that the League client stayed available, the mode was supported and the coach saw the end. Do not try to recover a result by editing the history.

Release builds use `%LOCALAPPDATA%\RiftClips-Rust`. Debug builds use `RiftClips-Rust-Dev`. Treat these files as private local data. They are not encrypted.

* `coach-settings.json` stores preferences. Turning coaching off leaves saved history and media intact.
* `coach-history-v1.json` holds completed observations, match and video references and a hashed account identifier. A hash can still link activity. Keep 1–10 recent matches, initially 5. Reducing the limit can discard older reviews. **Delete coaching history** clears reviews and their trends after confirmation. It leaves recordings alone.
* `coach-sources-v1.json` contains versioned public reference data. Close the app before manually removing this cache or your own HTML export. Model removal is separate.
* If a video was moved, replaced, missed during capture or split across a gap, check the library manually. The coach does no computer vision. A scoreboard cannot prove positioning, intent, cooldowns, pathing or wave state.

## Optional public references

Enable **Refresh public references after play** for idle requests. **Refresh sources** requests the selected match’s references subject to cache and retry limits. Sites can see your IP address and requested champion, filters or patch. RiftClips sends no account names, logs, clips or coaching history. Source failures leave local analysis usable. Stale data is labelled. Missing or mismatched filters can leave a comparison unavailable.

* [OneTricks](https://www.onetricks.gg/champions/builds/Skarner) describes specialist habits. The direct smoke request hit a 429 checkpoint. Do not bypass access restrictions. If authorised and normally accessible, open the champion page in an isolated browser profile outside gameplay. Select the correct role and patch. Copy the rendered document element’s outer HTML from the Elements inspector into a UTF-8 file named `OneTricks.html` in the data folder, under 4 MB. Check it contains no personal data. Click **Import OneTricks HTML** on that review. The parser reads markup without running scripts. Delete the export after use. This workflow needs manual rendering for JavaScript-only pages.
* [LoLalytics](https://lolalytics.com/lol/skarner/build/) describes a ranked population. The Skarner jungle page parsed in a live smoke test. A bracket baseline and total champion games cannot establish a particular purchase’s effect or sample size. Players already ahead can afford more expensive completions. Specialist and population samples can overlap.
* [Riot patch notes](https://www.leagueoflegends.com/en-gb/news/tags/patch-notes/) supply official change context. The index and 26.24 article parsed for game version 16.24. Verify dates for mid-patch changes. Unknown timing cannot support a decision. Historical matches can lack archived references. A successful smoke test covers only the inspected markup and filters.

## Local AI and licences

Coach starts with RiftClips. The installer and portable package include the unmodified [llama.cpp b13918](https://github.com/ggml-org/llama.cpp/releases/tag/b13918) Windows CPU archive (MIT). Standalone builds download it from GitHub when missing. Selecting Vulkan downloads the matching GPU build from GitHub. Driver support is required and Vulkan remains unverified. RiftClips checks the pinned archive digest before extracting the runtime into a temporary directory for each inference. Only post-game selection launches the child process.

On first idle launch, RiftClips downloads [Qwen3-4B Q4_K_M](https://huggingface.co/Qwen/Qwen3-4B-GGUF) (Apache-2.0, 2,497,280,256 bytes) from Hugging Face and its file delivery infrastructure. Download servers receive your IP address. No match information is included. The revision is pinned and SHA-256 must match `7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5`. Interrupted downloads can resume from a private .part file. Allow 2.5 GB for the model, up to 5 GB total while resuming, plus the 1 GiB reserve for recordings. Rules work offline throughout setup. Retry a failed transfer in **Settings → Coaching** or relaunch. Switch **Use local AI to choose a focus and drill** off to stop setup and inference. **Remove model** also disables AI and removes the complete or partial weights. Uninstalling keeps profile data.

**Choose focus locally** requests a fresh selection. The model selects evidence and action IDs from a restricted vocabulary. Rust supplies the facts, alternatives and drills. Unexpected output, a timeout, missing runtime or verification failure leaves the rules-based review available. Check the runtime location, free space and model status before retrying. No hosted inference or training is involved. Local tools able to inspect process command lines may see the evidence prompt during inference. A real CPU test completed a valid selection in about 8 seconds on the evaluation PC. This verifies execution only.

## Validation and expert review

```powershell
./scripts/llama.ps1
$env:RIFTCLIPS_COACH_RUNTIME_TEST = (Resolve-Path target\llama-b13918-bin-win-cpu-x64.zip).Path
cargo test --release --locked coach
$env:RIFTCLIPS_COACH_RUNTIME_TEST = $null
if ($LASTEXITCODE) { throw 'Coach tests failed' }
$env:RIFTCLIPS_COACH_MEASURE = '1'
cargo test --release --locked synthetic_cost -- --nocapture --test-threads=1
Remove-Item Env:RIFTCLIPS_COACH_MEASURE
./scripts/ffmpeg.ps1
./scripts/check.ps1
cargo build --release --locked
```

The five base role fixtures matched their exact developer-authored category sets with zero extra or missing categories. Two more assertions check the leading finding for support participation and the supplied Skarner objective example. All 15 expected findings appeared. These checks do not measure unsupported claims in free play.

| Category | Expected and observed |
| --- | ---: |
| Survival | 5 |
| Income | 4 |
| Level | 3 |
| Vision | 1 |
| Participation | 1 |
| Objective availability | 1 |

Independent coaching accuracy is unknown. With permission, have two League reviewers independently mark anonymised moments before seeing the report or final outcome. Record timestamp, role, patch, evidence, possible trade, confidence, an acceptable alternative and reasons to abstain. Adjudicate disagreements against permitted footage. Compare by category and role, counting supported matches, unsupported claims, misses, uncertain cases and reviewed opportunities. Also evaluate advice quality separately from factual accuracy. Keep a held-out set and repeat on patch or parser changes. Never send private footage to third parties without consent.

### Synthetic resource measurements

One warm-up and three trials per mode used 1,800 synthetic three-player frames representing an hour at two-second intervals, processed without real-time delays. The process counters include fixture generation and an inline receiver. Changes below are medians and largest observed deltas from start to finish. Negative values reflect allocator and working-set fluctuations.

| Counter | Off | On |
| --- | ---: | ---: |
| Process CPU time | below 15.625 ms resolution | 15.625 ms |
| Working set, bytes | −290,816 / −278,528 | +1,019,904 / +1,052,672 |
| Private bytes | −471,040 / −4,096 | +1,044,480 / +1,114,112 |
| Process read/write bytes during loop | 0 / 0 | 0 / 0 |

The synthetic preview wrote 10,012 bytes of history and 67 bytes of settings. The loop excludes persistence, network, real recording and inference. It cannot establish physical disk traffic, frame loss, GPU costs or whole-app overhead. For a capture comparison use the same locked release build, disposable library, fixed source, codec, resolution, FPS and warm-up. Repeat identical timed runs three times each with coaching disabled and enabled, separately for Lightweight and OBS. Record process CPU time, working set, private bytes, disk I/O, encode load, dropped frames, save latency, playback and sync. Separate FFmpeg, OBS and model processes. Include a new match during inference and a split recording. Use live accounts or personal footage only with permission.

## Release checklist

- Review [Riot League documentation](https://developer.riotgames.com/docs/lol) and [general policies](https://developer.riotgames.com/policies/general) again before release. Verify product registration and the applicable Developer Portal feature audit and approval. Document local League Client and Live Client endpoints, data flow, retention, optional sources, model behaviour and deletion. Check branding and required disclaimers. No submission is part of local evaluation.
- Verify no current-game review or advice reaches the UI, notifications, overlays, presence or external services. Exercise disconnects, game changes, role corrections, disable, cancellation, deletion, restart and retention.
- Confirm scraper permissions, request budgets, selected filters and parser coverage on current patches. Repeat expert review and hardware checks above. Inspect keyboard navigation, scaling and screen-reader labels on Windows.
- Audit locked dependencies including [scraper](https://crates.io/crates/scraper) (ISC) and Tokio (MIT). Check runtime archive provenance, bundled DLL licences, model licence and required notices before any redistribution. Test the clean Windows installation, CPU and Vulkan separately. Only the CPU runtime is bundled. The model and optional GPU runtime download separately.
