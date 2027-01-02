<p align="center">
  <img src="assets/mark.png" width="80" alt="">
</p>

<h1 align="center">RiftClips</h1>

<p align="center"><strong>Automatic game highlights for Windows</strong></p>

<p align="center">
  <a href="https://github.com/Timmsy1998/RiftClips/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/Timmsy1998/RiftClips?style=flat-square&amp;label=Release&amp;labelColor=15171D&amp;color=BFF872"></a>
  <a href="https://github.com/Timmsy1998/RiftClips/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/Timmsy1998/RiftClips/total?style=flat-square&amp;label=Downloads&amp;labelColor=15171D&amp;color=BFF872"></a>
  <a href="https://github.com/Timmsy1998/RiftClips/stargazers"><img alt="Stars" src="https://img.shields.io/github/stars/Timmsy1998/RiftClips?style=flat-square&amp;label=Stars&amp;labelColor=15171D&amp;color=F3F4EF"></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/github/license/Timmsy1998/RiftClips?style=flat-square&amp;label=License&amp;labelColor=15171D&amp;color=F3F4EF"></a>
</p>

<p align="center">
  <a href="https://github.com/Timmsy1998/RiftClips/releases/latest"><strong>Download RiftClips for Windows x64</strong></a> ·
  <a href="#save-your-first-highlight">First clip</a> ·
  <a href="#dashboard">Dashboard</a> ·
  <a href="#performance-and-storage">Benchmarks</a> ·
  <a href="#troubleshooting">Help</a>
</p>

The best part of a Baron steal is often the ten seconds before it. RiftClips keeps a short replay buffer so you can save the setup, the steal and the escape without recording the entire match.

Choose the plays you care about in **League of Legends**. After the game, open a fight from the dashboard, trim it and paste an MP4 into Discord. Your recordings stay on your PC until you share them.

![Dashboard performance graph for ten sample matches, with six wins, four losses and a two-game winning streak](docs/performance.png)

*RiftClips 1.6.1 preview with sample results. Switch between win rate, KDA and CS per minute.*

## Install RiftClips

