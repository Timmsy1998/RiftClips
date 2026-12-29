//! Retry in the packaged FFplay when Windows cannot play a recording.
use super::native;
use anyhow::{Result, anyhow, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io,
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread::{Builder, JoinHandle},
};

const SHA256: &str = "b548206c6ecfef75675816c04eda3ca7414dea31ce02ddfc016fd804e0c6a897";

fn verify(path: PathBuf) -> Result<(PathBuf, File)> {
    // Keep the executable open without write/delete sharing until CreateProcess.
    let mut file = File::options().read(true).share_mode(1).open(&path)?;
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash)?;
    ensure!(format!("{:x}", hash.finalize()) == SHA256, "Invalid player");
    Ok((path, file))
}

#[derive(Default)]
pub(super) enum Playback {
    #[default]
    Idle,
    Checking(JoinHandle<Result<(PathBuf, File)>>),
    Playing(Process, JoinHandle<io::Result<u64>>),
}

impl Playback {
    pub(super) fn finished(&mut self, clip: &Path) -> Result<bool> {
        *self = match std::mem::take(self) {
            Self::Idle => {
                let exe = std::env::current_exe()?;
                let path = exe.with_file_name("media").join("ffplay.exe");
                Self::Checking(Builder::new().spawn(move || verify(path))?)
            }
            Self::Checking(task) if task.is_finished() => {
                let (path, _lock) = task.join().map_err(|_| anyhow!("Verification failed"))??;
                Self::start(&path, clip, 0)?
            }
            Self::Playing(mut child, errors) if errors.is_finished() => {
                let Some(status) = child.0.try_wait()? else {
                    *self = Self::Playing(child, errors);
                    return Ok(false);
                };
                // FFplay can exit successfully even after rejecting a broken file.
                let bytes = errors.join().map_err(|_| anyhow!("Player read failed"))??;
                ensure!(status.success() && bytes == 0, "Playback failed");
                return Ok(true);
            }
            pending => pending,
        };
        Ok(false)
    }

    fn start(path: &Path, clip: &Path, loops: u32) -> Result<Self> {
        native::validate(clip)?;
        let format = if clip
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("mkv"))
        {
            "matroska"
        } else {
            "mov"
        };
        let mut cmd = Command::new(path);
        #[cfg(test)]
        cmd.env("SDL_VIDEODRIVER", "dummy")
            .env("SDL_AUDIODRIVER", "dummy")
            .env("SDL_RENDER_DRIVER", "software");
        let mut child = cmd
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .args([
                "-hide_banner",
                "-nostats",
                "-loglevel",
                "error",
                "-autoexit",
                "-loop",
                &loops.to_string(),
                "-window_title",
                "RiftClips - Compatibility player",
                "-protocol_whitelist",
                "file",
                "-f",
                format,
                "-i",
            ])
            .arg(clip)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut stderr = child.stderr.take().expect("piped stderr");
        // Drain without accumulating diagnostics or exposing private paths.
        let errors = Builder::new()
            .spawn(move || io::copy(&mut stderr, &mut io::sink()))
            .inspect_err(|_| stop(&mut child))?;
        Ok(Self::Playing(Process(child), errors))
    }
}

fn stop(child: &mut Child) {
    if child.kill().is_ok() {
        let _ = child.wait();
    }
}

pub(super) struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        stop(&mut self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires scripts/ffmpeg.ps1"]
    fn bundled_player_decodes_video_and_reports_corruption() -> Result<()> {
        use std::time::{Duration, Instant};
        let (exe, _lock) = verify(std::env::current_dir()?.join("target/media/ffplay.exe"))?;
        let dir = tempfile::tempdir()?;
        let clip = dir.path().join("sample video.mkv");
        ensure!(
            Command::new("ffmpeg")
                .args([
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=160x90:rate=10",
                    "-t",
                    "1",
                    "-c:v",
                    "libx264"
                ])
                .arg(&clip)
                .status()?
                .success()
        );
        let play = || -> Result<()> {
            let mut playback = Playback::start(&exe, &clip, 2)?;
            let start = Instant::now();
            while !playback.finished(&clip)? {
                ensure!(start.elapsed() < Duration::from_secs(10), "Timed out");
                std::thread::sleep(Duration::from_millis(20));
            }
            ensure!(
                start.elapsed() >= Duration::from_millis(1500),
                "Exited early"
            );
            Ok(())
        };
        play()?;
        drop(Playback::start(&exe, &clip, 0)?);
        std::fs::write(&clip, b"invalid")?;
        assert_eq!(play().unwrap_err().to_string(), "Playback failed");
        Ok(())
    }

    #[test]
    fn reject_substituted_player_and_invalid_input() {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("ffplay.exe");
        std::fs::write(&fake, b"wrong executable").unwrap();
        assert_eq!(
            verify(fake.clone()).unwrap_err().to_string(),
            "Invalid player"
        );
        assert!(
            matches!(Playback::start(&fake, &fake, 0), Err(e) if e.to_string() == "Invalid clip")
        );
    }
}
