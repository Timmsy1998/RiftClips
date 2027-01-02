//! Game process loopback supplies the clock for optional, bounded WASAPI inputs.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    io::Write,
    path::PathBuf,
    process::ChildStdin,
    sync::mpsc::Sender,
    time::{Duration, Instant},
};
use wasapi::{AudioClient, Direction, SampleType, StreamMode, WaveFormat};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND},
    System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
    UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible},
};

const GAME: &str = "League of Legends.exe";
pub const LIMIT: usize = 4;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    Microphone,
    Endpoint {
        id: String,
        label: String,
        output: bool,
    },
    Application(PathBuf),
}
impl Source {
    pub fn label(&self) -> &str {
        match self {
            Self::Microphone => "Default microphone",
            Self::Endpoint { label, .. } => label,
            Self::Application(p) => p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Application"),
        }
    }
    fn allowed(&self) -> bool {
        match self {
            Self::Microphone => true,
            Self::Endpoint { id, label, .. } => [id, label].iter().all(|s| {
                !s.trim().is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control)
            }),
            Self::Application(p) => {
                crate::config::local(p)
                    && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                    && !self.label().eq_ignore_ascii_case(GAME)
            }
        }
    }
}
impl Source {
    pub fn selected(&self, sources: &[Self]) -> bool {
        sources.iter().any(|other| match (self, other) {
            (Self::Endpoint { id, .. }, Self::Endpoint { id: other, .. }) => {
                id.eq_ignore_ascii_case(other)
            }
            _ => self == other,
        })
    }
}

pub fn devices() -> Result<Vec<Source>> {
    wasapi::initialize_mta().ok()?;
    let result = enumerate();
    unsafe { wasapi::deinitialize() };
    result
}
fn enumerate() -> Result<Vec<Source>> {
    let enumerator = wasapi::DeviceEnumerator::new()?;
    let mut list = Vec::new();
    for (direction, kind) in [(Direction::Capture, "Input"), (Direction::Render, "Output")] {
        let collection = enumerator.get_device_collection(direction)?;
        for i in 0..collection.get_nbr_devices()? {
            let Ok(device) = collection.get_device_at_index(i) else {
                continue;
            };
            let Ok(id) = device.get_id() else { continue };
            let name = device
                .get_friendlyname()
                .unwrap_or_else(|_| "Unnamed device".into());
            let source = Source::Endpoint {
                id,
                label: format!("{kind} {} · {name}", i + 1),
                output: direction == Direction::Render,
            };
            if source.allowed() {
                list.push(source)
            }
        }
    }
    Ok(list)
}
pub fn validate(sources: &[Source]) -> Result<()> {
    ensure!(
        sources.len() <= LIMIT,
        "Choose up to four additional audio sources"
    );
    for (i, source) in sources.iter().enumerate() {
        ensure!(
            source.allowed() && !source.selected(&sources[..i]),
            "Choose distinct audio sources"
        );
    }
    Ok(())
}

struct Window {
    hwnd: usize,
    pid: u32,
    path: PathBuf,
}
impl Window {
    fn current(&self) -> bool {
        let mut pid = 0;
        // SAFETY: Windows validates the opaque HWND and pid is writable for this call.
        unsafe { GetWindowThreadProcessId(self.hwnd as HWND, &mut pid) };
        pid != 0 && pid == self.pid
    }

    fn visible(&self) -> bool {
        let hwnd = self.hwnd as HWND;
        // SAFETY: Windows owns and validates the EnumWindows handle on each query.
        // Recheck the owner last since a window can close or be reused between calls.
        (unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 }) && self.current()
    }
}
fn windows() -> Vec<Window> {
    unsafe extern "system" fn visit(hwnd: HWND, state: isize) -> i32 {
        // EnumWindows calls synchronously with the caller's live Vec.
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == std::process::id() {
                return 1;
            }
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return 1;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(handle);
            if ok != 0
                && let Ok(path) = String::from_utf16(&buf[..len as usize])
            {
                (*(state as *mut Vec<Window>)).push(Window {
                    hwnd: hwnd as usize,
                    pid,
                    path: path.into(),
                });
            }
        }
        1
    }
    let mut found = Vec::new();
    unsafe { EnumWindows(Some(visit), std::ptr::addr_of_mut!(found) as isize) };
    found
}

