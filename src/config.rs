use crate::events::{Rule, defaults};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const PROFILE: &str = if cfg!(debug_assertions) {
    "RiftClips-Rust-Dev"
} else {
    "RiftClips-Rust"
};
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Engine {
    #[default]
    Obs,
    #[serde(alias = "Amd", alias = "Nvidia")]
    Lightweight,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cadence {
    #[default]
    Off,
    Weekly,
    Monthly,
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum MarkStyle {
    Off,
    #[default]
    Label,
    Outline,
    Image,
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Corner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Watermark {
    pub style: MarkStyle,
    pub corner: Corner,
    pub size: u8,
    pub opacity: u8,
    pub image: PathBuf,
}

impl Default for Watermark {
    fn default() -> Self {
        Self {
            style: MarkStyle::Label,
            corner: Corner::TopLeft,
            size: 100,
            opacity: 85,
            image: PathBuf::new(),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Accent {
    Sky,
    Violet,
    Peach,
    #[default]
    #[serde(other)]
    Lime,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub library: PathBuf,
    pub ffmpeg: PathBuf,
    pub obs: PathBuf,
    pub rpc: bool,
    pub rpc_updates: bool,
    pub league: PathBuf,
    pub port: u16,
    pub quality: Quality,
    #[serde(default)]
    pub hevc: bool,
    #[serde(default)]
    pub quick_sync: bool,
    pub resolution: Resolution,
    pub frame_rate: FrameRate,
    pub game: crate::banners::Game,
    pub auto_detect: bool,
    pub banners: bool,
    pub ocr_fallback: bool,
    pub force_hdr: bool,
    pub full_match: bool,
    pub match_clips: bool,
    pub dynamic_clips: bool,
    pub allied_objectives: bool,
    pub start_with_windows: bool,
    pub close_to_tray: bool,
    pub check_updates: bool,
    pub accent: Accent,
    pub high_contrast: bool,
    pub recaps: Cadence,
    pub rank: bool,
    pub rank_avg: bool,
    pub track_lp: bool,
    pub exact_queue: bool,
    pub engine: Engine,
    pub auto_export: bool,
    pub limit_gb: u32,
    pub auto_clean: bool,
    pub cap: u32,
    pub watermark: String,
    pub mark: Watermark,
    pub separate_audio: bool,
    pub audio_sources: Vec<crate::audio::Source>,
    pub rules: std::collections::BTreeMap<String, Rule>,
}

fn bundled_ffmpeg() -> Option<PathBuf> {
    use sha2::{Digest, Sha256};
    static PATH: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let path = env::current_exe().ok()?.parent()?.join("media/ffmpeg.exe");
        let mut file = fs::File::open(&path).ok()?;
        let mut hash = Sha256::new();
        std::io::copy(&mut file, &mut hash).ok()?;
        (format!("{:x}", hash.finalize())
            == "ed8f66cb877087a96f5bbb40a2944f0e764f2ad8870d5cb647360d912e62bc07")
            .then_some(path)
    })
    .clone()
}

impl Default for Settings {
    fn default() -> Self {
        let ffmpeg = bundled_ffmpeg()
            .or_else(|| {
                env::split_paths(&env::var_os("PATH").unwrap_or_default())
                    .filter(|p| local(p))
                    .map(|p| p.join("ffmpeg.exe"))
                    .find(|p| p.is_file())
            })
            .unwrap_or_default();
        Self {
            library: PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default()).join(
                if cfg!(debug_assertions) {
                    r"Videos\RiftClips Dev"
                } else {
                    r"Videos\League of Legends"
                },
            ),
            ffmpeg,
            obs: r"C:\Program Files\obs-studio\bin\64bit\obs64.exe".into(),
            rpc: !cfg!(debug_assertions),
            rpc_updates: !cfg!(debug_assertions),
            league: r"C:\Riot Games\League of Legends".into(),
            port: 4455,
            quality: Quality::default(),
            hevc: false,
            quick_sync: false,
            resolution: Resolution::default(),
            frame_rate: FrameRate::default(),
            game: Default::default(),
            auto_detect: false,
            banners: true,
            ocr_fallback: false,
            force_hdr: false,
            full_match: false,
            match_clips: true,
            dynamic_clips: false,
            allied_objectives: false,
            start_with_windows: !cfg!(debug_assertions),
            close_to_tray: true,
            check_updates: !cfg!(debug_assertions),
            accent: Accent::default(),
            high_contrast: false,
            recaps: Cadence::Off,
            rank: false,
            rank_avg: false,
            track_lp: false,
            exact_queue: false,
            engine: Engine::Obs,
            auto_export: false,
            limit_gb: 0,
            auto_clean: false,
            cap: 10,
            watermark: String::new(),
            mark: Watermark::default(),
            separate_audio: false,
            audio_sources: vec![],
            rules: defaults(),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    Compact,
    #[default]
    Balanced,
    High,
}
impl Quality {
    // Keep peaks within the replay buffer budget even at longest pre-roll.
    pub fn rates(self) -> (&'static str, &'static str) {
        match self {
            Self::Compact => ("2M", "3M"),
            Self::Balanced => ("4M", "5M"),
            Self::High => ("5M", "5M"),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Resolution {
    P540,
    #[default]
    P720,
    P1080,
    P1440,
}

impl Resolution {
    pub const ALL: [Self; 4] = [Self::P540, Self::P720, Self::P1080, Self::P1440];

    pub fn dimensions(self) -> (usize, usize) {
        match self {
            Self::P540 => (960, 540),
            Self::P720 => (1280, 720),
            Self::P1080 => (1920, 1080),
            Self::P1440 => (2560, 1440),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrameRate {
    Fps24 = 24,
    #[default]
    Fps30 = 30,
    Fps60 = 60,
}

impl FrameRate {
    pub const ALL: [Self; 3] = [Self::Fps24, Self::Fps30, Self::Fps60];

    pub fn fps(self) -> u32 {
        self as u32
    }
}

#[cfg(test)]
#[test]
fn video_options_preserve_defaults_and_roundtrip() {
    let mut s: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(s.resolution.dimensions(), (1280, 720));
    assert_eq!(s.frame_rate.fps(), 30);
    for resolution in Resolution::ALL {
        for rate in FrameRate::ALL {
            s.resolution = resolution;
            s.frame_rate = rate;
            let saved = serde_json::to_vec(&s).unwrap();
            let loaded: Settings = serde_json::from_slice(&saved).unwrap();
            assert!(loaded.resolution == resolution && loaded.frame_rate == rate);
        }
    }
    assert!(serde_json::from_str::<Settings>(r#"{"frame_rate":0}"#).is_err());
    assert!(serde_json::from_str::<Settings>(r#"{"resolution":"P9999"}"#).is_err());
}

#[cfg(test)]
#[test]
fn quality_roundtrips_and_preserves_old_bitrate() {
    let mut s: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(s.quality.rates(), ("4M", "5M"));
    for (quality, rate) in [(Quality::Compact, "2M"), (Quality::High, "5M")] {
        s.quality = quality;
        let saved = serde_json::to_vec(&s).unwrap();
        assert_eq!(
            serde_json::from_slice::<Settings>(&saved)
                .unwrap()
                .quality
                .rates()
                .0,
            rate
        );
    }
}

pub fn data() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").expect("Windows Local AppData")).join(PROFILE)
}

fn local_executable(path: &Path, name: &str) -> bool {
    local(path)
        && path
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
}

pub fn local(p: &Path) -> bool {
    use std::path::{Component, Prefix};
    let mut parts = p.components();
    matches!(parts.next(),Some(Component::Prefix(c)) if matches!(c.kind(),Prefix::Disk(_)))
        && p.is_absolute()
        && parts.all(|c| {
            !matches!(c, Component::ParentDir) && !c.as_os_str().to_string_lossy().contains(':')
        })
}

pub fn write(name: &str, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut tmp = tempfile::NamedTempFile::new_in(data())?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(data().join(name))?;
    Ok(())
}

pub fn credential() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new(PROFILE, "OBS")?)
}

pub fn import() -> Result<(u16, String)> {
    let raw = fs::read_to_string(
        PathBuf::from(env::var_os("APPDATA").context("Missing AppData")?)
            .join(r"obs-studio\plugin_config\obs-websocket\config.json"),
    )?;
    let v: serde_json::Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))?;
    let port = v["server_port"].as_u64().unwrap_or(4455);
    let password = v["server_password"].as_str().context("No OBS password")?;
    ensure!(
        (1..=65535).contains(&port) && !password.is_empty(),
        "Check OBS WebSocket settings"
    );
    Ok((port as u16, password.to_owned()))
}

impl Settings {
    // Require an absolute executable path at launch, even for unsaved settings.
    // Callers pass arguments directly to Command, never through a shell.
    pub fn ffmpeg_executable(&self) -> Result<&Path> {
        ensure!(
            local_executable(&self.ffmpeg, "ffmpeg.exe") && self.ffmpeg.is_file(),
            "Choose a local ffmpeg.exe"
        );
        Ok(&self.ffmpeg)
    }

    pub fn load() -> Result<Self> {
        let p = data().join("settings.json");
        if !p.try_exists()? {
            return Ok(Self::default());
        }
        Self::decode(&fs::read(p)?)
    }
    fn decode(bytes: &[u8]) -> Result<Self> {
        #[derive(Deserialize)]
        struct Legacy {
            automatic: Option<bool>,
            rpc_updates: Option<bool>,
        }
        let mut s: Self = serde_json::from_slice(bytes)?;
        if (s.ffmpeg.as_os_str().is_empty() || (local(&s.ffmpeg) && !s.ffmpeg.is_file()))
            && let Some(path) = bundled_ffmpeg()
        {
            s.ffmpeg = path;
        }
        for (k, r) in defaults() {
            s.rules.entry(k).or_insert(r);
        }
        let legacy = serde_json::from_slice::<Legacy>(bytes)?;
        s.rpc_updates = legacy.rpc_updates.unwrap_or(s.check_updates);
        if legacy.automatic == Some(false) {
            for rule in s.rules.values_mut() {
                rule.enabled = false;
            }
        }
        s.validate()?;
        Ok(s)
    }
    pub fn brand(&self) -> Result<&str> {
        ensure!(
            self.watermark.len() <= 32
                && self
                    .watermark
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || b" _-".contains(&ch)),
            "Use up to 32 letters A-Z, digits, spaces, underscores or hyphens for the watermark"
        );
        ensure!(
            (50..=150).contains(&self.mark.size) && (10..=100).contains(&self.mark.opacity),
            "Check watermark size and opacity"
        );
        if self.mark.style == MarkStyle::Image {
            let path = &self.mark.image;
            ensure!(
                local(path)
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("png")),
                "Choose a local PNG for the watermark"
            );
        }
        Ok(self.watermark.trim())
    }
    fn validate(&self) -> Result<()> {
        self.brand()?;
        ensure!(
            local(&self.library) && self.library.parent().is_some(),
            "Choose a local library folder"
        );
        ensure!(
            self.port > 0 && matches!(self.cap, 10 | 50 | 500),
            "Check port and upload limit"
        );
        crate::audio::validate(&self.audio_sources)?;
        for (path, exe) in [(&self.ffmpeg, "ffmpeg.exe"), (&self.obs, "obs64.exe")] {
            ensure!(
                path.as_os_str().is_empty() || local_executable(path, exe),
                "Use a local path to {exe}"
            );
        }
        ensure!(
            !(self.rank
                || self.exact_queue
                || self.tft_events()
                || (self.detecting() && self.banners))
                || local(&self.league),
            "Check League folder"
        );
        ensure!(
            self.rules.values().all(|r| r.before <= 75
                && r.after <= 30
                && (1..=90).contains(&(r.before + r.after))),
            "Each clip must last 1 to 90 seconds"
        );
        Ok(())
    }
    pub fn clip_capacity(&self) -> u64 {
        if self.dynamic_clips {
            90
        } else {
            self.rules
                .values()
                .filter(|r| r.enabled)
                .map(|r| r.before + r.after)
                .max()
                .unwrap_or_default()
        }
    }
    pub fn detecting(&self) -> bool {
        self.engine != Engine::Obs && self.auto_detect
    }
    pub fn capture_enabled(&self) -> bool {
        self.record_match()
            || self.events_enabled()
            || (self.detecting() && (self.banners || self.rules.values().any(|r| r.enabled)))
    }
    pub fn other_game(&self) -> bool {
        self.engine != Engine::Obs && self.game != crate::banners::Game::League
    }
    pub fn record_match(&self) -> bool {
        self.engine != Engine::Obs && self.full_match
    }
    pub fn tft_events(&self) -> bool {
        self.other_game() && self.game == crate::banners::Game::Tft && self.events_enabled()
    }
    pub fn events_enabled(&self) -> bool {
        (!self.record_match() || self.match_clips)
            && if self.other_game() {
                self.banners && (self.game == crate::banners::Game::Tft || self.ocr_fallback)
            } else {
                self.rules.values().any(|r| r.enabled)
            }
    }
    pub fn only_window_changes(&self, saved: &Self) -> bool {
        let mut previous = saved.clone();
        previous.start_with_windows = self.start_with_windows;
        previous.close_to_tray = self.close_to_tray;
        previous.high_contrast = self.high_contrast;
        previous.accent = self.accent;
        self == &previous
    }

    pub fn save_window_preferences(&self, saved: &Self) -> Result<()> {
        ensure!(self.only_window_changes(saved));
        self.persist()
    }

    fn persist(&self) -> Result<()> {
        write("settings.json", &serde_json::to_vec_pretty(self)?)
    }

    pub fn save(&self, password: &str) -> Result<()> {
        self.validate()?;
        if self.capture_enabled() {
            ensure!(self.ffmpeg.is_file(), "Set the FFmpeg executable first");
            if self.engine == Engine::Obs && password.is_empty() {
                credential()?
                    .get_password()
                    .context("Enter an OBS password")?;
            }
        }
        if self.engine == Engine::Obs && !password.is_empty() {
            credential()?
                .set_password(password)
                .context("Cannot save OBS credential")?;
        }
        self.persist()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_preferences_default_on_and_preserve_opt_out() {
        let saved = Settings::decode(b"{}").unwrap();
        assert_eq!(saved.start_with_windows, !cfg!(debug_assertions));
        assert!(saved.close_to_tray);
        let mut draft = saved.clone();
        draft.start_with_windows = false;
        draft.close_to_tray = false;
        draft.accent = Accent::Sky;
        draft.high_contrast = true;
        assert!(draft.only_window_changes(&saved));
        let loaded = Settings::decode(&serde_json::to_vec(&draft).unwrap()).unwrap();
        assert!(loaded.accent == Accent::Sky && loaded.high_contrast);
        assert!(!loaded.start_with_windows && !loaded.close_to_tray);
        draft.port += 1;
        assert!(!draft.only_window_changes(&saved));
    }

    #[test]
    fn ffmpeg_launch_requires_a_local_executable() -> Result<()> {
        let dir = tempfile::Builder::new()
            .prefix("tools & media ")
            .tempdir()?;
        let mut settings = Settings::default();
        for name in ["ffmpeg.cmd", "ffmpeg.bat", "other.exe"] {
            settings.ffmpeg = dir.path().join(name);
            std::fs::write(&settings.ffmpeg, [])?;
            assert!(settings.ffmpeg_executable().is_err());
        }
        settings.ffmpeg = "ffmpeg.exe".into();
        assert!(settings.ffmpeg_executable().is_err());
        settings.ffmpeg = dir.path().join("FFmpeg.exe");
        assert!(settings.ffmpeg_executable().is_err());
        std::fs::write(&settings.ffmpeg, [])?;
        assert_eq!(settings.ffmpeg_executable()?, settings.ffmpeg);
        Ok(())
    }

    #[test]
    fn reject_unsafe_or_inconsistent_settings() {
        for data in [
            r#"{"port":0}"#,
            r#"{"library":"C:\\"}"#,
            r#"{"ffmpeg":"C:\\Tools\\other.exe"}"#,
            r#"{"rules":{"Kill":{"enabled":true,"before":75,"after":30}}}"#,
        ] {
            let s: Settings = serde_json::from_str(data).unwrap();
            assert!(s.validate().is_err());
        }
    }

    #[test]
    fn credentials_are_separate() {
        let s: Settings = serde_json::from_str(r#"{"password":"test-only"}"#).unwrap();
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("test-only"));
        assert_eq!(s.rules.len(), crate::events::EVENTS.len());
        assert!(!s.full_match && !s.rank && s.events_enabled());
    }

    #[test]
    fn ocr_requires_explicit_consent() {
        use crate::banners::Game;
        let mut s = Settings::decode(br#"{"engine":"Lightweight","banners":true}"#).unwrap();
        assert!(!s.ocr_fallback);
        for game in [Game::Valorant, Game::Siege] {
            s.game = game;
            assert!(!s.events_enabled());
            s.ocr_fallback = true;
            assert!(s.events_enabled());
            s.ocr_fallback = false;
        }
        s.game = Game::Tft;
        assert!(s.tft_events());
        s.banners = false;
        assert!(!s.tft_events());
    }

    #[test]
    fn independent_rpc_preferences() {
        let upgraded = Settings::decode(br#"{"check_updates":false}"#).unwrap();
        assert_eq!(upgraded.rpc, !cfg!(debug_assertions));
        assert!(!upgraded.rpc_updates);
        let chosen =
            Settings::decode(br#"{"rpc":false,"rpc_updates":true,"check_updates":false}"#).unwrap();
        assert!(!chosen.rpc && chosen.rpc_updates && !chosen.check_updates);
    }

    #[test]
    fn recording_preferences() {
        let mut s = Settings::decode(br#"{"automatic":false}"#).unwrap();
        assert!(!s.events_enabled());
        assert!(!serde_json::to_string(&s).unwrap().contains("automatic"));
        s.rules = defaults();
        s.full_match = true;
        s.match_clips = false;
        assert!(s.events_enabled() && !s.record_match());
        for old in ["Amd", "Nvidia", "Lightweight"] {
            assert!(
                serde_json::from_value::<Engine>(serde_json::json!(old)).unwrap()
                    == Engine::Lightweight
            );
        }
        s.engine = Engine::Lightweight;
        assert!(s.record_match() && !s.events_enabled());
        s.full_match = false;
        assert!(s.events_enabled());
    }
}
