//! Game window and process audio capture. FFmpeg handles Windows Graphics Capture
//! and hardware encoding. The ring stores compressed transport packets only.
mod hdr;
use crate::{
    config::{Engine, Settings},
    worker::{Update, Work},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::VecDeque,
    io::{Read, Write},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, Weak},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use std::{
    io::BufWriter,
    sync::mpsc::{Sender, SyncSender},
};

const LIMIT: usize = 64 * 1024 * 1024;
const PACKET: usize = 188;

fn history(s: &Settings) -> Duration {
    use crate::events::{BANNER_SECONDS, TEST_SECONDS};
    let longest = if !s.events_enabled() {
        0
    } else if s.other_game() {
        BANNER_SECONDS
    } else {
        s.clip_capacity()
    };
    // Retain the preceding keyframe and allow for worker polling jitter.
    Duration::from_secs(longest.max(TEST_SECONDS) + 4)
}

// Register 0 holds the next deadline in output ticks. A presentation just
// before its deadline belongs to that tick too. Dropping it can leave CFR
// repeating the previous image when the game runs at the requested rate.
// Keep deadlines integral and bound catch-up to 50 ms, as in HDR conversion.
fn sample_frames(fps: u32) -> String {
    let lag = fps / 20;
    format!("select='if(gte(round(t*{fps}),ld(0)),st(0,max(round(t*{fps})-{lag},ld(0))+1),0)'")
}

enum CaptureFormat {
    Sdr,
    Hdr,
}

fn capture_source(s: &Settings, window: usize, format: CaptureFormat) -> String {
    let (width, height) = s.resolution.dimensions();
    // Windows enforces a minimum interval between updates. A 90 Hz cap
    // can skip multiple presents on a 200 Hz display even for 60 fps video.
    // Allow quarter-frame sampling, still dropping extras before GPU readback.
    let fps = s.frame_rate.fps();
    let rate = fps * 4;
    let sample = sample_frames(fps);
    let (output, pixels) = match format {
        CaptureFormat::Sdr => ("", "bgra"),
        CaptureFormat::Hdr => (":output_fmt=rgbaf16", "rgbaf16le"),
    };
    format!(
        "gfxcapture=hwnd={window}:max_framerate={rate}:width={width}:height={height}:resize_mode=scale_aspect:display_border=1{output},{sample},hwdownload,format={pixels}"
    )
}

// Suppress periodic PATs. The MPEG-TS muxer still sends PAT/PMT before
// each video keyframe, so each group can start an independent replay.
const MUX: [&str; 9] = [
    "-f",
    "mpegts",
    "-pat_period",
    "3600",
    "-muxdelay",
    "0",
    "-flush_packets",
    "1",
    "pipe:1",
];

struct Group {
    start: Instant,
    bytes: Arc<Vec<u8>>,
    complete: usize,
}
struct Ring {
    groups: VecDeque<Group>,
    size: usize,
    last: Option<Instant>,
    history: Duration,
}
impl Ring {
    fn new(history: Duration) -> Self {
        Self {
            groups: VecDeque::new(),
            size: 0,
            last: None,
            history,
        }
    }

