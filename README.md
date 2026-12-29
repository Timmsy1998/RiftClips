<p align="center">
  <img src="assets/mark.png" width="80" alt="">
</p>

<h1 align="center">RiftClips</h1>

<p align="center"><strong>Automatic League of Legends highlights for Windows</strong></p>

<p align="center">
  <a href="https://github.com/Timmsy1998/RiftClips/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/Timmsy1998/RiftClips?style=flat-square&amp;label=Release&amp;labelColor=15171D&amp;color=BFF872"></a>
  <a href="https://github.com/Timmsy1998/RiftClips/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/Timmsy1998/RiftClips/total?style=flat-square&amp;label=Downloads&amp;labelColor=15171D&amp;color=BFF872"></a>
  <a href="https://github.com/Timmsy1998/RiftClips/stargazers"><img alt="Stars" src="https://img.shields.io/github/stars/Timmsy1998/RiftClips?style=flat-square&amp;label=Stars&amp;labelColor=15171D&amp;color=F3F4EF"></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/github/license/Timmsy1998/RiftClips?style=flat-square&amp;label=License&amp;labelColor=15171D&amp;color=F3F4EF"></a>
</p>

<p align="center">
  <a href="https://github.com/Timmsy1998/RiftClips/releases/latest"><strong>Download RiftClips for Windows x64</strong></a> ·
  <a href="#choose-how-to-record">Recording options</a> ·
  <a href="#save-your-first-highlight">First clip</a> ·
  <a href="#troubleshooting">Get help</a>
</p>

Save the whole fight leading up to a Baron steal or a pentakill. Choose which plays trigger a clip and how many seconds to keep on either side. RiftClips saves the video on your PC while you play.

Record with a compatible NVIDIA, AMD or Intel GPU on Windows 11, or use your existing OBS setup. After the game, find a play by champion and use **Copy for Discord** to share it.

## How does RiftClips compare with Medal and Outplayed?

All three apps can save League of Legends highlights automatically on Windows. If you want a full match **and** separate clips, enable **Record full matches** and **Save event clips too** in RiftClips and select your events.