1. Open the [latest release](https://github.com/Timmsy1998/RiftClips/releases/latest) and expand **Assets**.
   - **Installer** (recommended) — Run the file ending in `-windows-x64.exe` to install for your Windows account.
   - **Portable** — Extract the file ending in `-portable-x64.zip` and keep the `media` folder beside the app.
2. Open **Settings** and check **Library**. Clips go to `%USERPROFILE%\Videos\League of Legends` by default.
3. Choose **Lightweight Recorder** or **OBS Replay Buffer** and click **Save settings**.

Both packages include FFmpeg, FFplay and the CPU runtime for Coach. With default settings RiftClips automatically downloads a 2.5 GB model from Hugging Face when idle on first launch. The standalone `riftclips.exe` needs your own FFmpeg installation and the matching `media` folder for fallback playback.

## Choose how to record

| What do you want to capture? | Recording mode | Requirements |
| --- | --- | --- |
| The game window and game audio without OBS | [Lightweight recording](#lightweight-recording) | Windows 11 and a compatible NVIDIA, AMD or Intel GPU |
| An OBS scene with your choice of audio sources and overlays | [OBS Replay Buffer](#obs-replay-buffer) | [OBS Studio](https://obsproject.com/download) with WebSocket v5 |

**Other games** · Lightweight has experimental support for Teamfight Tactics, Valorant and Rainbow Six Siege. Valorant and Siege need optional local text recognition (OCR) for automatic highlights. You can still record whole window sessions, including menus, with OCR off. [Check the supported events for each game](EVENTS.md).

## Save your first highlight

1. Start a League **Practice Tool** game. Keep the game visible. If you use OBS, [connect it first](#obs-replay-buffer).
2. Click **Save test clip** in Settings. Wait about eight seconds, then play the thumbnail in **Clips**. Check that you can hear the game.
3. Open **Capture events**. Try a kill with **15 seconds before** and **5 seconds after**. Save your settings and leave RiftClips running.

**Change settings between games.** Saving restarts detection and clears pending clips. Closing the window normally leaves RiftClips running in the tray. Right-click the tray icon to quit. You can change both tray and startup behaviour in **Settings → Windows**.

<details>
<summary>Clip timing, fights, assists and close escapes</summary>

### Fine-tune League highlights

RiftClips skips events that happened before it started watching. You can keep up to 75 seconds before and 30 seconds after an event, with a total of 1–90 seconds. Available footage and video keyframes affect the final length.

In **Events**, set the seconds to keep before and after each play. Nearby combat clips merge while pending if the replay buffer can hold both windows. **Dynamic clip length** follows related combat back through plays up to 12 seconds apart and keeps at least five seconds after the trigger. Allow up to 90 seconds of replay history for longer fights.

- **Fight** looks for your kills, deaths or assists involving two different victims within 12 seconds.
- **Include allied objective captures** applies your enabled dragon, Baron, Herald, turret and inhibitor rules to teammates. Steals stay personal.
- **Shutdown** estimates a broken streak of at least three kills. The live feed does not provide gold bounties.
- **Comeback** looks for two kills or assists in 20 seconds without dying that cut a deficit of at least five kills by two or more. It counts kills attributed to known players.
- **Close escape** looks for a drop from at least 25% health to 10% or less within three seconds. The marker appears after five seconds alive without a further observed health drop. Missing health or a gap over three seconds cancels detection.

These signals use the local game feed. They can miss plays between samples. Enable individual rules to save separate clips, or use the markers in full-match recordings.

</details>

## Dashboard

Open **Dashboard** with **Ctrl+Home**. Pick a match to watch its highlights in order or open the full recording. If no results are available yet, you'll see recent recordings.

Select the recording status in the sidebar to open **Recording health**. Check free space on the library drive and, while Lightweight is active, the buffer length, last video activity, pending clips and audio warnings. For OBS audio levels and frame statistics, open OBS.

**This session** summarises completed League games since you opened RiftClips, including win rate, KDA and the current streak. **Personal records** links to the best saved games by kills, assists, KDA and CS per minute. Ties favour the most recent match. KDA divides kills plus assists by at least one death.

Star a recording to protect it from automatic cleanup. Select **Favourites** to see starred clips and matches together. Select it again to return to history.

**Match history** covers the whole library. Choose **Last 10**, **Last 20** or **All saved**. Each completed game with a known result counts once, even if you saved ten clips. Deleting its last recording removes it from the graph. Older games appear on the left. The graph groups longer histories into up to 20 bars. Missing CS readings are skipped.

**Ranked progress** starts when you opt in. Set **League folder**, enable **Track Solo/Duo and Flex LP** and save. With the League client open, select **Remember account** on Dashboard. Compare the first and latest readings over 7 or 30 calendar days, including division changes. Each account and queue has its own history. [How to remove an account](#privacy-and-settings).

## Review a League match

Coach and local AI start with RiftClips by default. Use **Settings → Coaching** to turn either off or remove the downloaded model. The last five confirmed matches are kept locally by default. Open **Dashboard → Coach** to review a decision, correct the role or jump to a verified recording. Recording is optional. Public reference updates are off by default.

See [Coach setup and evaluation](COACHING.md) for the offline sample, privacy controls, automatic AI setup and current limitations.

## Find and share clips

| Action | Shortcut |
| --- | --- |
| Search by champion, queue or date | Ctrl+F |
| Clips / Full matches | Ctrl+1 / Ctrl+2 |
| Capture events / Settings | Ctrl+3 / Ctrl+4 |
| Save pending settings | Ctrl+S |
| Pause / skip five seconds | Space / Left or Right |
| Mute / fullscreen / leave fullscreen or close | M / F / Esc |

Click a thumbnail to open the player. Hover over the timeline or pause while dragging to preview a frame. Release to seek. Use **Edit** to trim. Playback loops by default. Turn it off under **Edit → Playback**.

In **Edit → Review**, use **Previous death** and **Next death** to select a recorded death. **Review lead-up** pauses up to ten seconds before it. Choose a category to save it as a local timestamped note. Choosing another category replaces the preset note at that marker. Categories share the limit of 64 bookmarks per recording.

**Copy for Discord** makes a local MP4 and puts the file on your clipboard. Listen to the first audio track before pasting it into chat, especially if you recorded voice comms.

<details>
<summary>Separate audio tracks, Discord limits and watermarks</summary>

- Under **Edit** > **Audio**, adjust levels, mute or solo tracks and inspect waveforms. **Save clip** keeps separate tracks in order, including muted tracks as silence. Enable **Mix to one stereo track** to combine tracks instead. Each mode remembers its own mutes. Preview plays the original audio. Muting a source does not remove it from an existing full mix on track 1.
- Use **Folder** to open files in Explorer and **Refresh** after moving files.
- **Discord watermark** adds a dark-backed label, outlined text or a transparent PNG to Discord copies only. Choose a corner, size and opacity or select **Off**. The default top left keeps the minimap clear. Keep the selected local PNG in place (up to 2048 × 2048 and 4 MiB). Replacing it changes future exports, including automatic copies.
- In **Settings**, choose **Free**, **Nitro Classic** or **Nitro** for Discord copies. RiftClips tries lower resolutions if needed. Automatic preparation creates copies without changing your clipboard.

If Windows can't play a recording, RiftClips retries in FFplay. Use **Space** to pause, the arrow keys to seek, **F** for fullscreen and **Q** to close.

</details>

## Performance and storage

### RiftClips export benchmark

**A 30-second clip took 52 ms to remux on average.** Copying the original streams into MP4 took **96% less time** and used **93% less peak memory** than encoding the same footage again in software.

If you only need a different file format, right-click a compatible recording and choose **Remux to MP4**. The original video and audio keep their quality.

| FFmpeg operation | Mean elapsed | Mean CPU time | Mean peak working set |
| --- | ---: | ---: | ---: |
| Copy streams into MP4 | 0.052 s | 0.053 s | 21.1 MiB |
| Re-encode H.264 and AAC in software | 1.43 s | 10.42 s | 308.1 MiB |

Five runs per operation after warm-up on a Ryzen 5 9600X, using synthetic 720p30 footage. CPU time adds up across cores. Memory is the average of each run's peak resident memory. These figures cover **FFmpeg during export only**. Live capture, GPU load and overall RiftClips memory use depend on your setup.

<details>
<summary>Reproduce the export benchmark</summary>

Windows x64, FFmpeg 9.1 Essentials. Run in an empty folder with the bundled FFmpeg on your path. Generate the input once, then alternate the last two commands for one warm-up pair and five measured pairs.

```powershell
ffmpeg -v error -y -f lavfi -i testsrc2=size=1280x720:rate=30 -f lavfi -i sine=frequency=440:sample_rate=48000 -t 30 -c:v libx264 -preset veryfast -b:v 4M -ac 2 -c:a aac -b:a 128k in.mkv
ffmpeg -v error -y -i in.mkv -c copy copy.mp4
ffmpeg -v error -y -i in.mkv -c:v libx264 -preset veryfast -crf 18 -c:a aac encode.mp4
```

Time each process from launch through exit. Read kernel plus user time with Windows `GetProcessTimes` and peak working set with `GetProcessMemoryInfo`. The highest recorded peaks were 21.11 MiB and 308.30 MiB respectively. The source is a moving test pattern and tone, so file sizes and encode times will vary with real games.

</details>

### League of Legends recording performance

The [March 2026 League benchmark](https://www.ascent.gg/compare/ascent-vs-medal) measured game FPS on Summoner's Rift at 1080p with maximum graphics and no FPS cap. The test PC had a Ryzen 5 5600X, RTX 3070 and 16 GB of RAM. Each result averages [three five-minute runs in FrameView](https://www.ascent.gg/blog/best-game-recorder-no-fps-drop).

| Recorder | Average game FPS | FPS lost | Drop from baseline |
| --- | ---: | ---: | ---: |
| Recording off | 342 | 0 | 0% |
| Ascent | 339 | 3 | 0.9% |
| Medal | 318 | 24 | 7.0% |

The League benchmark excludes RiftClips and [Outplayed with Overwolf](https://www.ascent.gg/compare/ascent-vs-outplayed). Export speed can't predict the FPS cost of recording a match.

### Encoding and storage

Use **Benchmark encoders** in Lightweight Recorder settings to compare hardware encoders with synthetic video at the selected resolution, frame rate and bitrate. Each result includes startup time for a 120-frame run. Game performance can differ.

| Lightweight preset | Video bitrate | Approximate disk space per hour |
| --- | ---: | ---: |
| Compact | 2 Mbps | 1 GB |
| Balanced (default) | 4 Mbps | 2 GB |
| High | 5 Mbps | 2.5 GB |

Allow the same space again for finalising a full match. Extra audio tracks also take space. During capture, the replay buffer holds up to 94 seconds or 64 MiB of compressed video, whichever comes first. Audio, pending saves and other app memory are additional.

<details>
<summary>File compatibility, AV1 and free space checks</summary>

Right-click a recording and select **Remux to MP4** or **Remux to MKV** to copy all streams without re-encoding. If a track is incompatible, the conversion fails and the source stays intact. **Encode AV1 copy…** creates an MKV with hardware-encoded AV1 video and the original audio tracks. AV1 is available for saved recordings only.

RiftClips checks for 1 GiB of headroom during full-match capture and FFmpeg processing. Full-match capture also budgets for the final copy. Keep space available on both the recording and Windows temporary drives. OBS manages its own recording files.

</details>

## Recorder setup

### Lightweight recording

Start with **720p at 30 fps** and **Balanced**. The recorder tries NVIDIA, AMD and Intel Quick Sync in order. Choose **Require Intel Quick Sync** to restrict it to Intel. H.264 is the default. HEVC requires compatible hardware and playback support.

<details>
<summary>Microphones, game audio and separate tracks</summary>

Game audio stays on and may include in-game voice chat. Check consent before recording conversations.

Choose **Add source** for your default microphone or an app such as Discord. You can add up to four extras. Open each app before recording. RiftClips saves its executable path locally and captures its process tree. If an update changes the path, remove and add the app again.

With **Keep separate tracks for editing**, track 1 contains the full mix, track 2 the game, then one track per extra source in selection order. Discord copies use the full mix.

**Audio devices.** Use **Refresh devices** after connecting hardware. Add a Windows input or output by name. Named devices stay bound to their Windows ID. An output includes all playback on that device and may duplicate game sound or include private calls.

</details>

<details>
<summary>Full matches, resolution and HDR</summary>

**Record full matches** is off by default. In Lightweight mode it saves the detected game as an MKV beside its clips. Turn off **Save event clips too** to keep only the match. Disabling full matches restores normal event clipping. Upgrading with automatic capture off leaves all event triggers unchecked. Allow about 2 GB per hour and the same again for finalising. Changing settings or restarting capture creates separate parts. OBS users manage long recordings in OBS.

Under **Settings → Recording & paths → Lightweight Recorder**, select 540p, 720p, 1080p or 1440p and 24, 30 or 60 fps for both highlights and full matches. The default is **720p at 30 fps**. Higher resolutions and frame rates increase processing load, especially with HDR, and share the same bitrate budget.

With Windows HDR enabled, Lightweight recording tone maps the game to SDR before adding the rank overlay. This uses extra CPU. If Windows HDR is on and the driver misses detection, enable **Force HDR tone mapping** in Lightweight settings and save. Leave it unchecked for automatic detection. When Windows cannot report SDR brightness on HDR displays, RiftClips assumes 200 nits. Restart recording after changing HDR, adjusting SDR brightness or moving the game to another display. Existing clips and OBS recordings are unchanged.

</details>

### OBS Replay Buffer

**Connect OBS to RiftClips**

1. In OBS, open **Tools → WebSocket Server Settings**. Enable the server and authentication. Keep access restricted to your PC. The default port is `4455`.
2. In RiftClips, select **OBS Replay Buffer** and choose **Import from OBS**, or enter the port and password yourself.
3. Click **Save settings**, then **Check connection**.

<details>
<summary><strong>Already have a scene? Configure it manually instead</strong></summary>

1. In OBS, choose a scene that shows your League game. Check the preview and audio mixer for anything you want to keep private.
2. Under **Settings → Output**, choose MKV or MP4 and a recording folder separate from your RiftClips library.
3. Enable **Replay Buffer**, set it to 90 seconds and allow enough memory for your bitrate.

</details>

<details>
<summary>Create a new OBS scene</summary>

1. Use a recent OBS Studio for Windows with Browser Source and Window Capture installed. Stop all OBS outputs.
2. Click **Create OBS profile and scene**. RiftClips switches to a new profile and adds a scene to your current collection with League window audio, a 90-second replay buffer and the rank overlay if enabled.
3. Restart OBS. In Practice Tool, check the recording folder, preview and mixer. Global desktop and microphone sources stay as configured. Mute unwanted devices to avoid duplicate audio or recording private conversations.

Existing names block setup. If setup stops partway through, check the new profile and scene before retrying. You can switch back using the OBS Profile menu and scene list.

</details>

### Optional rank overlay

For Lightweight capture, set **League folder**, enable **Show my rank in the bottom-left of game clips** and save. The card becomes part of new recordings, including shared copies. It stays hidden until the League client provides rank data. Browser previews show the OBS layout.

<details>
<summary>Show the rank overlay in OBS</summary>

Set **League folder**, enable **Show my rank in OBS** and save. Click **Sample** for a preview with example data or **Live preview** to check your rank. With OBS idle and connected, click **Add to OBS** for the current scene. To add it manually, create a **Browser** source, set the size to **460 × 128** and paste `http://127.0.0.1:17846/rank`. Keep RiftClips and the League client running. Only one copy of RiftClips can serve the overlay at a time.

![Example OBS rank overlay showing Emerald II, 67 LP and a Platinum I lobby average](assets/overlay-preview.png)

Ranked Flex shows Flex rank. Other modes show Solo/Duo. The optional lobby average counts at least two ranked players with visible names during a game. RiftClips checks the client every ten seconds. Only display fields are available on the local browser endpoint. Anyone on this PC can read them while enabled. The display hides when rank data is unavailable. For a plain text source, use **Copy text file path** with **Text (GDI+) → Read from file**.

</details>

## Troubleshooting

If the checks below don't help, [search existing issues](https://github.com/Timmsy1998/RiftClips/issues) or [report a bug](https://github.com/Timmsy1998/RiftClips/issues/new). Include your RiftClips version, Windows version, recording mode and steps to reproduce. Leave out personal details, OBS credentials and the League lockfile. [Report security issues privately](SECURITY.md).

| Problem | What to check |
| --- | --- |
| Test clip button is disabled | Save your recording choice first. |
| Lightweight capture won’t start | Open a practice game and check your GPU drivers. Run `ffmpeg -hide_banner -h filter=gfxcapture` and `ffmpeg -hide_banner -encoders` from the FFmpeg folder in CMD. Look for `gfxcapture` and `h264_amf` (AMD), `h264_nvenc` (NVIDIA) or `h264_qsv` (Intel). For HEVC, look for the corresponding `hevc_` encoder. |
| OBS won’t connect | Open OBS, check that the WebSocket server is enabled, then import the settings again, save and check the connection. |
| Ranked games appear as Classic | Set **League folder** and enable **Read exact queue from the local League client at match start** before your next match. Otherwise RiftClips uses the available game mode. Test clips use live match details when available. Date-only recordings appear under **Ungrouped clips** because no match details were saved. |
| Disk space is running low | Check both your library and the OBS recording folder. OBS keeps full replays after RiftClips trims them. |

## Privacy and settings

RiftClips connects to OBS and League on your PC. Exact queue lookup, rank overlays, LP tracking and TFT result lookup read the local League client lockfile. Never share that file or your OBS configuration.

Saved accounts use only the local League client. RiftClips stores up to 16 accounts in `%LOCALAPPDATA%\RiftClips-Rust\riot-accounts.json`. Each entry contains a PUUID hash to recognise renames, the last known name, icon when available, last seen date and first and last LP readings for up to 30 observed days per queue. Turning off tracking pauses updates. To delete an entry and its history, select it on Dashboard and confirm **Remove**. This leaves recordings intact.

Settings and rank text live in `%LOCALAPPDATA%\RiftClips-Rust`. The OBS password is stored separately in Windows Credential Manager under `RiftClips-Rust`. To reset settings, quit RiftClips from the tray and rename `settings.json` to `settings.backup.json`. Uninstalling leaves clips, settings and credentials in place.

## Updates

Releases are unsigned. Keep Windows security checks enabled. RiftClips checks GitHub daily by default. You can turn checks off in Settings.

<details>
<summary>Windows startup, installer updates and portable copies</summary>

Release builds register the current executable for your Windows account on first launch, including upgrades and portable copies. Windows opens RiftClips at your next sign-in. Before moving a portable copy, turn off startup and save, then enable it from the new location. Development builds leave Windows startup alone. These settings are independent of LeagueRPC.

RiftClips checks [GitHub Releases](https://github.com/Timmsy1998/RiftClips/releases/latest) at startup and every 24 hours while running. To turn this off, clear the automatic update checkbox in **Settings** and click **Save settings**. **Check for updates** runs a check on demand.

- **Installed app** — RiftClips downloads newer stable installers in the background. After your game, select **Update available → Quit and open setup** and follow the Windows prompts. Finish saving clips and settings first.
- **Portable ZIP or standalone app** — Select **GitHub Releases** in Settings and download the matching package. Quit from the tray before replacing your copy.

Update checks contact GitHub without sending clips, settings or League account details. RiftClips verifies the installer against the size and SHA-256 digest published by GitHub. Releases are currently unsigned. Keep Windows security checks enabled.

</details>

## LeagueRPC by Haze

RiftClips integrates [LeagueRPC](https://leaguerpc.app/), developed and maintained by [Haze](https://haze.sh/) ([GitHub profile](https://github.com/Its-Haze)). The Discord presence engine and customization editor are Haze’s [LeagueRPC project](https://github.com/Its-Haze/league-rpc). See [its MIT license](LICENSE-LeagueRPC).

<details>
<summary>Discord presence, privacy and LeagueRPC updates</summary>

In release builds **Settings → Discord** starts the official Windows companion by default, including on upgrade. The first download requires GitHub access. Windows may ask you to confirm launch. The first-run wizard lets you opt out before downloading. Debug builds default to off.

- **Customize presence** opens Haze’s editor. Choose League and TFT artwork, badges, application presets, custom images and text for each phase from lobby to spectating. New profiles start with rank, stats and profile icons off. Existing profiles keep their choices.
- Discord may show your client status, queue, champion, game activity and custom text according to your settings. Review Discord activity privacy and avoid sensitive text or private image links. LeagueRPC runs independently and reads local game data. It receives no clips, audio or OBS credentials from RiftClips.
- Use the LeagueRPC tray icon to **pause or quit** sharing immediately. Closing RiftClips or disabling future launches leaves a running companion open. If you use LeagueRPC’s own Windows startup setting, manage it from its tray. RiftClips leaves that installation in control.
- Automatic LeagueRPC updates run on startup and every 12 hours while enabled. A manual check is also available. A verified update takes effect on the next LeagueRPC launch. To apply it now, quit LeagueRPC from its tray and choose **Customize presence**. The companion also has its own update controls.

For maintainers, `src/rpc/release.json` pins the first-install fallback. The daily LeagueRPC workflow on master checks Haze’s stable releases, verifies the signed digest and prepares a review branch against the latest version branch. If Actions cannot open a PR, use the job summary link. Review upstream profile migrations, the hidden launch flag and native editor before merging. Runtime checks work independently of that workflow and RiftClips releases.

</details>

## About RiftClips

RiftClips is a native Rust app built with egui and eframe. Press **Ctrl+5** and open **Developer** to see the tech stack and Timmsy Shoutouts.

![Developer tab with James Timms, ASH Esports and the technology behind the interface, recording and playback](docs/about.png)

The Developer tab checks GitHub for the developer photo when opened, at most once every five minutes while visible. It sends no account or recording details. The bundled portrait and [ASH Esports logo](https://www.ashesports.co.uk/logo.png) work offline. Links open in your browser.

## Development

See [building and contributing](CONTRIBUTING.md), [packaging and releases](RELEASING.md) and [security reporting](SECURITY.md). With the build prerequisites installed, run `dev.cmd` from the repository in CMD. The debug build uses separate settings and credentials under `RiftClips-Rust-Dev` and defaults to `%USERPROFILE%\Videos\RiftClips Dev` for new profiles. Check the saved library path when switching branches. Quit other instances before recording.

## Licence and credits

Original RiftClips code and artwork are under [MIT](LICENSE). Third-party software retains its own licences. The [ASH Esports](https://ashesports.co.uk) logo and [developer portrait](https://github.com/Timmsy1998) belong to their respective owners and are excluded from the MIT licence. The bundled [Riot CA certificate](https://static.developer.riotgames.com/docs/lol/riotgames.pem) is used for [local League API verification](https://developer.riotgames.com/docs/lol#game-client-api). Champion names and portraits from [Data Dragon](https://developer.riotgames.com/docs/lol#data-dragon) and [queue data](https://static.developer.riotgames.com/docs/lol/queues.json) belong to Riot Games and are excluded from the MIT licence.

RiftClips isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc. OBS and Discord do not endorse RiftClips.

### Bundled software

RiftClips code is MIT licensed. Packages include [llama.cpp b13918](https://github.com/ggml-org/llama.cpp/releases/tag/b13918) under MIT. See the included llama-LICENSE.txt and licence notices in the runtime archive. The installer and portable ZIP include separate, unmodified [FFmpeg and FFplay 9.1 Essentials executables](https://github.com/GyanD/codexffmpeg/releases/tag/9.1) under GPLv3. See [FFmpeg source](https://github.com/FFmpeg/FFmpeg/tree/74e4393595), `media/LICENSE` and `media/README.txt` for the licence and build details.
