use crate::config::{Corner, MarkStyle, Settings};
use anyhow::{Context, Result, ensure};
use image::{ImageFormat, ImageReader, Limits};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Read},
    os::windows::fs::MetadataExt,
    path::Path,
};
use tempfile::NamedTempFile;
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

#[derive(Default)]
pub(super) struct Overlay {
    pub suffix: String,
    pub filter: String,
    pub image: Option<NamedTempFile>,
}

impl Overlay {
    pub fn prepare(s: &Settings) -> Result<Self> {
        let text = s.brand()?;
        let mark = &s.mark;
        let logo = mark.style == MarkStyle::Image;
        if mark.style == MarkStyle::Off || (!logo && text.is_empty()) {
            return Ok(Self::default());
        }

        let right = matches!(mark.corner, Corner::TopRight | Corner::BottomRight);
        let bottom = matches!(mark.corner, Corner::BottomLeft | Corner::BottomRight);
        let alpha = f32::from(mark.opacity) / 100.;
        let size = f32::from(mark.size) / 100.;
        let mut hash = Sha256::new();
        let mut image = None;
        let filter = if logo {
            image = Some(
                prepare_png(&mark.image, &mut hash)
                    .context("Check the watermark PNG (up to 2048 x 2048 and 4 MiB)")?,
            );
            let x = if right { "W-w-W/40" } else { "W/40" };
            let y = if bottom { "H-h-H/30" } else { "H/30" };
            // Fit the logo against the final export dimensions on every size retry.
            format!(
                ",split[base][reference];[1:v][reference]scale=w=rw*0.2*{size}:h=rh*0.1*{size}:force_original_aspect_ratio=decrease,format=rgba,colorchannelmixer=aa={alpha}[logo];[base][logo]overlay=x={x}:y={y}"
            )
        } else {
            let font = std::env::var("SystemRoot")?.replace('\\', "/");
            ensure!(
                font.as_bytes().get(1) == Some(&b':')
                    && font.bytes().enumerate().all(|(i, ch)| i == 1
                        || ch.is_ascii_alphanumeric()
                        || b" /_-".contains(&ch)),
                "Unsupported font path"
            );
            let font = font.replace(':', r"\:");
            let x = if right {
                r"w-tw-max(w/40\,12)"
            } else {
                r"max(w/40\,12)"
            };
            let y = if bottom {
                r"h-th-max(h/30\,7)"
            } else {
                r"max(h/30\,7)"
            };
            let style = if mark.style == MarkStyle::Label {
                format!("box=1:boxcolor=black@{}:boxborderw=7|12|7|12", alpha * 0.62)
            } else {
                format!("borderw=1:bordercolor=black@{alpha}")
            };
            format!(
                ",drawtext=fontfile='{font}/Fonts/seguisb.ttf':text='{text}':expansion=none:fontsize=min(h/32*{size}\\,w/36):fontcolor=white@{alpha}:{style}:x={x}:y={y}"
            )
        };
        hash.update(&filter);
        let id = format!("{:x}", hash.finalize());
        Ok(Self {
            suffix: format!(" [{}]", &id[..16]),
            filter,
            image,
        })
    }
}

// Decode a bounded snapshot once. FFmpeg only receives a private, metadata-free PNG.
fn prepare_png(path: &Path, hash: &mut Sha256) -> Result<NamedTempFile> {
    const MAX: u64 = 4 * 1024 * 1024;
    let mut ancestor = std::path::PathBuf::new();
    for component in path.components() {
        ancestor.push(component);
        if !ancestor.is_absolute() {
            continue;
        }
        ensure!(
            ancestor.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "Linked watermark paths are unsupported"
        );
    }
    ensure!(path.is_file(), "Missing watermark image");
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX, "Watermark file too large");
    hash.update(&bytes);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let pixels = reader.decode()?.into_rgba8();
    let mut file = NamedTempFile::new()?;
    pixels.write_to(&mut file, ImageFormat::Png)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::export;
    use image::{Rgba, RgbaImage};
    use std::process::Command;

    #[test]
    fn watermark_legacy_and_invalid_settings() -> Result<()> {
        let mut s: Settings = serde_json::from_str(r#"{"watermark":"Channel"}"#)?;
        let label = Overlay::prepare(&s)?;
        assert!(!label.suffix.is_empty());
        s.mark.style = MarkStyle::Outline;
        assert_ne!(label.suffix, Overlay::prepare(&s)?.suffix);
        s.mark.style = MarkStyle::Off;
        assert!(Overlay::prepare(&s)?.suffix.is_empty());
        s.mark.style = MarkStyle::Image;
        for path in [
            r"relative.png",
            r"\\server\logo.png",
            r"C:\a\..\logo.png",
            r"C:\logo.jpg",
        ] {
            s.mark.image = path.into();
            assert!(s.brand().is_err());
        }
        let root = tempfile::tempdir()?;
        s.mark.image = root.path().join("logo.png");
        fs::write(&s.mark.image, b"invalid")?;
        assert!(Overlay::prepare(&s).is_err());
        RgbaImage::new(2049, 1).save(&s.mark.image)?;
        assert!(Overlay::prepare(&s).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires FFmpeg"]
    fn watermark_corners_and_transparency() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut s = Settings::default();
        let src = root.path().join("clip.mp4");
        assert!(
            Command::new(s.ffmpeg_executable()?)
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=black:s=320x180:r=10:d=1",
                    "-c:v",
                    "libx264"
                ])
                .arg(&src)
                .status()?
                .success()
        );
        s.mark.style = MarkStyle::Image;
        s.mark.image = root.path().join("test logo.png");
        s.mark.opacity = 50;
        let mut logo = RgbaImage::from_fn(36, 18, |x, _| {
            Rgba([255, 255, 255, if x < 18 { 255 } else { 0 }])
        });
        logo.save(&s.mark.image)?;
        for (corner, x, y) in [
            (Corner::TopLeft, 8, 6),
            (Corner::TopRight, 276, 6),
            (Corner::BottomLeft, 8, 156),
            (Corner::BottomRight, 276, 156),
        ] {
            s.mark.corner = corner;
            let output = export(&s, &src)?;
            let frames = Command::new(s.ffmpeg_executable()?)
                .args(["-v", "error", "-i"])
                .arg(output)
                .args(["-pix_fmt", "gray", "-f", "rawvideo", "-"])
                .output()?;
            assert!(frames.status.success());
            assert_eq!(frames.stdout.len(), 320 * 180 * 10);
            for frame in frames.stdout.as_chunks::<{ 320 * 180 }>().0 {
                assert!((115..=140).contains(&frame[(y + 9) * 320 + x + 9]));
                assert!(frame[(y + 9) * 320 + x + 27] < 10);
            }
        }
        let id = Overlay::prepare(&s)?.suffix;
        logo.put_pixel(0, 0, Rgba([0; 4]));
        logo.save(&s.mark.image)?;
        assert_ne!(id, Overlay::prepare(&s)?.suffix);
        Ok(())
    }
}
