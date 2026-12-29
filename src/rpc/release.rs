//! Haze signs the raw SHA-256 digest of each asset with Ed25519.
use crate::{
    config,
    updater::{self, Asset, Installer},
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::blocking::Client;
use ring::signature::{ED25519, UnparsedPublicKey};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{fs, io::Read, path::Path, time::Duration};

const API: &str = "https://api.github.com/repos/Its-Haze/league-rpc/releases/latest";
const DOWNLOAD: &str = "https://github.com/Its-Haze/league-rpc/releases/download";
const NAME: &str = "league-rpc-windows-amd64.bin";
// internal/updates/keys/update-public.pem at v4.1.0, raw Ed25519 public key.
// Key rotation requires an independently reviewed RiftClips release.
const KEY: &str = "gHrL6vG6+madLuoGX4kc+fHXPf3X7yU0Cf7mN+aipg4=";
const INDEX: &str = "league-rpc-cache.json";

#[derive(Deserialize, Serialize, Clone)]
struct Release {
    version: String,
    size: u64,
    sha256: String,
    signature: String,
}

fn decode<const N: usize>(s: &str) -> Result<[u8; N]> {
    ensure!(s.len() == 2 * N && s.bytes().all(|b| b.is_ascii_hexdigit()));
    let mut bytes = [0; N];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16)?;
    }
    Ok(bytes)
}

fn stable(s: &str) -> Result<Version> {
    let v = Version::parse(s)?;
    ensure!(v.pre.is_empty() && v.build.is_empty());
    Ok(v)
}

impl Release {
    fn asset(&self) -> Result<Asset> {
        let version = stable(&self.version)?;
        ensure!((1..=64 * 1024 * 1024).contains(&self.size));
        UnparsedPublicKey::new(&ED25519, STANDARD.decode(KEY)?)
            .verify(
                &decode::<32>(&self.sha256)?,
                &decode::<64>(&self.signature)?,
            )
            .map_err(|_| anyhow::anyhow!("Invalid LeagueRPC signature"))?;
        Ok(Asset {
            name: NAME.into(),
            size: self.size,
            digest: Some(format!("sha256:{}", self.sha256)),
            browser_download_url: format!("{DOWNLOAD}/v{version}/{NAME}"),
        })
    }
}

fn fetch(http: &Client, url: &str, limit: u64) -> Result<Vec<u8>> {
    let response = http.get(url).timeout(Duration::from_secs(15)).send()?;
    ensure!(response.status() == 200);
    let mut bytes = Vec::new();
    response.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit);
    Ok(bytes)
}

fn signature(list: &str) -> Result<String> {
    let mut matches = list
        .lines()
        .filter_map(|l| l.split_once("  "))
        .filter(|(_, name)| *name == NAME);
    let sig = matches.next().context("No Windows signature")?.0;
    ensure!(matches.next().is_none());
    Ok(sig.into())
}

fn latest(http: &Client, current: &Version) -> Result<Option<Release>> {
    #[derive(Deserialize)]
    struct Metadata {
        tag_name: String,
        draft: bool,
        prerelease: bool,
        assets: Vec<Asset>,
    }
    let meta: Metadata = serde_json::from_slice(&fetch(http, API, 1024 * 1024)?)?;
    ensure!(!meta.draft && !meta.prerelease);
    let v = stable(meta.tag_name.strip_prefix('v').context("Missing version")?)?;
    if v <= *current {
        return Ok(None);
    }
    let mut assets = meta.assets.iter().filter(|a| a.name == NAME);
    let asset = assets.next().context("Missing binary")?;
    ensure!(
        assets.next().is_none() && asset.browser_download_url == format!("{DOWNLOAD}/v{v}/{NAME}")
    );
    let signatures = fetch(http, &format!("{DOWNLOAD}/v{v}/SHA256SUMS.sig"), 16384)?;
    let release = Release {
        version: v.to_string(),
        size: asset.size,
        sha256: asset
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .context("Missing digest")?
            .into(),
        signature: signature(std::str::from_utf8(&signatures)?)?,
    };
    release.asset()?;
    Ok(Some(release))
}