    fn push(&mut self, p: &[u8; PACKET], now: Instant) {
        if p[1] & 0x5f == 0x40 && p[2] == 0 {
            // Finished groups stay buffered for the full history and can outlive
            // it in snapshots. Release spare growth capacity once per keyframe.
            if let Some(group) = self.groups.back_mut()
                && let Some(bytes) = Arc::get_mut(&mut group.bytes)
            {
                bytes.shrink_to_fit();
            }
            self.groups.push_back(Group {
                start: now,
                bytes: Arc::default(),
                complete: 0,
            });
        }
        while self.groups.front().is_some_and(|g| {
            now.duration_since(g.start) > self.history || self.size + PACKET > LIMIT
        }) {
            self.size -= self.groups.pop_front().unwrap().bytes.len();
        }
        if let Some(g) = self.groups.back_mut() {
            // Video PES packets start on PID 256. A snapshot may race the
            // pipe reader, so omit the in-progress frame from its final group.
            if p[1] & 0x5f == 0x41 && p[2] == 0 {
                g.complete = g.bytes.len();
            }
            Arc::make_mut(&mut g.bytes).extend_from_slice(p);
            self.size += PACKET;
            if p[1] & 0x1f == 1 && p[2] == 0 {
                self.last = Some(now);
            }
        }
    }
    fn buffered(&self) -> Option<Duration> {
        Some(
            self.last?
                .saturating_duration_since(self.groups.front()?.start),
        )
    }
    fn snapshot(&self, length: u64) -> Result<Snapshot> {
        let last = self.last.context("Waiting for video")?;
        let start = self
            .groups
            .iter()
            .rposition(|g| last.duration_since(g.start) >= Duration::from_secs(length))
            .unwrap_or(0);
        let mut groups = self
            .groups
            .iter()
            .skip(start)
            .map(|g| g.bytes.clone())
            .collect::<Vec<_>>();
        if let Some(group) = self.groups.back() {
            groups.pop();
            if group.complete > 0 {
                groups.push(Arc::new(group.bytes[..group.complete].to_vec()));
            }
        }
        ensure!(!groups.is_empty(), "No video buffered");
        Ok(Snapshot {
            chunks: Arc::new(groups),
            start: self.groups[start].start,
        })
    }
}
type Chunks = Vec<Arc<Vec<u8>>>;
pub struct Snapshot {
    chunks: Arc<Chunks>,
    pub start: Instant,
}
#[cfg(test)]
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            chunks: Arc::default(),
            start: Instant::now(),
        }
    }
}
impl Snapshot {
    pub fn bytes(&self) -> u64 {
        self.chunks.iter().map(|c| c.len() as u64).sum()
    }
    pub fn write(&self, mut file: impl Write) -> Result<()> {
        for bytes in self.chunks.iter() {
            file.write_all(bytes)?;
        }
        Ok(())
    }
}
// Keep the original transport stream until the media worker commits the MKV.
// Disk failures must not take down the independent in-memory replay buffer.
struct MatchWriter {
    out: BufWriter<std::fs::File>,
    dir: std::path::PathBuf,
    checked: Instant,
    job: Work,
    work: SyncSender<Work>,
    ui: Sender<Update>,
}
impl MatchWriter {
    fn open(
        s: &Settings,
        folder: &str,
        work: &SyncSender<Work>,
        ui: &Sender<Update>,
    ) -> Result<Self> {
        let dir = s.library.join(folder);
        std::fs::create_dir_all(&dir)?;
        crate::media::space::check(&dir, 0)?;
        let (file, raw) = tempfile::Builder::new()
            .prefix("Match-")
            .suffix(".ts")
            .tempfile_in(&dir)?
            .keep()?;
        let title = format!("{} - Full match", jiff::Zoned::now().strftime("%H-%M-%S"));
        Ok(Self {
            dir,
            checked: Instant::now(),
            out: BufWriter::with_capacity(256 * 1024, file),
            job: Work::Match {
                link: Default::default(),
                raw,
                folder: folder.into(),
                title,
                timeline: Default::default(),
                settings: s.clone(),
            },
            work: work.clone(),
            ui: ui.clone(),
        })
    }
    fn room_for_match(&mut self) -> Result<()> {
        if self.checked.elapsed() >= Duration::from_secs(1) {
            self.checked = Instant::now();
            // Leave room for the second copy during finalisation.
            crate::media::space::check(&self.dir, self.out.get_ref().metadata()?.len())?;
        }
        Ok(())
    }
    fn finish(mut self) {
        if self.out.flush().is_err() {
            let _ = self.ui.send(Update::Notice(
                "Match write failed. Check disk space.".into(),
            ));
            return;
        }
        drop(self.out);
        if let Work::Match { raw, .. } = &self.job
            && raw.metadata().is_ok_and(|m| m.len() == 0)
        {
            if std::fs::remove_file(raw).is_err() {
                let _ = self
                    .ui
                    .send(Update::Notice("Could not remove empty match file.".into()));
            }
            return;
        }
        if self.work.try_send(self.job).is_err() {
            let _ = self.ui.send(Update::Notice(
                "Queue busy. Match kept as .ts in the match folder.".into(),
            ));
        }
    }
}

fn receive(input: impl Read, ring: &Mutex<Ring>, mut recording: Option<MatchWriter>) {
    // One lock and timestamp per pipe read. Preserve partial transport
    // packets between reads and never hold the replay lock across disk I/O.
    let mut input = input;
    let mut buf = vec![0u8; PACKET * 256];
    let mut pending = 0;
    loop {
        let n = match input.read(&mut buf[pending..]) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) | Ok(0) => break,
            Ok(n) => n,
        };
        let total = pending + n;
        let count = buf[..total]
            .as_chunks::<PACKET>()
            .0
            .iter()
            .take_while(|p| p[0] == 0x47)
            .count()
            * PACKET;
        if count > 0 {
            let bytes = &buf[..count];
            if let Some(writer) = &mut recording
                && writer.room_for_match().is_err()
                && let Some(writer) = recording.take()
            {
                let _ = writer.ui.send(Update::Notice(
                    "Full match stopped early. Check free space. Replay buffering continues."
                        .into(),
                ));
                writer.finish();
            }
            if let Some(writer) = &mut recording
                && writer.out.write_all(bytes).is_err()
            {
                let _ = writer.ui.send(Update::Notice(
                    "Match write failed. Check disk space.".into(),
                ));
                recording = None;
            }
            let Ok(mut ring) = ring.lock() else { break };
            let now = Instant::now();
            for p in bytes.as_chunks::<PACKET>().0 {
                ring.push(p, now);
            }
        }
        pending = total - count;
        if pending >= PACKET {
            break;
        }
        buf.copy_within(count..total, 0);
    }
    if let Some(writer) = recording {
        writer.finish();
    }
}