| Recording choice | RiftClips v1.3.0 | Medal | Outplayed |
| --- | --- | --- | --- |
| Automatic triggers | Kills, multikills, deaths, assists, Baron steals and Dragon steals. | [Examples][medal-events] include pentakills, Baron kills and steals, and Dragon kills and steals. | [Examples][outplayed-league] include kills, assists, deaths, ultimates, victories and objective kills. |
| Individual clips | Choose events and set the time before and after each play. Use the built-in recorder or OBS Replay Buffer. | Enable [Auto Clipping][medal-auto] and choose which events to capture. | Choose events in [Highlights][outplayed-modes] and set the time before and after each event. |
| Longer recordings | The [built-in recorder](#lightweight-recording) can record a detected match. | [Automatic session recording][medal-session] runs from game launch to exit. | [Full Match][outplayed-league] follows match boundaries. Full Session runs from game launch to exit. |
| Events during longer recordings | The timeline marks detected plays even with **Save event clips too** off. Turn it on to also save separate clips for enabled events. | [Automatic events become bookmarks][medal-auto] in Full Session Recording. You can still [mark highlights manually][medal-session]. | [Full Match and Full Session][outplayed-modes] can bookmark selected events. |

Checked 26 December 2026 against the linked vendor guides and RiftClips v1.3.0. If game events are unavailable, [Outplayed can fall back to Full Session without automatic bookmarks][outplayed-modes].

[medal-events]: https://support.medal.tv/support/solutions/articles/48001152414
[medal-auto]: https://support.medal.tv/support/solutions/articles/48001167701
[medal-session]: https://support.medal.tv/support/solutions/articles/48001157616
[outplayed-league]: https://outplayed.tv/games/league-of-legends
[outplayed-modes]: https://support.overwolf.com/support/solutions/articles/9000284659-how-to-use-outplayed

## Install RiftClips

1. Open the [latest release](https://github.com/Timmsy1998/RiftClips/releases/latest) and expand **Assets**.
   - **Installer** (recommended) — Run the file ending in `-windows-x64.exe` to install for your Windows account.
   - **Portable** — Extract the file ending in `-portable-x64.zip` and keep the `media` folder beside the app.
2. Both packages include FFmpeg and FFplay. The standalone `riftclips.exe` requires your own FFmpeg installation and lacks the compatibility player without the matching `media` folder.
3. Open **Settings** and use **Browse** to select folders or executables. Check that **Library** points to the folder where you want your clips saved. The default is `%USERPROFILE%\Videos\League of Legends`.

## Choose how to record

| What do you want to capture? | Recording mode | Requirements |
| --- | --- | --- |
| The game window and game audio without OBS | [Lightweight recording](#lightweight-recording) | Windows 11 and a compatible NVIDIA, AMD or Intel GPU |
| An OBS scene with your choice of audio sources and overlays | [OBS Replay Buffer](#obs-replay-buffer) | [OBS Studio](https://obsproject.com/download) with WebSocket v5 |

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

**Create a new scene**

1. Use a recent OBS Studio for Windows with Browser Source and Window Capture installed. Stop all OBS outputs.
2. Click **Create OBS profile and scene**. RiftClips switches to a new profile and adds a scene to your current collection with League window audio, a 90-second replay buffer and the rank overlay if enabled.
3. Restart OBS. In Practice Tool, check the recording folder, preview and mixer. Global desktop and microphone sources stay as configured. Mute unwanted devices to avoid duplicate audio or recording private conversations.

Existing names block setup. If setup stops partway through, check the new profile and scene before retrying. You can switch back using the OBS Profile menu and scene list.

### Lightweight recording

1. Select **Lightweight Recorder**, then click **Save settings**. You can leave OBS closed. At capture startup RiftClips tests NVIDIA, AMD then Intel Quick Sync with a synthetic frame and uses the first working hardware encoder. Select **Require Intel Quick Sync** to use only Intel hardware. H.264 is the default. Choose HEVC for supported hardware and players.
2. Optionally choose **Add source** in Settings to include the default microphone or open applications such as Discord. Select up to four extras, then save. Keep each app open before capture starts. RiftClips stores the selected executable path locally and includes its process tree. If an app update changes its path, remove it and add it again. Enable **Keep separate tracks for editing** to save the full mix on track 1, game audio on track 2 and each extra source on its own track in selection order. Discord copies use the full mix even with separate tracks enabled. Check consent before recording conversations.
3. Start a **Practice Tool** game. Wait until you can see your champion on the map. Keep the game visible. RiftClips captures the League game window and sound from its process tree. Game audio stays on. No additional sources are selected by default. In-game voice chat played by the game may still be audible.

**Audio devices.** Use **Refresh devices** after connecting hardware. Add a Windows input or output by name. Named devices stay bound to their Windows ID. An output includes all playback on that device and may duplicate game sound or include private calls.

**Record full matches** is off by default. In Lightweight mode it saves the detected game as an MKV beside its clips. Turn off **Save event clips too** to keep only the match. Disabling full matches restores normal event clipping. Upgrading with automatic capture off leaves all event triggers unchecked. Allow about 2 GB per hour and the same again for finalising. Changing settings or restarting capture creates separate parts. OBS users manage long recordings in OBS.

Under **Settings → Recording & paths → Lightweight Recorder**, select 540p, 720p, 1080p or 1440p and 24, 30 or 60 fps for both highlights and full matches. The default is **720p at 30 fps**. Higher resolutions and frame rates increase processing load, especially with HDR, and share the same bitrate budget.

Choose **Compact** (2 Mbps) for smaller files, **Balanced** (4 Mbps, default) for everyday recording or **High** (5 Mbps) for more detail in motion. The same preset applies to highlights and full matches. The 2 GB estimate assumes Balanced. Allow roughly 1 GB per hour for Compact or 2.5 GB for High, plus finalisation space. OBS uses its own settings. The built-in recorder runs during detected matches or tests and keeps up to 94 seconds or 64 MiB of compressed video in memory, plus overhead and pending saves. It saves clips without re-encoding. Leave **Prepare Discord copies automatically** off to reduce CPU use.

With Windows HDR enabled, Lightweight recording tone maps the game to SDR before adding the rank overlay. This uses extra CPU. If Windows HDR is on and the driver misses detection, enable **Force HDR tone mapping** in Lightweight settings and save. Leave it unchecked for automatic detection. When Windows cannot report SDR brightness on HDR displays, RiftClips assumes 200 nits. Restart recording after changing HDR, adjusting SDR brightness or moving the game to another display. Existing clips and OBS recordings are unchanged.

## Save your first highlight

1. With your game visible, click **Save test clip** in Settings. Wait about eight seconds, then open **Clips** and click the **thumbnail**. Check the sound too.
2. Open **Capture events**. Choose kills, multikills, deaths, assists or dragon and Baron steals. Set how many seconds to keep before and after each event. For example, 15 seconds before a kill and 5 seconds after gives you roughly 20 seconds of footage.
3. Save your capture settings. Event clipping is always available. Choose individual triggers in **Events**. Leave RiftClips running while you play. Closing the window normally keeps capture running in the system tray. Right-click the tray icon to reopen or quit. In **Settings → Windows**, clear **Start RiftClips with Windows** or **Close to system tray** and click **Save settings** to turn either default off. With tray closing off, closing the window stops recording and quits.

**Change settings between games.** Saving restarts detection and clears pending clips. RiftClips skips events that happened before it started watching. You can keep up to 75 seconds before and 30 seconds after an event, with a total of 1–90 seconds. Clip length depends on available footage and video keyframes.

### Fine-tune League highlights

In **Events**, set the seconds to keep before and after each play. Nearby combat clips merge while pending if the replay buffer can hold both windows. **Dynamic clip length** follows related combat back through plays up to 12 seconds apart and keeps at least five seconds after the trigger. Allow up to 90 seconds of replay history for longer fights.

- **Fight** looks for your kills, deaths or assists involving two different victims within 12 seconds.
- **Include allied objective captures** applies your enabled dragon, Baron, Herald, turret and inhibitor rules to teammates. Steals stay personal.
- **Shutdown** estimates a broken streak of at least three kills. The live feed does not provide gold bounties.
- **Comeback** looks for two kills or assists in 20 seconds without dying that cut a deficit of at least five kills by two or more. It counts kills attributed to known players.
- **Close escape** looks for a drop from at least 25% health to 10% or less within three seconds. The marker appears after five seconds alive without a further observed health drop. Missing health or a gap over three seconds cancels detection.

These signals use the local game feed. They can miss plays between samples. Enable individual rules to save separate clips, or use the markers in full-match recordings.

## Find and share clips

RiftClips opens on **Dashboard** after setup. Check your session and LP changes, choose a saved match and play its highlights in order or open the full recording. Without match results, the dashboard shows recent recordings.

Select **Last 10**, **Last 20** or **All saved** to track completed games with a known result. Choose running win rate, KDA or CS per minute. The oldest matches are on the left. Longer histories group matches into up to 20 bars. Streaks cover the selected range and missing CS readings are skipped. Deleting the last recording of a game removes it from the dashboard.

To track ranked progress, set **League folder**, enable **Track Solo/Duo and Flex LP** in Settings and save. With the League client open, choose **Remember account** on Dashboard for each Riot ID. Switch between Solo/Duo and Flex and the last 7 or 30 calendar days. LP change runs from the first reading to the latest in that period, including division changes. Tracking starts when you opt in. There is no historical backfill. Recording statistics still cover the whole library.

Press **Ctrl+Home** to return, **Ctrl+F** to search clips from Dashboard, **Ctrl+1** for Clips or **Ctrl+2** for Full matches.

- **Clips** groups recordings by local day and match start. Search by champion, queue or date. Champion portraits work offline. Dates and times are local.
- Click a thumbnail to play in a separate RiftClips window. Playback loops by default. Use **Loop playback** under **Edit** > **Playback** to toggle looping for the video and selection previews. Drag the timeline to seek or use the left and right arrows to skip five seconds. Click the video or press **Space** to pause or resume. Adjust volume with the speaker slider, press **M** to mute or **F** for fullscreen. **Esc** leaves fullscreen or closes the player. If Windows cannot decode a recording, RiftClips automatically retries in the bundled FFplay window. Use **Space** to pause, arrow keys to seek, **F** for fullscreen and **Q** to close. No system codec installation is needed for this player.
- Under **Edit** > **Audio**, adjust levels, mute or solo tracks and inspect waveforms. **Save clip** keeps separate tracks in order, including muted tracks as silence. Enable **Mix to one stereo track** to combine tracks instead. Each mode remembers its own mutes. Preview plays the original audio. Muting a source does not remove it from an existing full mix on track 1.
- Use **Folder** to open files in Explorer and **Refresh** after moving files.
- **Copy for Discord** creates an MP4 in a local Discord subfolder and puts the file on your clipboard. Paste it into a chat when you’re ready. Check the first audio track for voice chat before sharing. RiftClips never posts your clips.
- **Discord watermark** adds a dark-backed label, outlined text or a transparent PNG to Discord copies only. Choose a corner, size and opacity or select **Off**. The default top left keeps the minimap clear. Keep the selected local PNG in place (up to 2048 × 2048 and 4 MiB). Replacing it changes future exports, including automatic copies.
- In **Settings**, choose **Free**, **Nitro Classic** or **Nitro** for Discord copies. RiftClips tries lower resolutions if needed. Automatic preparation creates copies without changing your clipboard.

### Encoding and storage

Use **Benchmark encoders** in Lightweight Recorder settings to compare hardware encoders with synthetic video at the selected resolution, frame rate and bitrate. Each result includes startup time for a 120-frame run. Game performance can differ.

Right-click a recording and select **Remux to MP4** or **Remux to MKV** to copy all streams without re-encoding. If a track is incompatible, the conversion fails and the source stays intact. **Encode AV1 copy…** creates an MKV with hardware-encoded AV1 video and the original audio tracks. AV1 is available for saved recordings only.

RiftClips checks for 1 GiB of headroom during full-match capture and FFmpeg processing. Full-match capture also budgets for the final copy. Keep space available on both the recording and Windows temporary drives. OBS manages its own recording files.

## Troubleshooting

If the checks below don't help, [search existing issues](https://github.com/Timmsy1998/RiftClips/issues) or [report a bug](https://github.com/Timmsy1998/RiftClips/issues/new). Include your RiftClips version, Windows version, recording mode and steps to reproduce. Leave out personal details, OBS credentials and the League lockfile. [Report security issues privately](SECURITY.md).

| Problem | What to check |
| --- | --- |
| Test clip button is disabled | Save your recording choice first. |
| Lightweight capture won’t start | Open a practice game and check your GPU drivers. Run `ffmpeg -hide_banner -h filter=gfxcapture` and `ffmpeg -hide_banner -encoders` from the FFmpeg folder in CMD. Look for `gfxcapture` and `h264_amf` (AMD), `h264_nvenc` (NVIDIA) or `h264_qsv` (Intel). For HEVC, look for the corresponding `hevc_` encoder. |
| OBS won’t connect | Open OBS, check that the WebSocket server is enabled, then import the settings again, save and check the connection. |
| Ranked games appear as Classic | Set **League folder** and enable **Read exact queue from the local League client at match start** before your next match. Otherwise RiftClips uses the available game mode. Test clips use live match details when available. Date-only recordings appear under **Ungrouped clips** because no match details were saved. |
| Disk space is running low | Check both your library and the OBS recording folder. OBS keeps full replays after RiftClips trims them. |

### Optional rank overlay

For Lightweight capture, set **League folder**, enable **Show my rank in the bottom-left of game clips** and save. The card becomes part of new recordings, including shared copies. It stays hidden until the League client provides rank data. Browser previews show the OBS layout.

#### OBS Replay Buffer

Set **League folder**, enable **Show my rank in OBS** and save. Click **Sample** for a preview with example data or **Live preview** to check your rank. With OBS idle and connected, click **Add to OBS** for the current scene. To add it manually, create a **Browser** source, set the size to **460 × 128** and paste `http://127.0.0.1:17846/rank`. Keep RiftClips and the League client running. Only one copy of RiftClips can serve the overlay at a time.

![Example OBS rank overlay showing Emerald II, 67 LP and a Platinum I lobby average](assets/overlay-preview.png)

Ranked Flex shows Flex rank. Other modes show Solo/Duo. The optional lobby average counts at least two ranked players with visible names during a game. RiftClips checks the client every ten seconds. Only display fields are available on the local browser endpoint. Anyone on this PC can read them while enabled. The display hides when rank data is unavailable. For a plain text source, use **Copy text file path** with **Text (GDI+) → Read from file**.

## Updates

Release builds register the current executable for your Windows account on first launch, including upgrades and portable copies. Windows opens RiftClips at your next sign-in. Before moving a portable copy, turn off startup and save, then enable it from the new location. Development builds leave Windows startup alone. These settings are independent of LeagueRPC.

RiftClips checks [GitHub Releases](https://github.com/Timmsy1998/RiftClips/releases/latest) at startup and every 24 hours while running. To turn this off, clear the automatic update checkbox in **Settings** and click **Save settings**. **Check for updates** runs a check on demand.

- **Installed app** — RiftClips downloads newer stable installers in the background. After your game, select **Update available → Quit and open setup** and follow the Windows prompts. Finish saving clips and settings first.
- **Portable ZIP or standalone app** — Select **GitHub Releases** in Settings and download the matching package. Quit from the tray before replacing your copy.

Update checks contact GitHub without sending clips, settings or League account details. RiftClips verifies the installer against the size and SHA-256 digest published by GitHub. Releases are currently unsigned. Keep Windows security checks enabled.

## LeagueRPC by Haze

RiftClips integrates [LeagueRPC](https://leaguerpc.app/), developed and maintained by [Haze](https://haze.sh/) ([GitHub profile](https://github.com/Its-Haze)). The Discord presence engine and customization editor are Haze’s [LeagueRPC project](https://github.com/Its-Haze/league-rpc). See [its MIT license](LICENSE-LeagueRPC).

In release builds **Settings → Discord** starts the official Windows companion by default, including on upgrade. The first download requires GitHub access. Windows may ask you to confirm launch. The first-run wizard lets you opt out before downloading. Debug builds default to off.

- **Customize presence** opens Haze’s editor. Choose League and TFT artwork, badges, application presets, custom images and text for each phase from lobby to spectating. New profiles start with rank, stats and profile icons off. Existing profiles keep their choices.
- Discord may show your client status, queue, champion, game activity and custom text according to your settings. Review Discord activity privacy and avoid sensitive text or private image links. LeagueRPC runs independently and reads local game data. It receives no clips, audio or OBS credentials from RiftClips.
- Use the LeagueRPC tray icon to **pause or quit** sharing immediately. Closing RiftClips or disabling future launches leaves a running companion open. If you use LeagueRPC’s own Windows startup setting, manage it from its tray. RiftClips leaves that installation in control.
- Automatic LeagueRPC updates run on startup and every 12 hours while enabled. A manual check is also available. A verified update takes effect on the next LeagueRPC launch. To apply it now, quit LeagueRPC from its tray and choose **Customize presence**. The companion also has its own update controls.

For maintainers, `src/rpc/release.json` pins the first-install fallback. The daily LeagueRPC workflow on master checks Haze’s stable releases, verifies the signed digest and prepares a review branch against the latest version branch. If Actions cannot open a PR, use the job summary link. Review upstream profile migrations, the hidden launch flag and native editor before merging. Runtime checks work independently of that workflow and RiftClips releases.

## Privacy and settings

RiftClips connects to OBS and League on your PC. Exact queue lookup, rank overlays, LP tracking and TFT result lookup read the local League client lockfile. Never share that file or your OBS configuration.

Saved accounts use only the local League client. RiftClips stores up to 16 accounts in `%LOCALAPPDATA%\RiftClips-Rust\riot-accounts.json`. Each entry contains a PUUID hash to recognise renames, the last known name, icon when available, last seen date and first and last LP readings for up to 30 observed days per queue. Turning off tracking pauses updates. To delete an entry and its history, select it on Dashboard and confirm **Remove**. This leaves recordings intact.

Settings and rank text live in `%LOCALAPPDATA%\RiftClips-Rust`. The OBS password is stored separately in Windows Credential Manager under `RiftClips-Rust`. To reset settings, quit RiftClips from the tray and rename `settings.json` to `settings.backup.json`. Uninstalling leaves clips, settings and credentials in place.

## Development

See [building and contributing](CONTRIBUTING.md), [packaging and releases](RELEASING.md) and [security reporting](SECURITY.md). With the build prerequisites installed, run `dev.cmd` from the repository in CMD. The debug build uses separate settings and credentials under `RiftClips-Rust-Dev` and defaults to `%USERPROFILE%\Videos\RiftClips Dev` for new profiles. Check the saved library path when switching branches. Quit other instances before recording.

## About RiftClips

Open **About** from the sidebar or press **Ctrl+5** to meet the developer, find contribution guides, explore collaborations and partnerships, or read the changelog. The Developer tab shows Timmsy Shoutouts and checks GitHub for the developer photo when opened, at most once every five minutes while visible. It sends no account or recording details. The bundled portrait and [ASH Esports logo](https://www.ashesports.co.uk/apple-touch-icon.png) work offline. Links open in your browser.

## Licence and credits

Original RiftClips code and artwork are under [MIT](LICENSE). Third-party software retains its own licences. The [ASH Esports](https://ashesports.co.uk) logo and [developer portrait](https://github.com/Timmsy1998) belong to their respective owners and are excluded from the MIT licence. The bundled [Riot CA certificate](https://static.developer.riotgames.com/docs/lol/riotgames.pem) is used for [local League API verification](https://developer.riotgames.com/docs/lol#game-client-api). Champion names and portraits from [Data Dragon](https://developer.riotgames.com/docs/lol#data-dragon) and [queue data](https://static.developer.riotgames.com/docs/lol/queues.json) belong to Riot Games and are excluded from the MIT licence.

RiftClips isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc. OBS and Discord do not endorse RiftClips.

### Bundled software

RiftClips code is MIT licensed. The installer and portable ZIP include separate, unmodified [FFmpeg and FFplay 9.1 Essentials executables](https://github.com/GyanD/codexffmpeg/releases/tag/9.1) under GPLv3. See [FFmpeg source](https://github.com/FFmpeg/FFmpeg/tree/74e4393595), `media/LICENSE` and `media/README.txt` for the licence and build details.
