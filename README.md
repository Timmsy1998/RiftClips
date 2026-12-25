<img src="assets/mark.png" width="64" alt="">

# RiftClips

A native Windows clip library for League of Legends. RiftClips watches for your in-game events, saves replays using OBS or a hardware encoder and organises clips by match.

**Windows x64 · Rust · MIT · 0.1.0 preview**

## Run from CMD

With the [build prerequisites](CONTRIBUTING.md) installed, run `dev.cmd` from the repository. The debug build uses separate settings and credentials under the name `RiftClips-Rust-Dev`. It shares the default clip library. Quit other instances from the tray before recording.

## Lightweight recording without OBS

In **Settings**, select **Lightweight / AMD** (AMF) or **Lightweight / NVIDIA** (NVENC). This mode records **silent video** from the League game window only. For audio, overlays or other GPUs, use OBS below.

1. Set the path to a trusted Windows FFmpeg build with the matching H.264 encoder and Windows Graphics Capture. Check support with `ffmpeg -hide_banner -h filter=gfxcapture` and `ffmpeg -hide_banner -encoders`.
2. Save settings, enter a practice game and click **Save test clip**. Check playback before enabling **Automatically capture League events** and saving again.
3. For the lowest load, leave automatic Discord preparation off. Exporting MP4 copies uses CPU encoding.

The recorder runs during detected games or tests. It targets 720p at 30 fps and 4 Mbps, scales on the GPU and uses one filter thread for pixel conversion. It keeps up to 94 seconds or 64 MiB of compressed packets in memory, plus allocation overhead and pending saves. Saving writes a temporary stream and copies it into MKV without re-encoding. Missing hardware or a missing game window causes capture to fail without switching to desktop capture or software encoding.

## Save your first clip with OBS

1. Run the installer or launch `riftclips.exe`. Setup installs for your Windows account. For source builds see [Contributing](CONTRIBUTING.md).
2. In OBS Studio, choose your game scene and check the audio mixer. Record to local MKV or MP4. Enable **Settings → Output → Replay Buffer** and allow 90 seconds with enough memory for your bitrate. Keep OBS recordings separate from your clip library.
3. Under **Tools → WebSocket Server Settings**, enable the server and authentication. RiftClips uses OBS WebSocket v5 on this PC (default port 4455). Keep the server firewalled from other machines.
4. Install FFmpeg with libx264 and AAC support. In RiftClips **Settings**, check the full path to `ffmpeg.exe` and the library folder. Enter the WebSocket password or choose **Import from OBS**. Click **Save settings**, then **Check connection**.
5. Check that the scene is safe to record. **Save test clip** records about eight seconds of the current scene and audio. Open **Clips → Play** to review it.
6. Adjust **Capture events**, then enable **Automatically capture League events** under Settings and save. RiftClips can launch OBS when needed. Closing the window normally leaves capture running in the tray. Right-click the tray icon to reopen or quit.

Settings and Capture events share a draft. Saving restarts detection and clears pending captures. Make changes between matches.

## Match details

Champion names and portraits work offline. For exact queue names, set the League folder and enable **Read exact queue from the local League client at match start**. This reads the local client lockfile to look up the queue once per match. Otherwise new clips use the available game mode. Older clips may lack queue information. Dates and times use local time.

## Recording and sharing

- Captures include kills through pentakills, deaths, optional assists and dragon or Baron steals credited to you. Pending kills can combine into a multikill. Earlier events are skipped on late startup.
- Choose up to 75 seconds before and 30 seconds after an event, with a total of 1–90 seconds. Trimming copies streams at keyframes. Actual duration depends on available history, encoder settings and save latency.
- **Matches** groups clips by estimated match start and champion. **Folder** opens Explorer for file management. Use **Refresh** after external changes.
- **Copy for Discord** creates a local MP4 in a Discord subfolder and copies the file to the Windows clipboard. Paste it yourself. Exports use the first audio track, which may contain voice chat. Review before sharing.
- Choose a 10, 50 or 500 MB maximum. Encoding retries at lower resolutions and reports failure if the smallest copy exceeds the limit. Automatic preparation saves a copy without changing the clipboard.
- For an optional rank overlay, set the League folder, enable rank and save. Use **Copy text file path** and select **Read from file** in an OBS Text (GDI+) source. It shows your Flex rank in queue 440 and Solo/Duo otherwise. Missing data leaves the source blank.

## Local data and recovery

| Location | Contents |
| --- | --- |
| `%USERPROFILE%\Videos\League of Legends` | Default library, organised by year/month/day and match. |
| OBS recording folder | Full replays remain after trimming. Monitor free space. |
| `%LOCALAPPDATA%\RiftClips-Rust` | Settings, instance lock and rank text. With RiftClips closed, rename a broken settings.json to recover defaults. |
| Windows Credential Manager | OBS password stored separately under the RiftClips-Rust service. |

Uninstalling leaves these locations intact. Remove the credential separately if retiring the app. Use trusted local folders and executables. RiftClips connects to OBS and League on loopback only. Rank reads the League client lockfile when enabled. Never share that file or the OBS configuration.

**Coming from Python** — point the library at an existing collection to browse local MKV and MP4 files. Configuration is separate. Run one capture app at a time. This preview uses a text rank source. Graphical rank badges, average ranks, automatic source installation and Windows login startup are outside this version.

## Project

See [development and branching](CONTRIBUTING.md), [packaging and releases](RELEASING.md) and [security reporting](SECURITY.md).

Original RiftClips code and artwork are under [MIT](LICENSE). Third-party software retains its own licences. The bundled [Riot CA certificate](https://static.developer.riotgames.com/docs/lol/riotgames.pem) is used for [local League API verification](https://developer.riotgames.com/docs/lol#game-client-api). Champion names and portraits from [Data Dragon](https://developer.riotgames.com/docs/lol#data-dragon) and [queue data](https://static.developer.riotgames.com/docs/lol/queues.json) belong to Riot Games and are excluded from the MIT licence.

RiftClips isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc. OBS and Discord do not endorse RiftClips.