#[derive(Clone, Copy)]
pub struct Health {
    pub sampled: Instant,
    pub last_video: Instant,
    pub buffered: Duration,
    pub bytes: usize,
    pub pending: usize,
    pub audio_warning: bool,
}

pub struct Recorder {
    pub detector: Option<crate::banners::Detector>,
    pub folder: String,
    child: Child,
    hdr: Option<hdr::Capture>,
    audio: Option<JoinHandle<Result<()>>>,
    reader: Option<JoinHandle<()>>,
    ring: Arc<Mutex<Ring>>,
    timeline: crate::media::Timeline,
    link: Option<std::sync::Arc<std::sync::OnceLock<String>>>,
    started: Instant,
    outstanding: Vec<Weak<Chunks>>,
    pub audio_warning: bool,
    pub audio_warnings: std::sync::mpsc::Receiver<usize>,
}
fn video_filter(
    cmd: &mut Command,
    mut source: String,
    index: usize,
    badge: Option<&std::path::Path>,
) -> String {
    if let Some(file) = badge {
        cmd.args([
            "-f",
            "image2",
            "-framerate",
            "2",
            "-loop",
            "1",
            "-pattern_type",
            "none",
            "-i",
        ])
        .arg(file);
        source.push_str(&format!(
            "[game];[game][{index}:v]overlay=x=12:y=H-h-12:format=rgb:shortest=1"
        ));
    }
    // Convert RGB using the same SDR matrix and range we signal to both hardware encoders.
    source.push_str(",scale=out_color_matrix=bt709:out_range=tv,format=nv12[out]");
    source
}

fn capture_encoder(cmd: &mut Command, s: &Settings, encoder: [&str; 5]) {
    let fps = s.frame_rate.fps();
    let (target, peak) = s.quality.rates();
    cmd.arg("-c:v")
        .args(encoder)
        .args([
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-color_range",
            "tv",
        ])
        .args([
            "-b:v",
            target,
            "-maxrate",
            peak,
            "-bufsize",
            peak,
            "-g",
            &(fps * 2).to_string(),
            "-force_key_frames",
            "expr:gte(t,n_forced*2)",
            if encoder[0].ends_with("_nvenc") {
                "-forced-idr"
            } else {
                "-forced_idr"
            },
            "1",
            "-bf",
            "0",
            "-r",
            &fps.to_string(),
        ]);
}

fn candidates(s: &Settings) -> impl Iterator<Item = [&'static str; 5]> {
    [
        [
            if s.hevc { "hevc_nvenc" } else { "h264_nvenc" },
            "-preset",
            "p1",
            "-tune",
            "ll",
        ],
        [
            if s.hevc { "hevc_amf" } else { "h264_amf" },
            "-quality",
            "speed",
            "-usage",
            "lowlatency",
        ],
        [
            if s.hevc { "hevc_qsv" } else { "h264_qsv" },
            "-preset",
            "veryfast",
            "-async_depth",
            "1",
        ],
    ]
    .into_iter()
    .filter(move |e| !s.quick_sync || e[0].ends_with("_qsv"))
}

