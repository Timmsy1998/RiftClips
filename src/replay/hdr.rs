//! Windows Graphics Capture delivers linear scRGB on HDR displays.
use super::*;
use std::io::{self, PipeWriter};
use windows_sys::Win32::{Devices::Display::*, Graphics::Gdi::*};

// Windows SDK 26100, wingdi.h. The current windows-sys bindings only
// include the legacy query, which cannot distinguish wide gamut from HDR.
#[repr(C)]
#[derive(Default)]
struct ColorInfo2 {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    flags: u32,
    encoding: i32,
    bits: u32,
    active_mode: i32,
}

fn hdr_enabled(mode: Option<i32>, legacy: bool) -> bool {
    const HDR: i32 = 2;
    mode.map_or(legacy, |m| m == HDR)
}

fn reference_white(level: Option<u32>) -> f32 {
    // Use 200 nits when an HDR target has no usable brightness report.
    level
        .filter(|n| *n >= 1000)
        .map_or(2.5, |n| n as f32 / 1000.)
}

pub(super) fn white_level(hwnd: usize, force: bool) -> Option<f32> {
    display_white(hwnd, force).or_else(|| force.then(|| reference_white(None)))
}

/// Windows expresses SDR white in thousandths of one scRGB unit (80 nits).
fn display_white(hwnd: usize, force: bool) -> Option<f32> {
    let mut monitor = MONITORINFOEXW::default();
    monitor.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let (mut paths, mut modes) = (0, 0);
    // SAFETY: the monitor structure has the extended size and all count pointers are live.
    unsafe {
        let handle = MonitorFromWindow(hwnd as _, MONITOR_DEFAULTTONULL);
        if handle.is_null()
            || GetMonitorInfoW(handle, &mut monitor.monitorInfo) == 0
            || GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) != 0
        {
            return None;
        }
    }
    let mut active = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
    let mut info = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
    // SAFETY: both arrays have the advertised lengths. A display change may fail the query.
    if unsafe {
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut paths,
            active.as_mut_ptr(),
            &mut modes,
            info.as_mut_ptr(),
            std::ptr::null_mut(),
        )
    } != 0
    {
        return None;
    }
    for path in &active[..paths as usize] {
        let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
        name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        name.header.size = size_of_val(&name) as u32;
        name.header.adapterId = path.sourceInfo.adapterId;
        name.header.id = path.sourceInfo.id;
        // SAFETY: each request starts with the header and matches its size and type.
        unsafe {
            if DisplayConfigGetDeviceInfo(&mut name.header) != 0
                || name.viewGdiDeviceName.split(|&v| v == 0).next()
                    != monitor.szDevice.split(|&v| v == 0).next()
            {
                continue;
            }
            let mut color = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
            color.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO;
            color.header.size = size_of_val(&color) as u32;
            color.header.adapterId = path.targetInfo.adapterId;
            color.header.id = path.targetInfo.id;
            const ADVANCED_COLOR_ENABLED: u32 = 2;
            let mut current = ColorInfo2 {
                header: color.header,
                ..Default::default()
            };
            const GET_ADVANCED_COLOR_INFO_2: i32 = 15;
            current.header.r#type = GET_ADVANCED_COLOR_INFO_2;
            current.header.size = size_of_val(&current) as u32;
            let mode = (DisplayConfigGetDeviceInfo(&mut current.header) == 0)
                .then_some(current.active_mode);
            let legacy = mode.is_none()
                && DisplayConfigGetDeviceInfo(&mut color.header) == 0
                && color.Anonymous.value & ADVANCED_COLOR_ENABLED != 0;
            if !force && !hdr_enabled(mode, legacy) {
                continue;
            }
            let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL {
                header: color.header,
                ..Default::default()
            };
            white.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL;
            white.header.size = size_of_val(&white) as u32;
            let level =
                (DisplayConfigGetDeviceInfo(&mut white.header) == 0).then_some(white.SDRWhiteLevel);
            return Some(reference_white(level));
        }
    }
    None
}

// The bundled swscale clips packed half floats above 1.0 before its tonemap
// filter sees them. Map each binary16 channel directly, once per recording.
fn transfer(white: f32) -> Vec<u8> {
    (0..=u16::MAX)
        .map(|bits| {
            // Negative values, NaNs and subnormals are black at 8-bit precision.
            if !(0x0400..0x7c00).contains(&bits) {
                return 0;
            }
            let exponent = i32::from(bits >> 10) - 15;
            let linear = (1.0 + f32::from(bits & 1023) / 1024.0) * 2f32.powi(exponent) / white;
            // Keep shadows and midtones linear, then smoothly roll highlights toward white.
            let excess = (linear - 0.65).max(0.0);
            let mapped = linear.min(0.65) + 0.35 * excess / (0.35 + excess);
            let srgb = if mapped <= 0.0031308 {
                12.92 * mapped
            } else {
                1.055 * mapped.powf(1.0 / 2.4) - 0.055
            };
            (srgb * 255.0).round() as u8
        })
        .collect()
}

