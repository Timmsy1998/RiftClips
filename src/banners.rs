//! Experimental, on-device recognition of visible English game banners.
//! The detector owns a separate low-rate capture so OCR never stalls recording.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsStr,
    io::Read,
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Globalization::Language,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    core::HSTRING,
};

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Game {
    #[default]
    League,
    Tft,
    Valorant,
    Siege,
}
impl Game {
    pub fn label(self) -> &'static str {
        match self {
            Self::League => "League",
            Self::Tft => "Teamfight Tactics",
            Self::Valorant => "Valorant",
            Self::Siege => "Rainbow Six Siege",
        }
    }
    pub fn accepts(self, name: &OsStr) -> bool {
        let allowed: &[&str] = match self {
            Self::League | Self::Tft => &["League of Legends.exe"],
            Self::Valorant => &["VALORANT-Win64-Shipping.exe"],
            Self::Siege => &[
                "RainbowSix.exe",
                "RainbowSix_Vulkan.exe",
                "RainbowSix_DX11.exe",
                "RainbowSix_DX12.exe",
            ],
        };
        allowed.iter().any(|exe| name.eq_ignore_ascii_case(exe))
    }
    fn event(self, text: &str) -> Option<&'static str> {
        let key: String = text
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| c.to_ascii_uppercase())
            .collect();
        match (self, key.as_str()) {
            (Self::Tft, "CHOOSEANAUGMENT" | "AUGMENTSELECTION" | "SELECTANAUGMENT") => {
                Some("Augment selection")
            }
            (Self::Tft, "CHOOSEAPORTAL" | "PORTALSELECTION") => Some("Portal selection"),
            (Self::Valorant, "ACE") => Some("Ace"),
            (Self::Valorant, "CLUTCH") => Some("Clutch"),
            (Self::Valorant, "FLAWLESS") => Some("Flawless"),
            (Self::Valorant, "SPIKEPLANTED") => Some("Spike planted"),
            (Self::Valorant, "WON") => Some("Round won"),
            (Self::Valorant, "LOST") => Some("Round lost"),
            (Self::Siege, "DEFUSERPLANTED" | "DEFUSERISACTIVE" | "DEFUSERISPLANTED") => {
                Some("Defuser planted")
            }
            (Self::Siege, "MATCHVICTORY") => Some("Match victory"),
            (Self::Siege, "MATCHDEFEAT") => Some("Match defeat"),
            (Self::Siege, s) => {
                for (word, event) in [("WON", "Round won"), ("LOST", "Round lost")] {
                    let number = s
                        .strip_prefix("ROUND")
                        .and_then(|v| v.strip_suffix(word))
                        .or_else(|| s.strip_prefix(word)?.strip_prefix("ROUND"));
                    if number.is_some_and(|v| v.parse::<u8>().is_ok_and(|n| (1..=99).contains(&n)))
                    {
                        return Some(event);
                    }
                }
                None
            }
            (Self::Tft | Self::Valorant, "VICTORY") => Some("Victory"),
            (Self::Tft | Self::Valorant, "DEFEAT") => Some("Defeat"),
            _ => None,
        }
    }
}

fn recognize(engine: &OcrEngine, frame: &[u8], game: Game) -> Result<Option<&'static str>> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(frame)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Gray8,
        960,
        432,
    )?;
    let lines = engine.RecognizeAsync(&bitmap)?.join()?.Lines()?;
    for i in 0..lines.Size()? {
        if let Some(event) = game.event(&lines.GetAt(i)?.Text()?.to_string_lossy()) {
            return Ok(Some(event));
        }
    }
    Ok(None)
}

fn watch(mut pipe: impl Read, game: Game, tx: mpsc::SyncSender<&'static str>) -> Result<()> {
    wasapi::initialize_mta().ok()?;
    let engine =
        OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&HSTRING::from("en-US"))?)?;
    let mut frame = vec![0; 960 * 432];
    let mut previous = vec![0; frame.len()];
    let mut initialized = false;
    let mut result = None;
    let mut seen = std::collections::HashMap::<_, Instant>::new();
    loop {
        pipe.read_exact(&mut frame)?;
        // Reuse the result only for identical pixels. Keep refreshing the
        // suppression timer while a banner remains on screen.
        if !initialized || frame != previous {
            result = recognize(&engine, &frame, game)?;
            std::mem::swap(&mut previous, &mut frame);
            initialized = true;
        }
        if let Some(event) = result {
            let last = seen.insert(event, Instant::now());
            if last.is_none_or(|t| t.elapsed() > Duration::from_secs(12)) {
                tx.try_send(event)?;
            }
        }
    }
}