// Try a real frame. An encoder listed by FFmpeg may lack compatible hardware or drivers.
fn detect(s: &Settings) -> Result<[&'static str; 5]> {
    ensure!(
        s.engine == Engine::Lightweight,
        "Check Lightweight Recorder and FFmpeg settings"
    );
    let (width, height) = s.resolution.dimensions();
    let executable = s.ffmpeg_executable()?;
    let probe_input = format!(
        "color=size={width}x{height}:rate={},format=nv12",
        s.frame_rate.fps()
    );
    for encoder in candidates(s) {
        let mut cmd = Command::new(executable);
        cmd.creation_flags(0x08000000).args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            &probe_input,
            "-frames:v",
            "1",
        ]);
        capture_encoder(&mut cmd, s, encoder);
        let mut probe = cmd
            .args(["-f", "null", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("Cannot start FFmpeg for GPU detection")?;
        let start = Instant::now();
        loop {
            if let Some(status) = probe.try_wait()? {
                if status.success() {
                    return Ok(encoder);
                }
                break;
            }
            if start.elapsed() > Duration::from_secs(3) {
                let _ = probe.kill();
                probe.wait()?;
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
    }
    anyhow::bail!(
        "No working hardware encoder for {}. Check drivers or use OBS.",
        if s.hevc { "HEVC" } else { "H.264" }
    )
}

fn audio_maps(filter: &mut String, tracks: usize) -> Vec<String> {
    if tracks == 1 {
        return vec!["-map".into(), "0:a:0".into()];
    }
    let mut args = Vec::new();
    for i in 0..tracks {
        filter.push_str(&format!(
            ";[0:a]pan=stereo|c0=c{}|c1=c{}[a{i}]",
            2 * i,
            2 * i + 1
        ));
        args.extend(["-map".into(), format!("[a{i}]")]);
    }
    args
}
#[test]
#[ignore = "requires FFmpeg"]
fn stereo_tracks_survive_transport() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("audio.raw");
    for tracks in 3..=crate::audio::LIMIT + 2 {
        // Distinct tones catch channel layout remapping and accidental downmixes.
        let mut input = Vec::new();
        for t in 0..12000 {
            for i in 1..=tracks * 2 {
                let phase = std::f32::consts::TAU * (t * i) as f32 / 240.;
                input.extend((0.5 * phase.sin()).to_le_bytes());
            }
        }
        std::fs::write(&path, input)?;
        let mut filter = String::new();
        let maps = audio_maps(&mut filter, tracks);
        let output = Command::new(Settings::default().ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "f32le",
                "-ar",
                "48000",
                "-ac",
                &(tracks * 2).to_string(),
                "-i",
            ])
            .arg(&path)
            .args(["-filter_complex", &filter[1..]])
            .args(maps)
            .args(["-c:a", "aac"])
            .args(MUX)
            .output()?;
        assert!(
            output.status.success() && !output.stdout.is_empty(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let ts = dir.path().join("tracks.ts");
        std::fs::write(&ts, output.stdout)?;
        for i in 0..tracks {
            let audio = Command::new(Settings::default().ffmpeg)
                .args(["-v", "error", "-f", "mpegts", "-i"])
                .arg(&ts)
                .args(["-map", &format!("0:a:{i}"), "-f", "f32le", "pipe:1"])
                .output()?;
            assert!(audio.status.success());
            let samples = audio.stdout.as_chunks::<8>().0;
            for ch in [0, 4] {
                let read =
                    |pair: &[u8; 8]| f32::from_le_bytes(pair[ch..ch + 4].try_into().unwrap());
                let cycles = samples[2400..9600]
                    .windows(2)
                    .filter(|w| read(&w[0]) < 0. && read(&w[1]) >= 0.)
                    .count();
                assert!(
                    cycles.abs_diff(30 * (2 * i + 1 + ch / 4)) <= 2,
                    "{tracks} tracks, stream {i}, offset {ch}, cycles {cycles}"
                );
            }
        }
    }
    Ok(())
}
impl Recorder {
    pub fn start(
        s: &Settings,
        badge: Option<&std::path::Path>,
        folder: &str,
        work: &SyncSender<Work>,
        ui: &Sender<Update>,
    ) -> Result<Self> {
        // Resize before readback. A single conversion thread avoids the
        // incompatible BGRA surfaces on some AMD D3D11 drivers.
        let (warning, audio_warnings) = std::sync::mpsc::channel();
        let game = crate::audio::Game::find(s.game, &s.audio_sources, warning)?;
        let encoder = detect(s)?;
        let _ = ui.send(Update::Notice(format!(
            "Lightweight Recorder selected {}.",
            encoder[0]
        )));
        let tracks = if s.separate_audio && !s.audio_sources.is_empty() {
            2 + s.audio_sources.len()
        } else {
            1
        };
        let mut cmd = Command::new(s.ffmpeg_executable()?);
        cmd.creation_flags(0x08000000).args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "f32le",
            "-ar",
            "48000",
            "-ac",
            &(tracks * 2).to_string(),
            "-probesize",
            "32",
            "-analyzeduration",
            "0",
            "-i",
            "pipe:0",
        ]);
        let (mut filter, hdr) = if let Some(white) = hdr::white_level(game.hwnd, s.force_hdr) {
            let writer = hdr::video_input(&mut cmd, s)?;
            let filter = video_filter(&mut cmd, hdr::video_source(), 2, badge);
            (filter, Some((white, writer)))
        } else {
            cmd.stderr(Stdio::null());
            let input = capture_source(s, game.hwnd, CaptureFormat::Sdr);
            (video_filter(&mut cmd, input, 1, badge), None)
        };
        let maps = audio_maps(&mut filter, tracks);
        cmd.args([
            "-filter_complex_threads",
            "1",
            "-filter_complex",
            &filter,
            "-map",
            "[out]",
        ])
        .args(maps)
        .args(["-c:a", "aac", "-b:a", "128k"]);
        capture_encoder(&mut cmd, s, encoder);
        let mut child = cmd
            .args(MUX)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("Cannot start FFmpeg")?;
        drop(cmd);
        let audio = child.stdin.take().expect("piped stdin");
        let pipe = child.stdout.take().expect("piped stdout");
        let ring = Arc::new(Mutex::new(Ring::new(history(s))));
        let mut recorder = Self {
            folder: folder.into(),
            detector: None,
            child,
            hdr: None,
            reader: None,
            audio: None,
            ring: ring.clone(),
            timeline: Default::default(),
            link: None,
            started: Instant::now(),
            outstanding: vec![],
            audio_warning: false,
            audio_warnings,
        };
        if let Some((white, writer)) = hdr {
            recorder.hdr = Some(hdr::Capture::start(s, game.hwnd, white, writer)?);
        }
        if s.other_game() && s.events_enabled() && s.ocr_fallback {
            match crate::banners::Detector::start(s, game.hwnd) {
                Ok(detector) => recorder.detector = Some(detector),
                Err(_) => {
                    let _ = ui.send(Update::Notice(
                        "OCR unavailable. Check FFmpeg and Windows English OCR.".into(),
                    ));
                }
            }
        }
        let recording = if s.record_match() && !folder.is_empty() {
            match MatchWriter::open(s, folder, work, ui) {
                Ok(writer) => {
                    if let Work::Match { timeline, link, .. } = &writer.job {
                        recorder.link = Some(link.clone());
                        recorder.timeline = timeline.clone();
                    }
                    Some(writer)
                }
                Err(_) => {
                    let _ = ui.send(Update::Notice(
                        "Cannot start full match. Check library and free space.".into(),
                    ));
                    None
                }
            }
        } else {
            None
        };
        recorder.reader =
            Some(thread::Builder::new().spawn(move || receive(pipe, &ring, recording))?);
        recorder.audio = Some(thread::Builder::new().spawn(move || game.stream(audio, tracks))?);
        Ok(recorder)
    }
    pub fn coaching_offset(&self, now: Instant) -> Option<(String, f64)> {
        let link = self.link.as_ref()?;
        let id = link.get_or_init(|| {
            use ring::rand::{SecureRandom, SystemRandom};
            let mut bytes = [0u8; 16];
            if SystemRandom::new().fill(&mut bytes).is_err() {
                return String::new();
            }
            format!("{:032x}", u128::from_le_bytes(bytes))
        });
        (!id.is_empty()).then(|| {
            (
                id.clone(),
                now.saturating_duration_since(self.started).as_secs_f64(),
            )
        })
    }
    pub fn mark(&self, markers: &mut Vec<(Instant, usize)>) {
        if markers.is_empty() {
            return;
        }
        if let Ok(mut timeline) = self.timeline.lock() {
            for (at, kind) in markers.drain(..) {
                if timeline.len() < 2048
                    && let Some(t) = at.checked_duration_since(self.started)
                {
                    timeline.push((t.as_secs_f64(), kind));
                }
            }
        }
    }
    pub fn health(&self, pending: usize) -> Option<Health> {
        // Skip a sample if the capture thread is writing. Never copy replay data.
        let ring = self.ring.try_lock().ok()?;
        Some(Health {
            sampled: Instant::now(),
            last_video: ring.last?,
            buffered: ring.buffered()?,
            bytes: ring.size,
            pending,
            audio_warning: self.audio_warning,
        })
    }
    pub fn ready(&mut self) -> Result<bool> {
        ensure!(
            !self.hdr.as_ref().is_some_and(hdr::Capture::stopped),
            "HDR capture stopped. Check the game window and FFmpeg rgbaf16 support."
        );
        ensure!(
            !self.audio.as_ref().unwrap().is_finished(),
            "Game audio stopped. Check Windows process audio support and the game window."
        );
        let last = self
            .ring
            .lock()
            .map_err(|_| anyhow::anyhow!("Buffer failed"))?
            .last;
        ensure!(
            self.child.try_wait()?.is_none() && !self.reader.as_ref().unwrap().is_finished(),
            "Check the game window, FFmpeg gfxcapture and GPU encoder"
        );
        ensure!(
            last.unwrap_or(self.started).elapsed() < Duration::from_secs(10),
            "No frames from game window"
        );
        Ok(last.is_some())
    }
    pub fn snapshot(&mut self, length: u64) -> Result<Snapshot> {
        self.outstanding.retain(|s| s.strong_count() > 0);
        ensure!(self.outstanding.len() < 3, "Replay writer busy");
        let snap = self
            .ring
            .lock()
            .map_err(|_| anyhow::anyhow!("Buffer failed"))?
            .snapshot(length)?;
        self.outstanding.push(Arc::downgrade(&snap.chunks));
        Ok(snap)
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(audio) = self.audio.take() {
            let _ = audio.join();
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires FFmpeg and optional HEVC hardware"]
    fn hevc_transport() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let s = Settings {
            engine: Engine::Lightweight,
            hevc: true,
            library: dir.path().into(),
            frame_rate: crate::config::FrameRate::Fps30,
            ..Default::default()
        };
        let Ok(encoder) = detect(&s) else {
            eprintln!("No hardware HEVC encoder available");
            return Ok(());
        };
        eprintln!("Testing {}", encoder[0]);
        let mut cmd = Command::new(s.ffmpeg_executable()?);
        cmd.creation_flags(0x08000000).args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1280x720:rate=30,format=nv12",
            "-frames:v",
            "90",
        ]);
        capture_encoder(&mut cmd, &s, encoder);
        let input = cmd.args(MUX).output()?;
        assert!(
            input.status.success(),
            "{}",
            String::from_utf8_lossy(&input.stderr)
        );
        let ring = Mutex::new(Ring::new(Duration::from_secs(30)));
        receive(input.stdout.as_slice(), &ring, None);
        let snap = ring.lock().unwrap().snapshot(3)?;
        let clip = crate::media::save_replay(&s, snap, &crate::events::Job::test(None, "HEVC"))?;
        crate::media::thumbnail(&s, &clip)?;
        Ok(())
    }

    #[test]
    fn quick_sync_selection() {
        let mut s = Settings::default();
        assert_eq!(
            candidates(&s).map(|e| e[0]).collect::<Vec<_>>(),
            ["h264_nvenc", "h264_amf", "h264_qsv"]
        );
        s.quick_sync = true;
        for (hevc, codec) in [(false, "h264_qsv"), (true, "hevc_qsv")] {
            s.hevc = hevc;
            assert_eq!(candidates(&s).map(|e| e[0]).collect::<Vec<_>>(), [codec]);
        }
    }
    #[test]
    fn capture_uses_selected_video_format() {
        let s = Settings {
            resolution: crate::config::Resolution::P1080,
            frame_rate: crate::config::FrameRate::Fps60,
            ..Default::default()
        };
        let source = capture_source(&s, 42, CaptureFormat::Sdr);
        assert!(source.contains("hwnd=42:max_framerate=240:width=1920:height=1080:"));
        assert!(source.ends_with(&format!(
            "display_border=1,{},hwdownload,format=bgra",
            sample_frames(60)
        )));
    }

    #[test]
    fn partial_pipe_reads_preserve_packets() {
        let mut bytes = vec![0; PACKET * 3 + 7];
        for (i, p) in bytes.as_chunks_mut::<PACKET>().0.iter_mut().enumerate() {
            p[0] = 0x47;
            p[1] = if i == 0 { 0x40 } else { 0x41 };
        }
        let ring = Mutex::new(Ring::new(Duration::from_secs(94)));
        receive(bytes[..207].chain(&bytes[207..]), &ring, None);
        assert_eq!(ring.into_inner().unwrap().size, PACKET * 3);
    }
    #[test]
    fn history_follows_longest_enabled_clip() {
        let mut s = Settings {
            engine: Engine::Lightweight,
            ..Default::default()
        };
        for r in s.rules.values_mut() {
            r.enabled = false;
            r.before = 75;
            r.after = 15;
        }
        assert_eq!(history(&s).as_secs(), 12);
        s.rules.get_mut("Kill").unwrap().enabled = true;
        assert_eq!(history(&s).as_secs(), 94);
        s.rules.get_mut("Kill").unwrap().before = 15;
        assert_eq!(history(&s).as_secs(), 34);
        s.dynamic_clips = true;
        assert_eq!(history(&s).as_secs(), 94);
        s.game = crate::banners::Game::Tft;
        assert_eq!(history(&s).as_secs(), 29);
        s.game = crate::banners::Game::Siege;
        assert_eq!(history(&s).as_secs(), 12);
        s.ocr_fallback = true;
        assert_eq!(history(&s).as_secs(), 29);
        s.full_match = true;
        s.match_clips = false;
        assert_eq!(history(&s).as_secs(), 12);
    }

    #[test]
    fn match_only_retains_test_window_without_long_history() {
        let mut ring = Ring::new(Duration::from_secs(12));
        let start = Instant::now();
        for n in 0..100 {
            for pid in [0x40, 0x41, 0x41] {
                let mut p = [0; PACKET];
                p[1] = pid;
                ring.push(&p, start + Duration::from_secs(n));
            }
        }
        assert_eq!(ring.size, 13 * 3 * PACKET);
        assert_eq!(ring.snapshot(8).unwrap().chunks.len(), 9);
    }

    #[test]
    fn finished_groups_release_spare_capacity_and_preserve_video() {
        let mut ring = Ring::new(Duration::from_secs(94));
        let now = Instant::now();
        let mut pat = [0; PACKET];
        pat[1] = 0x40;
        let mut video = [0; PACKET];
        video[1] = 0x41;
        ring.push(&pat, now);
        for _ in 0..2600 {
            ring.push(&video, now);
        }
        let before = ring.snapshot(8).unwrap();
        ring.push(&pat, now + Duration::from_secs(1));
        let after = ring.snapshot(8).unwrap();
        let finished = &after.chunks[0];
        assert_eq!(finished.len(), 2601 * PACKET);
        assert!(finished.capacity() <= finished.len() + PACKET);
        assert_eq!(before.chunks[0].as_slice(), &finished[..2600 * PACKET]);
        assert_eq!(&finished[2600 * PACKET..], &video);
    }

    #[test]
    fn history_expires_and_snapshots_are_immutable() {
        let mut ring = Ring::new(Duration::from_secs(94));
        let start = Instant::now();
        let mut p = [0; PACKET];
        p[1] = 0x40;
        for n in 0..100 {
            ring.push(&p, start + Duration::from_secs(n));
            p[1] = 1;
            ring.push(&p, start + Duration::from_secs(n));
            p[1] = 0x40;
        }
        assert_eq!(ring.size, 95 * 2 * PACKET);
        assert_eq!(ring.buffered(), Some(Duration::from_secs(94)));
        let saved = ring.snapshot(8).unwrap();
        assert_eq!(saved.start, start + Duration::from_secs(91));
        p[1] = 1;
        ring.push(&p, start + Duration::from_secs(100));
        let mut data = vec![];
        saved.write(&mut data).unwrap();
        assert_eq!(data.len(), 8 * 2 * PACKET);
    }
    #[test]
    #[ignore = "requires FFmpeg"]
    fn rank_stays_in_bottom_left_and_ends_with_capture() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("rank.png");
        crate::overlay::card::publish(
            &path,
            &serde_json::json!({"tier":"PLATINUM","division":"IV","queue":"League client","basis":"Solo/Duo","lp":0}),
        )?;
        let mut cmd = Command::new(Settings::default().ffmpeg);
        cmd.args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=white:s=1280x720:r=30,trim=end_frame=2",
        ]);
        let filter = video_filter(&mut cmd, "[0:v]format=bgra".into(), 1, Some(&path));
        let output = cmd
            .args([
                "-filter_complex",
                &filter,
                "-map",
                "[out]",
                // Allow extra frames to expose a looping badge after capture EOF,
                // but bound the output even if the overlay never stops.
                "-r",
                "30",
                "-frames:v",
                "4",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout.len(), 1280 * 720 * 3);
        for frame in output.stdout.as_chunks::<{ 1280 * 720 * 3 / 2 }>().0 {
            assert!(frame[630 * 1280 + 14] < 100);
            assert!(frame[630 * 1280 + 10] > 220);
            assert!(frame[710 * 1280 + 14] > 220);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires FFmpeg"]
    fn capture_to_discord_preserves_cadence() -> Result<()> {
        for rate in crate::config::FrameRate::ALL {
            let dir = tempfile::tempdir()?;
            let s = Settings {
                library: dir.path().into(),
                frame_rate: rate,
                ..Default::default()
            };
            let fps = rate.fps();
            let input = Command::new(s.ffmpeg_executable()?)
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("testsrc2=size=320x180:rate={fps}"),
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=sample_rate=48000",
                    "-t",
                    "2",
                    "-c:a",
                    "aac",
                    "-c:v",
                    "libx264",
                    "-bf",
                    "0",
                    "-g",
                    &fps.to_string(),
                ])
                .args(MUX)
                .output()?;
            assert!(input.status.success());
            let ring = Mutex::new(Ring::new(Duration::from_secs(30)));
            let (work, jobs) = std::sync::mpsc::sync_channel(1);
            let (ui, _) = std::sync::mpsc::channel();
            receive(
                input.stdout.as_slice(),
                &ring,
                Some(MatchWriter::open(&s, "match", &work, &ui)?),
            );
            let Work::Match {
                raw, folder, title, ..
            } = jobs.try_recv()?
            else {
                panic!("missing recording")
            };
            let full = crate::media::finish_match(&s, &raw, &folder, &title)?;
            let mp4 = crate::media::export(&s, &full)?;
            assert_eq!(crate::media::tracks(&s, &mp4)?, 1);
            assert!(mp4.metadata()?.len() <= 10_000_000);
            let decoded = Command::new(s.ffmpeg_executable()?)
                .args(["-v", "error", "-xerror", "-i"])
                .arg(mp4)
                .args([
                    "-map",
                    "0:v",
                    "-fps_mode",
                    "passthrough",
                    "-f",
                    "framecrc",
                    "-",
                ])
                .output()?;
            assert!(decoded.status.success());
            let frames = std::str::from_utf8(&decoded.stdout)?
                .lines()
                .filter(|l| !l.starts_with('#'))
                .count();
            assert_eq!(frames, 2 * fps as usize);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires FFmpeg"]
    fn recent_groups_decode_independently() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let s = Settings {
            library: dir.path().into(),
            ..Default::default()
        };
        let out = Command::new(s.ffmpeg_executable()?)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=30",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000",
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-map",
                "1:a",
                "-c:a",
                "aac",
                "-t",
                "6",
                "-c:v",
                "libx264",
                "-bf",
                "0",
                "-g",
                "60",
            ])
            .args(MUX)
            .output()?;
        assert!(out.status.success());
        let ring = Mutex::new(Ring::new(Duration::from_secs(94)));
        let (work, jobs) = std::sync::mpsc::sync_channel(1);
        let (ui, _) = std::sync::mpsc::channel();
        let writer = MatchWriter::open(&s, "match", &work, &ui)?;
        receive(&out.stdout[..], &ring, Some(writer));
        let Work::Match {
            raw,
            folder,
            title,
            settings,
            ..
        } = jobs.try_recv()?
        else {
            anyhow::bail!("Expected a finished match")
        };
        assert_eq!(std::fs::read(&raw)?, out.stdout);
        let mut invalid = settings.clone();
        invalid.ffmpeg.clear();
        assert!(crate::media::finish_match(&invalid, &raw, &folder, &title).is_err());
        assert!(raw.exists());
        let full = crate::media::finish_match(&settings, &raw, &folder, &title)?;
        assert!(!raw.exists());
        assert!(crate::media::thumbnail(&s, &full).is_ok());
        use crate::media::AudioEdit::{Separate, Stereo};
        let separate = crate::media::cut(&s, &full, 0., 6., Separate(vec![50, 0]))?;
        assert_eq!(crate::media::tracks(&s, &separate)?, 2);
        let peaks = |file: &std::path::Path, i| crate::media::waveform(&s, file, i, 0.);
        let original = *peaks(&full, 0)?
            .get(10)
            .context("Missing original audio sample")?;
        let adjusted = *peaks(&separate, 0)?
            .get(10)
            .context("Missing adjusted audio sample")?;
        assert!(adjusted > 0 && original.abs_diff(adjusted * 2) <= 2);
        assert!(peaks(&separate, 1)?.iter().all(|&peak| peak == 0));
        let edit = crate::media::cut(&s, &full, 0.25, 1.5, Separate(vec![]))?;
        assert_eq!(crate::media::tracks(&s, &edit)?, 2);
        for (levels, n) in [([0, 0], 0), ([100, 50], 1), ([0, 150], 1)] {
            let output = crate::media::cut(&s, &full, 0., 6., Stereo(levels.to_vec()))?;
            assert_eq!(crate::media::tracks(&s, &output)?, n);
        }
        assert!(crate::media::cut(&s, &full, 0., 1., Stereo(vec![201])).is_err());
        assert_ne!(edit, full);
        assert!(full.exists() && crate::media::thumbnail(&s, &edit).is_ok());
        assert_ne!(
            edit,
            crate::media::cut(&s, &full, 0.25, 1.5, Separate(vec![]))?
        );
        let mut ring = ring
            .into_inner()
            .map_err(|_| anyhow::anyhow!("Replay ring lock poisoned"))?;
        assert_eq!(ring.groups.len(), 3);
        ring.groups.pop_front();
        let clip = crate::media::save_replay(
            &s,
            ring.snapshot(8)?,
            &crate::events::Job::test(None, "Game capture"),
        )?;
        assert_eq!(crate::media::thumbnail(&s, &clip)?.dimensions(), (320, 180));
        let audio = Command::new(s.ffmpeg_executable()?)
            .args(["-v", "error", "-i"])
            .arg(&clip)
            .args(["-map", "0:a:0", "-f", "s16le", "pipe:1"])
            .output()?;
        assert!(
            audio.status.success()
                && audio.stdout.len() > 3 * 48000 * 2
                && audio.stdout.iter().any(|x| *x != 0)
        );
        crate::media::export(&s, &clip)?;
        Ok(())
    }
}
