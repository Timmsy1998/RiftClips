<img src="assets/mark.png" width="64" alt="">

# RiftClips

[![Downloads](https://img.shields.io/github/downloads/Timmsy1998/RiftClips/total?style=for-the-badge&label=Downloads&labelColor=101019&color=a4e3a3)](https://github.com/Timmsy1998/RiftClips/releases) [![Stars](https://img.shields.io/github/stars/Timmsy1998/RiftClips?style=for-the-badge&label=Stars&labelColor=101019&color=ffe0a9)](https://github.com/Timmsy1998/RiftClips/stargazers) [![Latest release](https://img.shields.io/github/v/release/Timmsy1998/RiftClips?style=for-the-badge&label=Release&labelColor=101019&color=cba6f7)](https://github.com/Timmsy1998/RiftClips/releases) [![License](https://img.shields.io/github/license/Timmsy1998/RiftClips?style=for-the-badge&label=License&labelColor=101019&color=80859c)](LICENSE)

RiftClips automatically saves short videos of your League of Legends highlights on **64-bit Windows**. Choose which events to capture and how much footage to keep before and after each play. Browse clips by champion or match, then copy the ones you want to share.

## Install RiftClips

1. Open [GitHub Releases](https://github.com/Timmsy1998/RiftClips/releases). Under **Assets**, choose `RiftClips-<version>-windows-x64.exe` to install for your Windows account, or extract `RiftClips-<version>-portable-x64.zip` and keep its `media` folder beside the app. If no release is available, [build from source](CONTRIBUTING.md).
2. Both packages include FFmpeg. The standalone `riftclips.exe` requires your own FFmpeg installation.
3. Open **Settings** and check that **Library** points to the folder where you want your clips saved. The default is `%USERPROFILE%\Videos\League of Legends`.

## Choose how to record

| If you want… | Choose in Settings | What you need |
| --- | --- | --- |
| Game audio, voice chat or overlays | [OBS Replay Buffer](#obs-replay-buffer) | [OBS Studio](https://obsproject.com/download) with WebSocket v5 |
| Game window and game audio with low CPU use | [Lightweight / AMD or NVIDIA](#lightweight-recording) | Windows 11 and a compatible AMD or NVIDIA GPU |

### OBS Replay Buffer

**Quick setup** requires a recent OBS Studio for Windows with Browser Source and Window Capture installed. Enable authenticated WebSocket access in OBS and save your connection in RiftClips using steps 3 and 4 below. Stop all OBS outputs. Choose **Create OBS profile and scene**. This switches to a new RiftClips profile and creates a scene in your current collection with League window audio, a 90-second replay buffer and the rank overlay if enabled. Restart OBS, then check the recording folder, preview and mixer in Practice Tool. Global desktop and microphone sources stay as configured. Mute unwanted devices to avoid duplicate audio or recording private conversations.

Existing names block setup. If setup stops partway through, check the new profile and scene before retrying. You can switch back using the OBS Profile menu and scene list.

**Manual setup**

1. In OBS, set up a scene that shows your League game. Check the preview and audio mixer for anything you want to keep private.
2. Under **Settings → Output**, choose MKV or MP4 and a recording folder separate from your RiftClips library. Enable **Replay Buffer**, set it to 90 seconds and allow enough memory for your bitrate.
3. Under **Tools → WebSocket Server Settings**, enable the server and authentication. Keep access restricted to your PC. The default port is `4455`.
4. In RiftClips, select **OBS Replay Buffer** and choose **Import from OBS**, or enter the port and password yourself. Click **Save settings**, then **Check connection**.

### Lightweight recording

1. Select **Lightweight / AMD** or **Lightweight / NVIDIA** to match your GPU, then click **Save settings**. You can leave OBS closed.
2. Start a **Practice Tool** game. Wait until you can see your champion on the map. Keep the game visible. RiftClips captures the League game window and sound from its process tree. It never switches to desktop audio or a microphone. In-game voice chat played by the game may still be audible.

The recorder targets 720p at 30 fps and 4 Mbps. It runs during detected matches or tests and keeps up to 94 seconds or 64 MiB of compressed video in memory, plus overhead and pending saves. It saves clips without re-encoding. Leave **Prepare Discord copies automatically** off to reduce CPU use.

## Save your first highlight

1. With your game visible, click **Save test clip** in Settings. Wait about eight seconds, then open **Clips → Play**. Check the sound too.
2. Open **Capture events**. Choose kills, multikills, deaths, assists or dragon and Baron steals. Set how many seconds to keep before and after each event. For example, 15 seconds before a kill and 5 seconds after gives you roughly 20 seconds of footage.
3. In **Settings**, tick **Automatically capture League events** and click **Save settings**. Leave RiftClips running while you play. Closing the window normally keeps capture running in the system tray. Right-click the tray icon to reopen or quit.

**Change settings between games.** Saving restarts detection and clears pending clips. RiftClips skips events that happened before it started watching. You can keep up to 75 seconds before and 30 seconds after an event, with a total of 1–90 seconds. Clip length depends on available footage and video keyframes.

## Find and share clips

- **Clips** lets you search by champion, queue or date. Champion portraits work offline. Dates and times are local.
- **Matches** groups clips by champion and estimated match start. Use **Folder** to open files in Explorer and **Refresh** after moving files.
- **Copy for Discord** creates an MP4 in a local Discord subfolder and puts the file on your clipboard. Paste it into a chat when you’re ready. Check the first audio track for voice chat before sharing. RiftClips doesn’t post anything for you.
- In **Settings**, choose a 10, 50 or 500 MB export limit. RiftClips tries lower resolutions if needed. Automatic preparation creates copies without changing your clipboard.

## Troubleshooting

| Problem | What to check |
| --- | --- |
| Test clip button is disabled | Save your recording choice first. |
| Lightweight capture won’t start | Open a practice game and check your GPU drivers. Run `ffmpeg -hide_banner -h filter=gfxcapture` and `ffmpeg -hide_banner -encoders` from the FFmpeg folder in CMD. Look for `gfxcapture` and either `h264_amf` (AMD) or `h264_nvenc` (NVIDIA). |
| OBS won’t connect | Open OBS, check that the WebSocket server is enabled, then import the settings again, save and check the connection. |
| Ranked games appear as Classic | Set **League folder** and enable **Read exact queue from the local League client at match start** before your next match. Otherwise RiftClips uses the available game mode. Older clips may lack queue details. |
| Disk space is running low | Check both your library and the OBS recording folder. OBS keeps full replays after RiftClips trims them. |

### Optional OBS rank overlay

Set **League folder**, enable **Show my rank in OBS** and save. Click **Sample** for a preview with example data or **Live preview** to check your rank. With OBS idle and connected, click **Add to OBS** for the current scene. To add it manually, create a **Browser** source, set the size to **460 × 128** and paste `http://127.0.0.1:17846/rank`. Keep RiftClips and the League client running. Only one copy of RiftClips can serve the overlay at a time.

Ranked Flex shows Flex rank. Other modes show Solo/Duo. The optional lobby average counts at least two ranked players with visible names during a game. RiftClips checks the client every ten seconds. Only display fields are available on the local browser endpoint. Anyone on this PC can read them while enabled. The display hides when rank data is unavailable. For a plain text source, use **Copy text file path** with **Text (GDI+) → Read from file**.

## Updates

RiftClips checks [GitHub Releases](https://github.com/Timmsy1998/RiftClips/releases/latest) at startup and every 24 hours while running. To turn this off, clear the automatic update checkbox in **Settings** and click **Save settings**. **Check for updates** runs a check on demand.

- **Installed app** — RiftClips downloads newer stable installers in the background. After your game, select **Update available → Quit and open setup** and follow the Windows prompts. Finish saving clips and settings first.
- **Portable ZIP or standalone app** — Select **GitHub Releases** in Settings and download the matching package. Quit from the tray before replacing your copy.

Update checks contact GitHub without sending clips, settings or League account details. RiftClips verifies the installer against the size and SHA-256 digest published by GitHub. Releases are currently unsigned. Keep Windows security checks enabled.

## Privacy and settings

RiftClips connects to OBS and League on your PC. Exact queue lookup and the optional rank overlay read the local League client lockfile. Never share that file or your OBS configuration.

Settings and rank text live in `%LOCALAPPDATA%\RiftClips-Rust`. The OBS password is stored separately in Windows Credential Manager under `RiftClips-Rust`. To reset settings, quit RiftClips from the tray and rename `settings.json` to `settings.backup.json`. Uninstalling leaves clips, settings and credentials in place.

## Development

See [building and contributing](CONTRIBUTING.md), [packaging and releases](RELEASING.md) and [security reporting](SECURITY.md). With the build prerequisites installed, run `dev.cmd` from the repository in CMD. The debug build uses separate settings and credentials under `RiftClips-Rust-Dev` and shares the default clip library. Quit other instances before recording.

## Licence and credits

Original RiftClips code and artwork are under [MIT](LICENSE). Third-party software retains its own licences. The bundled [Riot CA certificate](https://static.developer.riotgames.com/docs/lol/riotgames.pem) is used for [local League API verification](https://developer.riotgames.com/docs/lol#game-client-api). Champion names and portraits from [Data Dragon](https://developer.riotgames.com/docs/lol#data-dragon) and [queue data](https://static.developer.riotgames.com/docs/lol/queues.json) belong to Riot Games and are excluded from the MIT licence.

RiftClips isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc. OBS and Discord do not endorse RiftClips.

### Bundled software

RiftClips code is MIT licensed. The installer and portable ZIP include a separate, unmodified [FFmpeg 9.1 Essentials executable](https://github.com/GyanD/codexffmpeg/releases/tag/9.1) under GPLv3. See [FFmpeg source](https://github.com/FFmpeg/FFmpeg/tree/74e4393595), `media/LICENSE` and `media/README.txt` for the licence and build details.