fn convert(
    mut input: impl Read,
    mut output: impl Write,
    white: f32,
    width: usize,
) -> io::Result<()> {
    let table = transfer(white);
    let lut = table.as_slice();
    // Four rows divide every supported frame height, including 540p.
    let mut src = vec![0u8; width * 4 * 8];
    let mut dst = vec![0u8; width * 4 * 3];
    loop {
        input.read_exact(&mut src)?;
        // Decode the three little-endian indices directly. Nested channel iterators
        // and per-channel conversions can exceed the frame budget in dev builds.
        let pixels = src.as_chunks::<8>().0;
        let rgb = dst.as_chunks_mut::<3>().0;
        for (pixel, out) in pixels.iter().zip(rgb) {
            let [r0, r1, g0, g1, b0, b1, _, _] = *pixel;
            *out = [
                lut[r0 as usize | ((r1 as usize) << 8)],
                lut[g0 as usize | ((g1 as usize) << 8)],
                lut[b0 as usize | ((b1 as usize) << 8)],
            ];
        }
        output.write_all(&dst)?;
    }
}

// Rawvideo timestamps are measured on arrival, in ticks of the selected frame
// rate. A blocked pipe can deliver several frames in one tick. Keep their
// cadence within 50 ms of arrival and at most one tick ahead. Re-anchor on
// longer pauses so CFR still fills genuine gaps and doesn't compress time.
const CADENCE: &str = concat!(
    "setpts='if(isnan(PREV_OUTPTS)+gt(PTS-PREV_INPTS,1+floor(FR/20)),",
    "PTS,clip(PREV_OUTPTS+1,PTS-floor(FR/20),PTS+1))'"
);

pub(super) fn video_source() -> String {
    format!("[1:v]{CADENCE},format=bgra")
}

pub(super) fn video_input(cmd: &mut Command, s: &Settings) -> io::Result<PipeWriter> {
    let (width, height) = s.resolution.dimensions();
    let (reader, writer) = std::io::pipe()?;
    // Audio uses stdin and encoded packets use stdout. Pass the anonymous
    // video pipe as the remaining inherited handle, with logging disabled.
    cmd.stderr(reader).args([
        "-v",
        "quiet",
        "-f",
        "rawvideo",
        "-pixel_format",
        "rgb24",
        "-video_size",
        &format!("{width}x{height}"),
        "-framerate",
        &s.frame_rate.fps().to_string(),
        // Raw RGB carries no timestamps. Preserve gaps between converted frames
        // so the encoder's output rate can fill them without slowing the audio.
        "-use_wallclock_as_timestamps",
        "1",
        "-i",
        "pipe:2",
    ]);
    Ok(writer)
}

pub(super) struct Capture {
    child: Child,
    worker: Option<JoinHandle<io::Result<()>>>,
}