pub fn applications() -> Vec<Source> {
    let mut paths: Vec<_> = windows().into_iter().map(|w| w.path).collect();
    paths.sort();
    paths.dedup();
    let mut apps: Vec<_> = paths
        .into_iter()
        .map(Source::Application)
        .filter(Source::allowed)
        .collect();
    apps.sort_by(|a, b| a.label().cmp(b.label()));
    apps
}

pub struct Game {
    pub hwnd: usize,
    window: Window,
    extras: Vec<Source>,
    warning: Sender<usize>,
}
fn target(game: crate::banners::Game) -> Option<Window> {
    windows()
        .into_iter()
        .find(|w| w.path.file_name().is_some_and(|n| game.accepts(n)) && w.visible())
}
// League and TFT share an executable. Resolve their mode separately, only
// when that is the sole visible supported game.
fn unique_game<'a>(
    names: impl Iterator<Item = &'a std::ffi::OsStr>,
) -> Option<crate::banners::Game> {
    use crate::banners::Game::*;
    let mut candidate = None;
    for name in names {
        if let Some(game) = [League, Valorant, Siege]
            .into_iter()
            .find(|g| g.accepts(name))
        {
            if candidate.is_some_and(|previous| previous != game) {
                return None;
            }
            candidate = Some(game);
        }
    }
    candidate
}

pub(crate) fn any_game_visible() -> bool {
    windows()
        .iter()
        .any(|w| w.visible() && unique_game(w.path.file_name().into_iter()).is_some())
}

pub fn detect_game() -> Option<crate::banners::Game> {
    let visible = windows();
    unique_game(
        visible
            .iter()
            .filter(|w| w.visible())
            .filter_map(|w| w.path.file_name()),
    )
}

#[test]
fn expired_window_cannot_be_selected() {
    let expired = Window {
        hwnd: 0,
        pid: std::process::id(),
        path: PathBuf::new(),
    };
    assert!(!expired.current());
    assert!(!expired.visible());
}

#[test]
fn detection_requires_one_supported_title() {
    use crate::banners::Game::*;
    let detect = |names: &[&str]| unique_game(names.iter().map(std::ffi::OsStr::new));
    assert!(detect(&["LeagueClient.exe", "RainbowSix.exe.bak"]).is_none());
    assert!(detect(&["league of legends.exe"]) == Some(League));
    assert!(detect(&["RainbowSix.exe", "RainbowSix_DX12.exe"]) == Some(Siege));
    assert!(detect(&["VALORANT-Win64-Shipping.exe"]) == Some(Valorant));
    assert!(detect(&["RainbowSix.exe", "League of Legends.exe"]).is_none());
}

// This cache is only a presence hint. Game::find still resolves the
// executable and process independently before every capture.
#[derive(Default)]
pub struct Presence(Option<(crate::banners::Game, Window)>);

impl Presence {
    pub fn available(&mut self, game: crate::banners::Game) -> bool {
        if let Some((cached, window)) = &self.0
            && *cached == game
            && window.visible()
        {
            return true;
        }
        self.0 = target(game).map(|window| (game, window));
        self.0.is_some()
    }
}
impl Game {
    pub fn find(
        game: crate::banners::Game,
        extras: &[Source],
        warning: Sender<usize>,
    ) -> Result<Self> {
        validate(extras)?;
        let window = target(game).context("Waiting for a visible game window")?;
        Ok(Self {
            hwnd: window.hwnd,
            window,
            extras: extras.to_vec(),
            warning,
        })
    }

