use crate::config;
use anyhow::{Context, Result, ensure};
use reqwest::{Url, blocking::Client, redirect::Policy};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub const RELEASES: &str = "https://github.com/Timmsy1998/RiftClips/releases/latest";
const API: &str = "https://api.github.com/repos/Timmsy1998/RiftClips/releases/latest";
const MAX_INSTALLER: u64 = 160 * 1024 * 1024;
const MAX_METADATA: u64 = 1024 * 1024;
const ZONE: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
pub(crate) struct Asset {
    pub(crate) name: String,
    pub(crate) size: u64,
    pub(crate) digest: Option<String>,
    pub(crate) browser_download_url: String,
}

impl Release {
    fn newer(&self, current: &str) -> Result<bool> {
        ensure!(!self.draft && !self.prerelease);
        let version = Version::parse(self.tag_name.strip_prefix('v').context("Missing v")?)?;
        ensure!(version.pre.is_empty() && version.build.is_empty());
        Ok(version > Version::parse(current)?)
    }

    fn installer(&self) -> Result<&Asset> {
        let version = self.tag_name.strip_prefix('v').context("Invalid tag")?;
        let name = format!("RiftClips-{version}-windows-x64.exe");
        let mut matches = self.assets.iter().filter(|a| a.name == name);
        let asset = matches.next().context("Missing installer")?;
        ensure!(matches.next().is_none() && (1..=MAX_INSTALLER).contains(&asset.size));
        ensure!(
            asset.browser_download_url
                == format!(
                    "https://github.com/Timmsy1998/RiftClips/releases/download/{}/{name}",
                    self.tag_name
                )
        );
        let hash = asset
            .digest
            .as_deref()
            .and_then(|s| s.strip_prefix("sha256:"))
            .context("Missing SHA-256")?;
        ensure!(hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit()));
        Ok(asset)
    }
}

fn allowed_redirect(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str() == Some("release-assets.githubusercontent.com")
}

pub(crate) fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent("RiftClips")
        .https_only(true)
        .no_proxy()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(120))
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() == 1
                && attempt.previous()[0].host_str() == Some("github.com")
                && allowed_redirect(attempt.url())
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()?)
}

fn latest(client: &Client) -> Result<Release> {
    let response = client.get(API).timeout(Duration::from_secs(15)).send()?;
    ensure!(response.status() == 200);
    let mut json = Vec::new();
    response.take(MAX_METADATA + 1).read_to_end(&mut json)?;
    ensure!(json.len() as u64 <= MAX_METADATA);
    Ok(serde_json::from_slice(&json)?)
}

fn zone_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(":Zone.Identifier");
    name.into()
}

pub struct Installer {
    path: PathBuf,
    // Deny writes and deletion from verification through ShellExecute.
    _lock: File,
}

impl Installer {
    pub(crate) fn verify(path: &Path, asset: &Asset) -> Result<Self> {
        ensure!(!path.is_symlink());
        let mut file = File::options().read(true).share_mode(1).open(path)?;
        ensure!(file.metadata()?.len() == asset.size);
        let mut zone = [0; ZONE.len()];
        File::open(zone_path(path))?.read_exact(&mut zone)?;
        ensure!(zone == ZONE);
        let mut hash = Sha256::new();
        ensure!(io::copy(&mut file, &mut hash)? == asset.size);
        ensure!(asset.digest.as_ref() == Some(&format!("sha256:{:x}", hash.finalize())));
        Ok(Self {
            path: path.into(),
            _lock: file,
        })
    }

    pub fn launch(&self) -> bool {
        self.shell(false)
    }

    pub(crate) fn launch_hidden(&self) -> bool {
        self.shell(true)
    }

    fn shell(&self, hidden: bool) -> bool {
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let args: Vec<_> = "--hidden".encode_utf16().chain([0]).collect();
        let path: Vec<_> = self.path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the absolute, NUL-terminated path lives through this call.
        // Use the Windows shell so Internet-zone warnings remain in effect.
        let result = unsafe {
            ShellExecuteW(
                null_mut(),
                null(),
                path.as_ptr(),
                if hidden { args.as_ptr() } else { null() },
                null(),
                SW_SHOWNORMAL,
            )
        };
        result as isize > 32
    }
}

fn stage(client: &Client, asset: &Asset, dir: &Path) -> Result<Installer> {
    ensure!(config::local(dir));
    fs::create_dir_all(dir)?;
    ensure!(!dir.is_symlink());
    let path = dir.join("RiftClips-Setup.exe");
    if let Ok(cached) = Installer::verify(&path, asset) {
        return Ok(cached);
    }
    let response = client.get(&asset.browser_download_url).send()?;
    ensure!(response.status() == 200);
    cache_download(response, asset, &path)
}

pub(crate) fn cache_download(input: impl Read, asset: &Asset, path: &Path) -> Result<Installer> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context("Missing cache folder")?)?;
    ensure!(io::copy(&mut input.take(asset.size + 1), &mut tmp)? == asset.size);
    tmp.as_file().sync_all()?;
    fs::write(zone_path(tmp.path()), ZONE)?;
    let temp = tmp.into_temp_path();
    Installer::verify(&temp, asset)?;
    temp.persist(path)?;
    Installer::verify(path, asset)
}

pub enum Status {
    Current,
    Available(String, Option<Installer>),
    Failed(&'static str),
}

fn detect_install() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    !cfg!(debug_assertions)
        && config::local(&exe)
        && config::data().parent().is_some_and(|base| {
            exe.as_os_str().eq_ignore_ascii_case(
                base.join(r"Programs\RiftClips Rust\riftclips.exe")
                    .as_os_str(),
            )
        })
        && exe.with_file_name("Uninstall.exe").is_file()
}

