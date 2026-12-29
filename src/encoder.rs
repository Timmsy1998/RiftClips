//! Bounded synthetic workloads. No game, screen or audio input.
use crate::config::Settings;
use anyhow::Result;
use std::{
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const HARDWARE: &[(&str, &str)] = &[
    ("NVIDIA", "h264_nvenc"),
    ("AMD", "h264_amf"),
    ("Intel", "h264_qsv"),
    ("NVIDIA", "hevc_nvenc"),
    ("AMD", "hevc_amf"),
    ("Intel", "hevc_qsv"),
    ("NVIDIA", "av1_nvenc"),
    ("AMD", "av1_amf"),
    ("Intel", "av1_qsv"),
];

fn measure(s: &Settings, encoder: &str, frames: u32, timeout: Duration) -> Result<Option<f64>> {
    let (w, h) = s.resolution.dimensions();
    let rate = s.frame_rate.fps();
    let input = format!("testsrc2=size={w}x{h}:rate={rate},format=nv12");
    let start = Instant::now();
    let mut child = Command::new(s.ffmpeg_executable()?)
        .creation_flags(0x08000000)
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            &input,
            "-frames:v",
            &frames.to_string(),
            "-c:v",
            encoder,
            "-b:v",
            s.quality.rates().0,
            "-f",
            "null",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Ok(status
                    .success()
                    .then(|| f64::from(frames) / start.elapsed().as_secs_f64()));
            }
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(10)),
            result => {
                let _ = child.kill();
                child.wait()?;
                result?;
                return Ok(None);
            }
        }
    }
}

pub fn av1(s: &Settings) -> Result<Option<&'static str>> {
    for &(_, name) in HARDWARE {
        if name.starts_with("av1_") && measure(s, name, 4, Duration::from_secs(3))?.is_some() {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

pub fn benchmark(s: &Settings) -> Result<String> {
    let mut results = Vec::new();
    for &(vendor, encoder) in HARDWARE {
        if let Some(fps) = measure(s, encoder, 120, Duration::from_secs(5))? {
            let codec = encoder.split_once('_').unwrap().0.to_uppercase();
            results.push(format!("{vendor} {codec} {fps:.0} fps"));
        }
    }
    if results.is_empty() {
        return Ok("No hardware encoder completed the test. Check FFmpeg and GPU drivers.".into());
    }
    Ok(format!(
        "{}p at {} fps, {} · {}",
        s.resolution.dimensions().1,
        s.frame_rate.fps(),
        s.quality.rates().0,
        results.join(" · ")
    ))
}

#[test]
fn benchmark_rejects_non_executable() {
    let settings = Settings {
        ffmpeg: "other.cmd".into(),
        ..Default::default()
    };
    assert!(benchmark(&settings).is_err());
}

#[test]
#[ignore = "requires FFmpeg"]
fn synthetic_workload_distinguishes_missing_encoder() -> Result<()> {
    let s = Settings::default();
    assert!(measure(&s, "libx264", 12, Duration::from_secs(5))?.is_some_and(|fps| fps > 0.));
    assert!(measure(&s, "invalid_encoder", 12, Duration::from_secs(5))?.is_none());
    Ok(())
}