    pub fn stream(self, pipe: ChildStdin, tracks: usize) -> Result<()> {
        wasapi::initialize_mta().ok()?;
        let result = self.capture(pipe, tracks);
        // All COM objects have been dropped on this worker.
        unsafe { wasapi::deinitialize() };
        result
    }
    fn capture(self, mut pipe: ChildStdin, tracks: usize) -> Result<()> {
        ensure!(self.window.current(), "Game closed");
        let mut client = AudioClient::new_application_loopback_client(self.window.pid, true)?;
        let format = WaveFormat::new(32, 32, SampleType::Float, 48000, 2, None);
        client.initialize_client(
            &format,
            Direction::Capture,
            StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: 0,
            },
            None,
        )?;
        let event = client.set_get_eventhandle()?;
        let capture = client.get_audiocaptureclient()?;
        let mut data = vec![0; 48000 * 8 / 4];
        let mut extras: Vec<_> = self
            .extras
            .iter()
            .enumerate()
            .filter_map(|(i, source)| match Input::open(source, &format) {
                Ok(input) => Some((i, input)),
                Err(_) => {
                    let _ = self.warning.send(i);
                    None
                }
            })
            .collect();
        let mut packed = Vec::new();
        client.start_stream()?;
        let started = Instant::now();
        let mut clock = GameClock::default();
        loop {
            event.wait_for_event(AUDIO_TIMEOUT_MS)?;
            ensure!(self.window.current(), "Game closed");
            while capture.get_next_packet_size()?.unwrap_or_default() > 0 {
                let (frames, info) = capture.read_from_device(&mut data)?;
                if frames == 0 {
                    break;
                }
                let timestamp =
                    (!info.flags.timestamp_error && info.timestamp != 0).then_some(info.timestamp);
                let frames = frames as usize;
                let gap = clock.advance(timestamp, started.elapsed(), frames)?;
                let block = restore_gap(&mut pipe, tracks, &mut data, frames, gap)?;
                extras.retain_mut(|(i, input)| {
                    if input.fill().is_err() {
                        let _ = self.warning.send(*i);
                        return false;
                    }
                    if gap > 0 {
                        align_extra(&mut input.pending, (block.len() / 4).min(QUEUE));
                    }
                    true
                });
                if tracks > 1 {
                    pack(
                        &mut packed,
                        block,
                        tracks,
                        extras.iter_mut().map(|(i, input)| (*i, &mut input.pending)),
                    );
                    pipe.write_all(&packed)?;
                    continue;
                }
                if !extras.is_empty() {
                    mix(
                        block,
                        extras.iter_mut().map(|(_, input)| &mut input.pending),
                    );
                }
                pipe.write_all(block)?;
            }
        }
    }
}

// Read optional inputs on the game thread. Empty packets contribute silence.
// Keep at most 100 ms of stereo samples per input to bound clock drift.
const QUEUE: usize = 4800 * 2;
const AUDIO_TIMEOUT_MS: u32 = 1500;
const FRAMES_PER_MS: u64 = 48;

// FFmpeg dates raw PCM by sample count. Losing even a few loopback packets
// permanently stalls video behind audio unless we put the missing time back.
// Process loopback can report index zero and no discontinuity even on loss.
#[derive(Default)]
struct GameClock {
    origin: Option<(u64, u64)>,
    written: u64,
}

impl GameClock {
    fn advance(
        &mut self,
        timestamp: Option<u64>,
        elapsed: Duration,
        frames: usize,
    ) -> Result<usize> {
        // WASAPI timestamps mark the first sample in 100 ns units. Anchor to
        // the first good packet so rounding errors don't accumulate per read.
        let wall = ((elapsed.as_micros() * u128::from(FRAMES_PER_MS) / 1000) as u64)
            .saturating_sub(frames as u64);
        let position = timestamp.and_then(|time| {
            let (start, offset) = *self.origin.get_or_insert((time, self.written));
            let ticks = time.checked_sub(start)?;
            let samples = (u128::from(ticks) * u128::from(FRAMES_PER_MS) + 5000) / 10_000;
            Some(offset + samples as u64)
        });
        // Bound untrusted timestamps against the monotonic clock. When they
        // fail, leave room for queued packets rather than counting a late wake
        // as lost audio. Stop on a stall beyond the existing capture timeout.
        let expected = position
            .filter(|at| at.abs_diff(wall) <= FRAMES_PER_MS * 40)
            .unwrap_or_else(|| wall.saturating_sub(FRAMES_PER_MS * 30));
        let gap = expected.saturating_sub(self.written);
        // Ignore sub-millisecond timestamp jitter.
        let gap = if gap < FRAMES_PER_MS { 0 } else { gap };
        ensure!(
            gap <= FRAMES_PER_MS * u64::from(AUDIO_TIMEOUT_MS),
            "Game audio clock stalled"
        );
        self.written += gap + frames as u64;
        Ok(gap as usize)
    }
}