#[derive(Serialize, Deserialize)]
struct Cache {
    release: Release,
    alternate: bool,
}
impl Cache {
    fn path(&self, dir: &Path) -> std::path::PathBuf {
        dir.join(if self.alternate {
            "LeagueRPC-B.exe"
        } else {
            "LeagueRPC-A.exe"
        })
    }
    fn read(dir: &Path) -> Result<Self> {
        let f = fs::File::open(dir.join(INDEX))?;
        ensure!(f.metadata()?.len() < 4096);
        let entry: Self = serde_json::from_reader(f.take(4096))?;
        entry.release.asset()?;
        Ok(entry)
    }
    fn install(&self, http: &Client, dir: &Path) -> Result<Installer> {
        let asset = self.release.asset()?;
        let response = http.get(&asset.browser_download_url).send()?;
        ensure!(response.status() == 200);
        let verified = updater::cache_download(response, &asset, &self.path(dir))?;
        config::write(INDEX, &serde_json::to_vec(self)?)?;
        Ok(verified)
    }
}

fn bundled() -> Result<Release> {
    let release: Release = serde_json::from_str(include_str!("release.json"))?;
    release.asset()?;
    Ok(release)
}

pub(super) struct Ready {
    pub binary: Installer,
    pub version: String,
    pub offline: bool,
}

// Alternate slots allow an update while the previous executable is running.
// Publish the new pointer only after verifying the complete, zone-marked file.
pub(super) fn prepare(check: bool) -> Result<Ready> {
    let dir = config::data();
    ensure!(config::local(&dir) && !dir.is_symlink());
    let pin = bundled()?;
    let cached = Cache::read(&dir).ok();
    let alternate = cached.as_ref().is_none_or(|c| !c.alternate);
    let base = match cached {
        Some(c) if stable(&c.release.version)? > stable(&pin.version)? => c.release,
        _ => pin,
    };
    let version = stable(&base.version)?;
    let mut offline = false;
    if check {
        let update = (|| -> Result<Option<Ready>> {
            let http = updater::client()?;
            let Some(release) = latest(&http, &version)? else {
                return Ok(None);
            };
            let next = Cache { release, alternate };
            let binary = next.install(&http, &dir)?;
            Ok(Some(Ready {
                binary,
                version: next.release.version,
                offline: false,
            }))
        })();
        match update {
            Ok(Some(ready)) => return Ok(ready),
            Err(_) => offline = true,
            _ => {}
        }
    }
    let old = Cache {
        release: base,
        alternate: !alternate,
    };
    let binary = match Installer::verify(&old.path(&dir), &old.release.asset()?) {
        Ok(file) => file,
        Err(_) => Cache {
            release: old.release.clone(),
            alternate,
        }
        .install(&updater::client()?, &dir)?,
    };
    Ok(Ready {
        binary,
        version: old.release.version,
        offline,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_rejects_corrupt_index_and_uses_distinct_slots() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let index = dir.path().join(INDEX);
        let mut cache = Cache {
            release: bundled()?,
            alternate: false,
        };
        fs::write(&index, serde_json::to_vec(&cache)?)?;
        let first = Cache::read(dir.path())?.path(dir.path());
        cache.alternate = true;
        assert_ne!(first, cache.path(dir.path()));
        cache.release.sha256 = "00".repeat(32);
        fs::write(&index, serde_json::to_vec(&cache)?)?;
        assert!(Cache::read(dir.path()).is_err());
        fs::write(&index, [0; 4096])?;
        assert!(Cache::read(dir.path()).is_err());
        Ok(())
    }
    #[test]
    fn verify_haze_release_and_reject_tampering() -> Result<()> {
        let mut r = bundled()?;
        let line = format!("{}  {NAME}\n", r.signature);
        assert_eq!(signature(&line)?, r.signature);
        assert!(signature(&line.repeat(2)).is_err());
        assert!(signature("abc  other.exe").is_err());
        r.sha256 = "00".repeat(32);
        assert!(r.asset().is_err());
        r = bundled()?;
        r.signature = "00".repeat(64);
        assert!(r.asset().is_err());
        assert!(stable("4.1.1-rc.1").is_err());
        assert!(stable("../v4").is_err());
        Ok(())
    }
}