impl Capture {
    pub(super) fn start(s: &Settings, window: usize, white: f32, sink: PipeWriter) -> Result<Self> {
        let (width, _) = s.resolution.dimensions();
        let filter = capture_source(s, window, CaptureFormat::Hdr);
        let child = Command::new(s.ffmpeg_executable()?)
            .creation_flags(0x08000000)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-filter_complex",
                &filter,
                "-f",
                "rawvideo",
                "-fps_mode",
                "passthrough",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut capture = Self {
            child,
            worker: None,
        };
        let input = capture.child.stdout.take().expect("piped stdout");
        capture.worker =
            Some(thread::Builder::new().spawn(move || convert(input, sink, white, width))?);
        Ok(capture)
    }
    pub(super) fn stopped(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_active_hdr_and_keep_mapping_without_white_report() {
        assert!(hdr_enabled(Some(2), false));
        assert!(!hdr_enabled(Some(1), true));
        assert!(!hdr_enabled(Some(0), true));
        assert!(hdr_enabled(None, true));
        assert!(!hdr_enabled(None, false));
        assert_eq!(reference_white(Some(1750)), 1.75);
        assert_eq!(reference_white(Some(0)), 2.5);
        assert_eq!(white_level(0, true), Some(2.5));
        assert_eq!(white_level(0, false), None);
    }

    #[test]
    fn normalize_scrgb_and_preserve_highlights() {
        let lut = transfer(2.0);
        assert_eq!(lut[0], 0);
        assert_eq!(lut[0x3800], 137);
        assert_eq!(lut[0x3c00], 188);
        assert_eq!(lut[0x3c00], transfer(1.0)[0x3800]);
        assert!(lut[..0x7c00].is_sorted());
        assert!(lut[0x4000] < lut[0x4400] && lut[0x4400] < lut[0x4800]);
        assert!(lut[0x7c00..].iter().all(|&v| v == 0));
    }

    #[test]
    fn convert_matches_reference_across_frames() {
        let lut = transfer(2.0);
        let mut input = Vec::with_capacity(1280 * 720 * 8 * 2);
        // Exercise every binary16 value, with different R, G, B and alpha values.
        for i in 0..1280 * 720 * 2 {
            let r = i as u16;
            for channel in [r, r.rotate_left(5), !r, 0x3c00] {
                input.extend_from_slice(&channel.to_le_bytes());
            }
        }
        let mut output = Vec::new();
        let err = convert(&input[..], &mut output, 2.0, 1280).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(output.len(), 1280 * 720 * 3 * 2);
        for (pixel, actual) in input
            .as_chunks::<8>()
            .0
            .iter()
            .zip(output.as_chunks::<3>().0)
        {
            let expected =
                [0, 2, 4].map(|i| lut[u16::from_le_bytes([pixel[i], pixel[i + 1]]) as usize]);
            assert_eq!(*actual, expected);
        }
    }

    fn filtered_pts(rate: u32, filter: &str) -> Result<Vec<i32>> {
        let output = Command::new(Settings::default().ffmpeg_executable()?)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("testsrc2=s=32x32:r={rate}:d=2"),
                "-vf",
                filter,
                "-fps_mode",
                "passthrough",
                "-f",
                "framecrc",
                "pipe:1",
            ])
            .output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout)?;
        text.lines()
            .filter(|line| line.starts_with("0,"))
            .map(|line| -> Result<i32> {
                let pts = line
                    .split(',')
                    .nth(2)
                    .context("Missing FFmpeg frame timestamp")?;
                pts.trim().parse().context("Invalid FFmpeg frame timestamp")
            })
            .collect()
    }

    #[test]
    #[ignore = "requires FFmpeg"]
    fn capture_sampling_limits_readback_and_preserves_gaps() -> Result<()> {
        for frame_rate in crate::config::FrameRate::ALL {
            let settings = Settings {
                frame_rate,
                ..Default::default()
            };
            let fps = frame_rate.fps();
            let sample = sample_frames(fps);
            for (format, output, pixels) in [
                (CaptureFormat::Sdr, "display_border=1", "bgra"),
                (CaptureFormat::Hdr, "output_fmt=rgbaf16", "rgbaf16le"),
            ] {
                let capture = capture_source(&settings, 42, format);
                assert!(capture.contains(&format!("hwnd=42:max_framerate={}:", fps * 4)));
                assert!(
                    capture.ends_with(&format!("{output},{sample},hwdownload,format={pixels}"))
                );
            }

            // The game can present more slowly than the capture limit.
            // Two seconds of frames separated by a one-second pause.
            let rate = fps * 3 / 2;
            let pts = filtered_pts(rate, &format!("setpts='PTS+gte(N,{rate})*{rate}',{sample}"))?;
            let fps = fps as usize;
            assert_eq!(pts[fps - 1], rate as i32 - 2);
            assert_eq!(pts[fps], 2 * rate as i32);
            assert_eq!(pts.len(), 2 * fps + fps / 20);
            assert!(pts.windows(2).all(|pair| pair[0] < pair[1]));
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires FFmpeg"]
    fn early_presentations_keep_every_image_through_cfr() -> Result<()> {
        // Number the pixels so a repeated image can't pass on timestamps alone.
        // Every other frame arrives 0.3 ticks early, e.g. 5 ms at 60 fps.
        for rate in crate::config::FrameRate::ALL {
            let fps = rate.fps();
            let source = format!("nullsrc=s=2x2:r={fps}:d=2,format=gray,geq=lum=N");
            let filter = format!(
                "settb=1/{},setpts='PTS-3*mod(N,2)',{}",
                fps * 10,
                sample_frames(fps)
            );
            let output = Command::new(Settings::default().ffmpeg_executable()?)
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    &source,
                    "-vf",
                    &filter,
                    "-r",
                    &fps.to_string(),
                    "-fps_mode",
                    "cfr",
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
            let expected: Vec<_> = (0..2 * fps as u8).flat_map(|n| [n; 4]).collect();
            assert_eq!(output.stdout, expected, "{fps} fps");
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires FFmpeg"]
    fn hdr_bursts_keep_cadence_without_hiding_stalls() -> Result<()> {
        // Four frames arrive together, then a real pause, then sustained
        // half-rate input. Verify timestamps before CFR can mask jitter.
        let filter =
            format!("trim=end_frame=14,setpts='if(between(N,2,5),5,if(gte(N,8),2*N,N))',{CADENCE}");
        let pts = filtered_pts(60, &filter)?;
        assert_eq!(pts, [0, 1, 2, 3, 4, 5, 6, 7, 16, 17, 18, 19, 21, 23]);
        Ok(())
    }

    #[test]
    #[ignore = "requires FFmpeg"]
    fn late_hdr_frame_keeps_elapsed_video_time() -> Result<()> {
        let s = Settings {
            resolution: crate::config::Resolution::P540,
            frame_rate: crate::config::FrameRate::Fps30,
            ..Default::default()
        };
        let mut cmd = Command::new(s.ffmpeg_executable()?);
        let mut writer = video_input(&mut cmd, &s)?;
        let child = cmd
            .args([
                "-vf",
                CADENCE,
                "-r",
                "30",
                "-fps_mode",
                "cfr",
                "-f",
                "framecrc",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .spawn()?;
        drop(cmd);
        let (width, height) = s.resolution.dimensions();
        let mut frame = vec![0; width * height * 3];
        writer.write_all(&frame)?;
        thread::sleep(Duration::from_millis(250));
        frame.fill(255);
        writer.write_all(&frame)?;
        drop(writer);
        let output = child.wait_with_output()?;
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout)?;
        let frames: Vec<_> = text.lines().filter(|line| line.starts_with("0,")).collect();
        // With sequential rawvideo timestamps the gap collapses to a single tick.
        assert!(frames.len() >= 6, "{text}");
        let checksum = |index: usize| frames[index].rsplit(',').next().unwrap();
        assert_eq!(checksum(0), checksum(1));
        assert_ne!(checksum(0), checksum(frames.len() - 1));
        Ok(())
    }

    #[test]
    #[ignore = "requires FFmpeg"]
    fn hdr_pipe_preserves_detail_under_rank_overlay() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("rank.png");
        crate::overlay::card::publish(
            &path,
            &serde_json::json!({"tier":"PLATINUM","division":"IV","queue":"League client","basis":"Solo/Duo","lp":0}),
        )?;
        use crate::config::{FrameRate, Resolution};
        for (resolution, frame_rate) in [
            (Resolution::P540, FrameRate::Fps24),
            (Resolution::P720, FrameRate::Fps30),
            (Resolution::P1080, FrameRate::Fps60),
            (Resolution::P1440, FrameRate::Fps60),
        ] {
            let settings = Settings {
                resolution,
                frame_rate,
                ..Default::default()
            };
            check_hdr_frame(&settings, &path)?;
        }
        Ok(())
    }

    fn check_hdr_frame(s: &Settings, path: &std::path::Path) -> Result<()> {
        let (width, height) = s.resolution.dimensions();
        let mut cmd = Command::new(s.ffmpeg_executable()?);
        cmd.args([
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=stereo",
        ]);
        let writer = video_input(&mut cmd, s)?;
        let filter = video_filter(&mut cmd, video_source(), 2, Some(path));
        let child = cmd
            .args([
                "-filter_complex_threads",
                "1",
                "-filter_complex",
                &filter,
                "-map",
                "[out]",
                "-frames:v",
                "1",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .spawn()?;
        drop(cmd);
        let worker = thread::spawn(move || {
            // Six horizontal bands from black through four times SDR white.
            let mut frame = Vec::new();
            for bits in [0u16, 0x3800, 0x3c00, 0x4000, 0x4400, 0x4800] {
                let [a, b] = bits.to_le_bytes();
                frame.extend([a, b, a, b, a, b, 0, 0x3c].repeat(width * (height / 6)));
            }
            convert(&frame[..], writer, 2.0, width)
        });
        let output = child.wait_with_output()?;
        assert_eq!(
            worker.join().unwrap().unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        assert!(output.status.success());
        let frame = output.stdout;
        assert_eq!(frame.len(), width * height * 3 / 2);
        let levels = [1, 3, 5, 7, 9, 11].map(|band| frame[band * height / 12 * width + width / 2]);
        assert!(levels.windows(2).all(|w| w[0] < w[1]), "{levels:?}");
        assert!(frame[(height - 90) * width + 14] < 100);
        assert!(frame[(height - 90) * width + 10] > 220);
        Ok(())
    }
}
