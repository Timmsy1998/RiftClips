//! Only use the pinned release archive. Never launch a loose executable or
//! load plugins from a user-supplied llama directory.
use super::*;
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{fs, io::Cursor, os::windows::fs::OpenOptionsExt, path::PathBuf};

struct Archive {
    name: &'static str,
    size: u64,
    hash: &'static str,
}

const CPU: Archive = Archive {
    name: "llama-b13918-bin-win-cpu-x64.zip",
    size: 27_848_954,
    hash: "4b7618063ae02a49925dc62a1561362bababd22e7f0130443bf6a4016b51f51f",
};
const VULKAN: Archive = Archive {
    name: "llama-b13918-bin-win-vulkan-x64.zip",
    size: 31_278_230,
    hash: "dc5e93ecd7edcd336acbe928159e751d36d0cfa7ccac6e27a80f2379618faebd",
};

fn archive(vulkan: bool) -> &'static Archive {
    if vulkan { &VULKAN } else { &CPU }
}

impl Archive {
    fn location(&self) -> Option<PathBuf> {
        let local = config::data().join(self.name);
        let bundled = std::env::current_exe().ok()?.parent()?.join(self.name);
        [bundled, local].into_iter().find(|p| {
            p.symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() == self.size)
        })
    }
    fn check(&self, bytes: &[u8]) -> Result<()> {
        ensure!(
            bytes.len() as u64 == self.size && format!("{:x}", Sha256::digest(bytes)) == self.hash
        );
        Ok(())
    }
}
pub fn present(vulkan: bool) -> bool {
    archive(vulkan).location().is_some()
}

fn host(host: &str) -> bool {
    matches!(
        host,
        "github.com" | "release-assets.githubusercontent.com" | "objects.githubusercontent.com"
    )
}

// Portable single-executable installs and Vulkan users need the archive too.
pub fn install(vulkan: bool, stop: &impl Fn() -> bool) -> Result<()> {
    let file = archive(vulkan);
    if file.location().is_some() {
        return Ok(());
    }
    crate::media::space::check(&config::data(), file.size)?;
    interruptible(stop, async {
        let client = reqwest::Client::builder()
            .https_only(true)
            .no_proxy()
            .timeout(Duration::from_secs(240))
            .redirect(reqwest::redirect::Policy::custom(|a| {
                if a.previous().len() < 4
                    && a.url().scheme() == "https"
                    && a.url().host_str().is_some_and(host)
                {
                    a.follow()
                } else {
                    a.stop()
                }
            }))
            .build()?;
        let url = format!(
            "https://github.com/ggml-org/llama.cpp/releases/download/b13918/{}",
            file.name
        );
        let mut res = client.get(url).send().await?;
        ensure!(res.status() == 200 && res.content_length().is_none_or(|n| n == file.size));
        let mut bytes = Vec::with_capacity(file.size as usize);
        while let Some(block) = res.chunk().await? {
            ensure!(!stop() && bytes.len() + block.len() <= file.size as usize);
            bytes.extend_from_slice(&block);
        }
        file.check(&bytes)?;
        config::write(file.name, &bytes)
    })
}

// A fresh directory excludes stale or injected DLLs from previous releases.
// Its lifetime covers the child process only.
pub fn unpack(vulkan: bool, stop: &impl Fn() -> bool) -> Result<tempfile::TempDir> {
    let file = archive(vulkan);
    let f = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(file.location().context("missing runtime")?)?;
    let mut bytes = Vec::with_capacity(file.size as usize);
    f.take(file.size + 1).read_to_end(&mut bytes)?;
    file.check(&bytes)?;
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
    let dir = tempfile::tempdir_in(config::data())?;
    for i in 0..zip.len() {
        ensure!(!stop());
        let mut member = zip.by_index(i)?;
        let member_name = member.name()?;
        let name = member_name.as_ref();
        if !(matches!(
            name,
            "llama-completion.exe"
                | "llama-completion-impl.dll"
                | "llama.dll"
                | "llama-common.dll"
                | "ggml.dll"
                | "ggml-base.dll"
                | "libomp.dll"
                | "mtmd.dll"
                | "LICENSE-LLVM-OpenMP"
        ) || (vulkan && name == "ggml-vulkan.dll")
            || (name.starts_with("ggml-cpu-")
                && name.ends_with(".dll")
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-.".contains(&c))))
        {
            continue;
        }
        crate::media::space::check(dir.path(), member.size())?;
        let mut out = fs::File::create_new(dir.path().join(name))?;
        std::io::copy(&mut member, &mut out)?;
    }
    ensure!(dir.path().join("llama-completion.exe").is_file());
    Ok(dir)
}

#[test]
fn reject_unverified_runtime() {
    assert!(!host("github.com.invalid"));
    assert!(CPU.check(b"bad").is_err());
    assert!(VULKAN.check(b"bad").is_err());
}

// A release smoke test can point this at the signed-off archive from packaging.
// The hash is checked inside unpack before any downloaded code can execute.
#[test]
fn packaged_runtime() {
    let Some(archive) = std::env::var_os("RIFTCLIPS_COACH_RUNTIME_TEST") else {
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "coach::runtime::launch_verified_runtime",
            "--nocapture",
        ])
        .env("LOCALAPPDATA", root.path())
        .env("RIFTCLIPS_COACH_RUNTIME_ROOT", root.path())
        .env("RIFTCLIPS_COACH_RUNTIME_TEST", archive)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(
        root.path()
            .join(config::data().file_name().unwrap())
            .join(CPU.name)
            .is_file()
    );
}

#[test]
fn launch_verified_runtime() {
    let Some(root) = std::env::var_os("RIFTCLIPS_COACH_RUNTIME_ROOT") else {
        return;
    };
    assert_eq!(config::data().parent(), Some(std::path::Path::new(&root)));
    fs::create_dir(config::data()).unwrap();
    fs::copy(
        std::env::var_os("RIFTCLIPS_COACH_RUNTIME_TEST").unwrap(),
        config::data().join(CPU.name),
    )
    .unwrap();
    assert!(present(false));
    let dir = unpack(false, &|| false).unwrap();
    let result = std::process::Command::new(dir.path().join("llama-completion.exe"))
        .arg("--version")
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    dir.close().unwrap();
    if std::env::var_os("RIFTCLIPS_COACH_TRANSFER_TEST").is_some() {
        // Fresh isolated profile. Exercise automatic setup and the persistent
        // switch without downloading the entire model or reading match data.
        let mut service = Service::new(&Settings::default());
        let wait_for_bytes = |service: &Service, min: u64| {
            let start = Instant::now();
            while service.progress.load(Ordering::Relaxed) < min {
                assert!(
                    start.elapsed() < Duration::from_secs(45),
                    "{}",
                    service.view.lock().unwrap().status
                );
                thread::sleep(Duration::from_millis(50));
            }
        };
        wait_for_bytes(&service, 1024 * 1024);
        let mut prefs = service.prefs;
        prefs.ai = false;
        service.configure(prefs);
        drop(service);
        let saved = model::partial().metadata().unwrap().len();
        assert!(saved >= 1024 * 1024 && !model::path().exists());
        let mut service = Service::new(&Settings::default());
        assert!(service.prefs.enabled && !service.prefs.ai);
        prefs.ai = true;
        service.configure(prefs);
        wait_for_bytes(&service, saved + 1024 * 1024);
        drop(service);
        assert!(model::partial().metadata().unwrap().len() > saved && !model::path().exists());
        model::remove().unwrap();
        assert!(!model::partial().exists());
    }
}
