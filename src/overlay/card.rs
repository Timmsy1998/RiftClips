//! Publish a complete RGBA frame for FFmpeg's looping image input.
use ab_glyph::{Font, FontRef, ScaleFont, point};
use anyhow::Result;
use image::{Pixel, Rgba, RgbaImage, imageops};
use serde_json::Value;
use std::path::Path;

const WIDTH: u32 = 310;
const HEIGHT: u32 = 80;
const GOLD: [u8; 3] = [236, 195, 116];
const CREAM: [u8; 3] = [247, 241, 225];

pub fn publish(file: &Path, data: &Value) -> Result<()> {
    let frame = render(data)?;
    let mut tmp = tempfile::NamedTempFile::new_in(file.parent().unwrap())?;
    frame.write_to(tmp.as_file_mut(), image::ImageFormat::Png)?;
    tmp.persist(file)?;
    Ok(())
}

fn render(data: &Value) -> Result<RgbaImage> {
    let Some(tier) = data["tier"].as_str() else {
        return Ok(RgbaImage::new(WIDTH, HEIGHT));
    };
    let mut frame = RgbaImage::from_fn(WIDTH, HEIGHT, |x, y| {
        if x == 0 || x == WIDTH - 1 || y == 0 || y == HEIGHT - 1 {
            Rgba([120, 101, 63, 235])
        } else {
            Rgba([6, 16, 24, 235])
        }
    });
    let mut title = "Unranked".to_owned();
    let mut left = 14;
    if let Some(i) = crate::rank::TIERS
        .iter()
        .position(|t| t.eq_ignore_ascii_case(tier))
    {
        title = format!(
            "{} {}",
            crate::rank::TIERS[i],
            data["division"].as_str().unwrap_or_default()
        );
        let icon = image::load_from_memory(super::ICONS[i].1)?.into_rgba8();
        // The OBS emblems include varying amounts of transparent padding.
        let (mut x0, mut y0) = icon.dimensions();
        let (mut x1, mut y1) = (0, 0);
        for (x, y, p) in icon.enumerate_pixels() {
            if p[3] > 8 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
        if x1 > x0 && y1 > y0 {
            let crop = imageops::crop_imm(&icon, x0, y0, x1 - x0, y1 - y0).to_image();
            let crest = image::DynamicImage::ImageRgba8(crop)
                .thumbnail(60, 62)
                .into_rgba8();
            imageops::overlay(
                &mut frame,
                &crest,
                (72 - crest.width()) as i64 / 2,
                (HEIGHT - crest.height()) as i64 / 2,
            );
            left = 74;
        }
    }
    let font = FontRef::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT)?;
    let mut label = |text: &str, px: f32, baseline: f32, right: bool, color: [u8; 3]| {
        let scale = font.as_scaled(px);
        let width: f32 = text
            .chars()
            .map(|c| scale.h_advance(font.glyph_id(c)))
            .sum();
        let mut x = if right { 298. - width } else { left as f32 };
        for c in text.chars() {
            let mut glyph = scale.scaled_glyph(c);
            glyph.position = point(x, baseline);
            x += scale.h_advance(glyph.id);
            if let Some(outline) = font.outline_glyph(glyph) {
                let b = outline.px_bounds();
                outline.draw(|dx, dy, coverage| {
                    if let Some(pixel) = frame.get_pixel_mut_checked(
                        (b.min.x as i32 + dx as i32) as u32,
                        (b.min.y as i32 + dy as i32) as u32,
                    ) {
                        pixel.blend(&Rgba([
                            color[0],
                            color[1],
                            color[2],
                            (255. * coverage) as u8,
                        ]));
                    }
                });
            }
        }
    };
    label(
        data["queue"].as_str().unwrap_or_default(),
        14.,
        19.,
        false,
        CREAM,
    );
    label(
        &format!("{} rank", data["basis"].as_str().unwrap_or_default()),
        14.,
        19.,
        true,
        GOLD,
    );
    label(&title, 26., 47., false, CREAM);
    let lp = data["lp"].as_u64();
    if let Some(points) = lp {
        label(&format!("{points} LP"), 18., 47., true, GOLD);
    }
    if let Some(avg) = data["average"].as_str().filter(|a| !a.is_empty()) {
        if let (Some(blue), Some(red)) = (data["blue"].as_str(), data["red"].as_str()) {
            let line = format!("Lobby {avg}  ·  Blue {blue}  ·  Red {red}");
            let width: f32 = line
                .chars()
                .map(|c| font.as_scaled(12.).h_advance(font.glyph_id(c)))
                .sum();
            label(&line, 12. * (222. / width).min(1.), 72., false, CREAM);
        } else {
            label(&format!("Lobby average   {avg}"), 14., 72., false, CREAM);
        }
    }
    if let Some(points) = lp {
        let end = left + (298 - left) * points.min(100) as u32 / 100;
        for x in left..298 {
            for y in 54..56 {
                frame.put_pixel(
                    x,
                    y,
                    if x < end {
                        Rgba([205, 166, 90, 255])
                    } else {
                        Rgba([77, 77, 69, 255])
                    },
                );
            }
        }
    }
    Ok(frame)
}

#[test]
fn rank_frame_is_replaced_and_cleared() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("rank.png");
    publish(
        &path,
        &serde_json::json!({"tier":"PLATINUM","division":"IV","queue":"League client","basis":"Solo/Duo","lp":0}),
    )?;
    let card = image::open(&path)?.into_rgba8();
    assert!(card.pixels().any(|p| p[0] > 200));
    publish(&path, &Value::Null)?;
    assert!(image::open(path)?.into_rgba8().pixels().all(|p| p[3] == 0));
    Ok(())
}