fn restore_gap<'a>(
    pipe: &mut impl Write,
    tracks: usize,
    data: &'a mut [u8],
    frames: usize,
    gap: usize,
) -> std::io::Result<&'a mut [u8]> {
    // Extra inputs only retain 100 ms. Send older silence directly, then
    // mix the retained portion with the game packet in the existing buffer.
    let retained = gap.min((QUEUE / 2).saturating_sub(frames));
    let mut bytes = (gap - retained) * tracks * 8;
    const SILENCE: [u8; 4096] = [0; 4096];
    while bytes > 0 {
        let len = bytes.min(SILENCE.len());
        pipe.write_all(&SILENCE[..len])?;
        bytes -= len;
    }
    if retained > 0 {
        data.copy_within(..frames * 8, retained * 8);
        data[..retained * 8].fill(0);
    }
    Ok(&mut data[..(frames + retained) * 8])
}

fn align_extra(pending: &mut VecDeque<f32>, samples: usize) {
    let missing = samples.saturating_sub(pending.len());
    if missing > 0 {
        pending.resize(samples, 0.);
        pending.rotate_right(missing);
    }
}

struct Input {
    capture: wasapi::AudioCaptureClient,
    _client: AudioClient,
    window: Option<Window>,
    scratch: Vec<u8>,
    pending: VecDeque<f32>,
}
impl Input {
    fn open(source: &Source, format: &WaveFormat) -> Result<Self> {
        let (mut client, window) = match source {
            Source::Endpoint { id, output, .. } => {
                let device = wasapi::DeviceEnumerator::new()?.get_device(id)?;
                ensure!(
                    (device.get_direction() == Direction::Render) == *output,
                    "Device direction changed"
                );
                (device.get_iaudioclient()?, None)
            }
            Source::Microphone => (
                wasapi::DeviceEnumerator::new()?
                    .get_default_device(Direction::Capture)?
                    .get_iaudioclient()?,
                None,
            ),
            Source::Application(path) => {
                let mut matching = windows().into_iter().filter(|w| w.path == *path);
                let window = matching.next().context("Application unavailable")?;
                ensure!(
                    matching.all(|other| other.pid == window.pid) && window.current(),
                    "Ambiguous application"
                );
                (
                    AudioClient::new_application_loopback_client(window.pid, true)?,
                    Some(window),
                )
            }
        };
        client.initialize_client(
            format,
            Direction::Capture,
            StreamMode::PollingShared {
                autoconvert: true,
                buffer_duration_hns: 1_000_000,
            },
            None,
        )?;
        let capture = client.get_audiocaptureclient()?;
        client.start_stream()?;
        Ok(Self {
            capture,
            _client: client,
            window,
            scratch: vec![0; QUEUE * 4],
            pending: VecDeque::with_capacity(QUEUE),
        })
    }
    fn fill(&mut self) -> Result<()> {
        ensure!(
            self.window.as_ref().is_none_or(Window::current),
            "Application closed"
        );
        for _ in 0..16 {
            if self.capture.get_next_packet_size()?.unwrap_or_default() == 0 {
                break;
            }
            let (frames, _) = self.capture.read_from_device(&mut self.scratch)?;
            if frames == 0 {
                break;
            }
            let count = frames as usize * 2;
            let discard = (self.pending.len() + count).saturating_sub(QUEUE);
            self.pending.drain(..discard);
            self.pending.extend(
                self.scratch[..count * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes(*b)),
            );
        }
        Ok(())
    }
}

