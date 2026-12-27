//! Game process loopback supplies the clock for optional, bounded WASAPI inputs.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque, io::Write, path::PathBuf, process::ChildStdin, sync::mpsc::Sender,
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
        // The OS validates the opaque window handle on each query.
        unsafe { GetWindowThreadProcessId(self.hwnd as HWND, &mut pid) };
        pid == self.pid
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
    windows().into_iter().find(|w| {
        w.path.file_name().is_some_and(|n| game.accepts(n))
            && unsafe { IsIconic(w.hwnd as HWND) } == 0
    })
}
pub fn available(game: crate::banners::Game) -> bool {
    target(game).is_some()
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

    pub fn stream(self, pipe: ChildStdin) -> Result<()> {
        wasapi::initialize_mta().ok()?;
        let result = self.capture(pipe);
        // All COM objects have been dropped on this worker.
        unsafe { wasapi::deinitialize() };
        result
    }
    fn capture(self, mut pipe: ChildStdin) -> Result<()> {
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
        client.start_stream()?;
        loop {
            event.wait_for_event(1500)?;
            ensure!(self.window.current(), "Game closed");
            while capture.get_next_packet_size()?.unwrap_or_default() > 0 {
                let (frames, _) = capture.read_from_device(&mut data)?;
                if frames == 0 {
                    break;
                }
                let block = &mut data[..frames as usize * 8];
                extras.retain_mut(|(i, input)| {
                    if input.fill().is_err() {
                        let _ = self.warning.send(*i);
                        return false;
                    }
                    true
                });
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