pub struct Detector {
    child: Child,
    reader: Option<thread::JoinHandle<Result<()>>>,
    pub events: mpsc::Receiver<&'static str>,
}
impl Detector {
    pub fn start(s: &crate::config::Settings, hwnd: usize) -> Result<Self> {
        ensure!(s.game != Game::League && hwnd != 0, "Invalid target");
        let filter = format!(
            "gfxcapture=hwnd={hwnd}:max_framerate=2:width=1280:height=720:resize_mode=scale_aspect:display_border=1,hwdownload,format=bgra,scale=1280:720,crop=960:432:160:0[scan]"
        );
        let mut child = Command::new(s.ffmpeg_executable()?)
            .creation_flags(0x08000000)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-filter_complex_threads",
                "1",
                "-filter_complex",
                &filter,
                "-map",
                "[scan]",
                "-c:v",
                "rawvideo",
                "-threads:v",
                "1",
                "-pix_fmt",
                "gray",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let pipe = child.stdout.take().expect("piped stdout");
        let (tx, events) = mpsc::sync_channel(4);
        let game = s.game;
        let reader = thread::Builder::new()
            .spawn(move || watch(pipe, game, tx))
            .inspect_err(|_| {
                let _ = child.kill();
                let _ = child.wait();
            })?;
        Ok(Self {
            child,
            reader: Some(reader),
            events,
        })
    }
    pub fn stopped(&self) -> bool {
        self.reader
            .as_ref()
            .is_none_or(thread::JoinHandle::is_finished)
    }
}
impl Drop for Detector {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}
#[test]
fn title_specific_banners() {
    use Game::*;
    assert_eq!(Tft.event("Choose an Augment"), Some("Augment selection"));
    assert_eq!(
        Valorant.event("S P I K E   P L A N T E D"),
        Some("Spike planted")
    );
    assert_eq!(Siege.event("ROUND 3 WON"), Some("Round won"));
    assert_eq!(Siege.event("Lost Round 10"), Some("Round lost"));
    assert_eq!(Siege.event("I won round 1"), None);
    assert_eq!(League.event("Victory"), None);
    assert_eq!(Tft.event("ACE"), None);
    assert!(!Valorant.accepts(OsStr::new("VALORANT.exe")));
    assert!(Siege.accepts(OsStr::new("rainbowsix.exe")));
}

#[test]
#[ignore = "requires Windows English OCR"]
fn read_rendered_banners() -> Result<()> {
    use ab_glyph::{Font, FontRef, ScaleFont, point};
    let font = FontRef::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT)?;
    let scale = font.as_scaled(60.);
    for (game, text) in [
        (Game::Tft, "Choose an Augment"),
        (Game::Valorant, "SPIKE PLANTED"),
        (Game::Siege, "ROUND 3 WON"),
    ] {
        let mut image = image::GrayImage::new(960, 432);
        let mut x = 150.;
        for c in text.chars() {
            let mut glyph = scale.scaled_glyph(c);
            glyph.position = point(x, 180.);
            x += scale.h_advance(glyph.id);
            if let Some(outline) = font.outline_glyph(glyph) {
                let b = outline.px_bounds();
                outline.draw(|dx, dy, coverage| {
                    let v = (coverage * 255.) as u8;
                    image.put_pixel(b.min.x as u32 + dx, b.min.y as u32 + dy, image::Luma([v]));
                });
            }
        }
        let (tx, rx) = mpsc::sync_channel(4);
        let bytes = image.as_raw().repeat(2);
        let error = watch(&bytes[..], game, tx).unwrap_err();
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            [game.event(text).unwrap()],
            "{text} {error}"
        );
    }
    Ok(())
}