fn check(installed: bool) -> Result<Status> {
    let client = client()?;
    let release = latest(&client)?;
    let newer = release.newer(env!("CARGO_PKG_VERSION"))?;
    let dir = config::data().join("updates");
    if !newer {
        if installed && config::local(&dir) && dir.is_dir() && !dir.is_symlink() {
            let path = dir.join("RiftClips-Setup.exe");
            if path.exists() && fs::remove_file(path).is_err() {
                return Ok(Status::Failed(
                    "Up to date. Could not remove the cached installer.",
                ));
            }
        }
        return Ok(Status::Current);
    }
    if !installed {
        return Ok(Status::Available(release.tag_name, None));
    }
    Ok(
        match release
            .installer()
            .and_then(|asset| stage(&client, asset, &dir))
        {
            Ok(setup) => Status::Available(release.tag_name, Some(setup)),
            Err(_) => {
                Status::Failed("Could not download or verify the installer. Check GitHub Releases.")
            }
        },
    )
}

#[derive(Default)]
pub struct Updater {
    pub status: Option<Status>,
    job: Option<JoinHandle<Status>>,
    last: Option<Instant>,
}

impl Updater {
    pub fn installed() -> bool {
        static INSTALLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *INSTALLED.get_or_init(detect_install)
    }
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn start(&mut self) {
        if self.busy() {
            return;
        }
        self.last = Some(Instant::now());
        self.status = None;
        let installed = Self::installed();
        match thread::Builder::new()
            .name("updates".into())
            .spawn(move || {
                check(installed)
                    .unwrap_or(Status::Failed("Could not check GitHub. Try again later."))
            }) {
            Ok(job) => self.job = Some(job),
            Err(_) => self.status = Some(Status::Failed("Could not start the update check.")),
        }
    }

    pub fn poll(&mut self, automatic: bool) {
        if self.job.as_ref().is_some_and(JoinHandle::is_finished) {
            self.status = Some(
                self.job
                    .take()
                    .unwrap()
                    .join()
                    .unwrap_or(Status::Failed("Update check stopped.")),
            );
        }
        if automatic
            && self
                .last
                .is_none_or(|last| last.elapsed() >= Duration::from_secs(86400))
        {
            self.start();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release() -> Release {
        let name = "RiftClips-1.10.0-windows-x64.exe";
        Release {
            tag_name: "v1.10.0".into(),
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                name: name.into(),
                size: 4,
                digest: Some(format!("sha256:{:x}", Sha256::digest(b"test"))),
                browser_download_url: format!(
                    "https://github.com/Timmsy1998/RiftClips/releases/download/v1.10.0/{name}"
                ),
            }],
        }
    }

    #[test]
    fn automatic_checks_respect_preferences_and_cooldown() {
        let mut updater = Updater::default();
        updater.poll(false);
        assert!(!updater.busy());
        updater.last = Some(Instant::now());
        updater.poll(true);
        assert!(!updater.busy());
        let old: config::Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.check_updates, !cfg!(debug_assertions));
        let disabled: config::Settings =
            serde_json::from_str(r#"{"check_updates":false}"#).unwrap();
        assert!(!disabled.check_updates);
    }

    #[test]
    fn only_newer_stable_versions() -> Result<()> {
        let mut r = release();
        assert!(r.newer("1.9.9")?);
        assert!(!r.newer("1.10.0")?);
        assert!(!r.newer("2.0.0")?);
        r.draft = true;
        assert!(r.newer("1.0.0").is_err());
        r.draft = false;
        r.prerelease = true;
        assert!(r.newer("1.0.0").is_err());
        r.prerelease = false;
        for tag in ["", "v2.0.0-beta", "v2.0.0+extra", "v1/../2", "2.0.0"] {
            r.tag_name = tag.into();
            assert!(r.newer("1.0.0").is_err());
        }
        Ok(())
    }

    #[test]
    fn restrict_assets_and_redirects() {
        let mut r = release();
        assert!(r.installer().is_ok());
        r.assets.push(release().assets.pop().unwrap());
        assert!(r.installer().is_err());
        r.assets.pop();
        r.assets[0].browser_download_url.push_str("?redirect");
        assert!(r.installer().is_err());
        let mut r = release();
        r.assets[0].size = MAX_INSTALLER + 1;
        assert!(r.installer().is_err());
        r.assets[0].size = 4;
        r.assets[0].digest = None;
        assert!(r.installer().is_err());
        assert!(allowed_redirect(
            &Url::parse("https://release-assets.githubusercontent.com/file").unwrap()
        ));
        for url in [
            "http://release-assets.githubusercontent.com/file",
            "https://release-assets.githubusercontent.com.example.org/",
            "https://127.0.0.1/",
            "https://release-assets.githubusercontent.com:8443/",
        ] {
            assert!(!allowed_redirect(&Url::parse(url).unwrap()));
        }
    }

    #[test]
    fn verify_download_and_lock_cache_until_launch() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("setup.exe");
        let r = release();
        let asset = r.installer()?;
        fs::write(&path, b"old")?;
        for invalid in ["tes", "test!", "fake"] {
            assert!(cache_download(invalid.as_bytes(), asset, &path).is_err());
            assert_eq!(fs::read(&path)?, b"old");
        }
        let verified = cache_download(&b"test"[..], asset, &path)?;
        assert!(fs::write(&path, b"fake").is_err());
        assert!(fs::remove_file(&path).is_err());
        drop(verified);
        Installer::verify(&path, asset)?;
        fs::write(&path, b"fake")?;
        assert!(Installer::verify(&path, asset).is_err());
        fs::write(&path, b"test")?;
        fs::remove_file(zone_path(&path))?;
        assert!(Installer::verify(&path, asset).is_err());
        Ok(())
    }
}