// One clock and a fixed stereo slot per source. A disconnected source leaves silence.
fn pack<'a>(
    out: &mut Vec<u8>,
    game: &[u8],
    tracks: usize,
    inputs: impl Iterator<Item = (usize, &'a mut VecDeque<f32>)>,
) {
    let stride = tracks * 8;
    out.clear();
    out.resize(game.len() * tracks, 0);
    for (frame, stereo) in out.chunks_exact_mut(stride).zip(game.as_chunks::<8>().0) {
        frame[..8].copy_from_slice(stereo);
        frame[8..16].copy_from_slice(stereo);
    }
    for (index, input) in inputs {
        for frame in out.chunks_exact_mut(stride) {
            for channel in [0, 4] {
                let extra = input
                    .pop_front()
                    .filter(|v| v.is_finite())
                    .unwrap_or_default();
                let offset = (index + 2) * 8 + channel;
                frame[offset..offset + 4].copy_from_slice(&extra.to_le_bytes());
                let mixed = &mut frame[channel..channel + 4];
                let value = f32::from_le_bytes(mixed[..].try_into().unwrap());
                mixed.copy_from_slice(&(value + extra).to_le_bytes());
            }
        }
    }
    for frame in out.chunks_exact_mut(stride) {
        for sample in frame[..8].as_chunks_mut::<4>().0 {
            *sample = f32::from_le_bytes(*sample).clamp(-1., 1.).to_le_bytes();
        }
    }
}
#[test]
fn missing_sources_do_not_shift_tracks() {
    let mut bytes = Vec::new();
    let game = [0.5f32, -0.25].map(f32::to_le_bytes).concat();
    let mut mic = VecDeque::from([0.75, 0.5]);
    pack(&mut bytes, &game, 4, [(1, &mut mic)].into_iter());
    assert_eq!(
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect::<Vec<_>>(),
        [1., 0.25, 0.5, -0.25, 0., 0., 0.75, 0.5]
    );
}
fn mix<'a>(game: &mut [u8], inputs: impl Iterator<Item = &'a mut VecDeque<f32>>) {
    for pending in inputs {
        for sample in game.as_chunks_mut::<4>().0 {
            let Some(extra) = pending.pop_front() else {
                break;
            };
            if extra.is_finite() {
                let value = f32::from_le_bytes(*sample);
                sample.copy_from_slice(&(value + extra).to_le_bytes());
            }
        }
    }
    for sample in game.as_chunks_mut::<4>().0 {
        let value = f32::from_le_bytes(*sample);
        sample.copy_from_slice(&value.clamp(-1., 1.).to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_audio_recovers_lost_time_once() -> Result<()> {
        let mut clock = GameClock::default();
        let mut packet = |start_ms: u64, read_ms| {
            clock.advance(
                Some(9_000_000 + start_ms * 10_000u64),
                Duration::from_millis(read_ms),
                480,
            )
        };
        assert_eq!(packet(0, 11)?, 0);
        // Three queued packets after a 170 ms stall. Only 140 ms was lost.
        assert_eq!(packet(150, 181)?, 140 * 48);
        assert_eq!(packet(160, 181)?, 0);
        assert_eq!(packet(170, 181)?, 0);
        for i in 18..1000 {
            assert_eq!(packet(i * 10, i * 10 + 12)?, 0);
        }
        assert_eq!(clock.written, 480_000);
        Ok(())
    }

    #[test]
    fn audio_clock_bounds_invalid_timestamps_and_stalls() -> Result<()> {
        let mut clock = GameClock::default();
        for (i, time) in [Some(1000), None, Some(1), Some(u64::MAX)]
            .into_iter()
            .enumerate()
        {
            assert_eq!(
                clock.advance(time, Duration::from_millis(i as u64 * 10 + 15), 480)?,
                0
            );
        }
        assert_eq!(
            clock.advance(None, Duration::from_millis(180), 480)?,
            100 * 48
        );
        assert!(clock.advance(None, Duration::from_secs(4), 480).is_err());
        Ok(())
    }

    #[test]
    fn gap_preserves_recent_game_and_extra_audio_in_their_slots() -> Result<()> {
        for tracks in [1, 3] {
            let mut data = vec![0; QUEUE * 4];
            data[..4].copy_from_slice(&0.5_f32.to_le_bytes());
            let mut pipe = Vec::new();
            let block = restore_gap(&mut pipe, tracks, &mut data, 480, 140 * 48)?;
            assert_eq!(pipe, vec![0; 50 * 48 * tracks * 8]);
            assert_eq!(block.len(), 100 * 48 * 8);
            let mut extra = VecDeque::from(vec![0.25; 20 * 48 * 2]);
            align_extra(&mut extra, block.len() / 4);
            let mut packed = Vec::new();
            let output = if tracks == 1 {
                mix(block, std::iter::once(&mut extra));
                block
            } else {
                pack(&mut packed, block, tracks, std::iter::once((0, &mut extra)));
                packed.as_mut_slice()
            };
            let sample = |ms: usize, track: usize| {
                let i = (ms * 48 * tracks + track) * 8;
                f32::from_le_bytes(output[i..i + 4].try_into().unwrap())
            };
            assert_eq!(sample(79, 0), 0.);
            assert_eq!(sample(80, 0), 0.25);
            assert_eq!(sample(90, 0), 0.75);
            if tracks > 1 {
                assert_eq!(sample(90, 1), 0.5);
                assert_eq!(sample(90, 2), 0.25);
            }
        }
        Ok(())
    }

    #[test]
    fn missing_application_does_not_open_another_source() {
        let dir = tempfile::tempdir().unwrap();
        let source = Source::Application(dir.path().join("absent.exe"));
        let format = WaveFormat::new(32, 32, SampleType::Float, 48000, 2, None);
        assert!(
            matches!(Input::open(&source, &format), Err(e) if e.to_string() == "Application unavailable")
        );
    }

    #[test]
    fn endpoint_identity() {
        let endpoint = |id: &str, name: &str| Source::Endpoint {
            id: id.into(),
            label: name.into(),
            output: true,
        };
        assert!(validate(&[endpoint("a", "Headset"), endpoint("b", "Headset")]).is_ok());
        assert!(validate(&[endpoint("a", "Headset"), endpoint("A", "Renamed")]).is_err());
        assert!(validate(&[endpoint("bad\0id", "Speaker")]).is_err());
    }
    #[test]
    fn audio_source_limits() {
        let mut sources = vec![Source::Microphone];
        assert!(validate(&sources).is_ok());
        assert!(validate(&[Source::Microphone, Source::Microphone]).is_err());
        for path in [
            r"..\app.exe",
            r"\\server\app.exe",
            r"C:\League of Legends.exe",
            r"C:\a.txt",
        ] {
            assert!(validate(&[Source::Application(path.into())]).is_err());
        }
        for i in 0..4 {
            sources.push(Source::Application(format!(r"C:\App{i}.exe").into()));
            assert_eq!(validate(&sources).is_ok(), i < 3);
        }
    }

    #[test]
    fn mix_preserves_game_when_extras_are_short_or_silent() {
        let mut block = [0.25f32, -0.5, 0.5, 0.75]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>();
        let mut inputs = [
            VecDeque::from([0.25, -0.75]),
            VecDeque::from([0.75, 0., -0.25, f32::NAN]),
            VecDeque::new(),
        ];
        mix(&mut block, inputs.iter_mut());
        let result = block
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect::<Vec<_>>();
        assert_eq!(result, [1., -1., 0.25, 0.75]);
        assert!(inputs.iter().all(VecDeque::is_empty));
    }
}
