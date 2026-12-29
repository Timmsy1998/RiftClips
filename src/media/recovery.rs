use super::*;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

pub(super) fn capture_name(stem: &str) -> bool {
    stem.strip_prefix("Match-")
        .is_some_and(|key| key.len() == 6 && key.bytes().all(|c| c.is_ascii_alphanumeric()))
}
pub fn recover(s: &Settings) -> Result<String> {
    ensure!(local(&s.library), "Choose a local library");
    let root = s.library.canonicalize()?;
    let mut recovered = 0;
    let mut skipped = 0;
    for item in walkdir::WalkDir::new(&s.library)
        .follow_root_links(false)
        .max_depth(6)
        .into_iter()
        .filter_entry(|e| e.metadata().is_ok_and(|m| m.file_attributes() & 0x400 == 0))
    {
        let entry = item?;
        let file = entry.path();
        if !entry.file_type().is_file()
            || !local(file)
            || file.extension().is_none_or(|e| e != "ts")
        {
            continue;
        }
        let Some(stem) = file
            .file_stem()
            .and_then(|f| f.to_str())
            .filter(|v| capture_name(v))
        else {
            continue;
        };
        let parent = file.parent().context("Missing match folder")?;
        let title = format!("Recovered {stem}");
        let dest = parent.join(format!("{title}.mkv"));
        if dest.try_exists()? {
            continue;
        }
        let attempt = || -> Result<()> {
            ensure!(file.canonicalize()?.starts_with(&root), "Outside library");
            // FILE_SHARE_READ denies open writers and keeps the input stable during remuxing.
            let guard = fs::OpenOptions::new().read(true).share_mode(1).open(file)?;
            ensure!(guard.metadata()?.len() >= 188, "Empty recording");
            let tmp = NamedTempFile::new_in(parent)?;
            run(
                s,
                file,
                &tmp,
                &["-f", "mpegts"],
                &[
                    "-map", "0:v:0", "-map", "0:a?", "-c", "copy", "-f", "matroska",
                ],
            )?;
            tmp.persist_noclobber(&dest)?;
            Ok(())
        };
        match attempt() {
            Ok(()) => recovered += 1,
            Err(_) => skipped += 1,
        }
    }
    Ok(format!(
        "Recovered {recovered} matches. Skipped {skipped} busy or unreadable files. Originals retained."
    ))
}
#[test]
#[ignore = "requires FFmpeg"]
fn preserves_raw_and_skips_busy_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let s = Settings {
        library: dir.path().into(),
        ..Default::default()
    };
    let raw = dir.path().join("Match-Abc123.ts");
    assert!(
        Command::new(&s.ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=160x90:rate=10",
                "-t",
                "1",
                "-c:v",
                "libx264",
                "-f",
                "mpegts"
            ])
            .arg(&raw)
            .status()?
            .success()
    );
    let busy = fs::OpenOptions::new().write(true).open(&raw)?;
    recover(&s)?;
    assert!(scan(dir.path())?.is_empty());
    drop(busy);
    recover(&s)?;
    recover(&s)?;
    let items = scan(dir.path())?;
    assert!(raw.is_file() && items.len() == 1 && items[0].is_match());
    assert!(!capture_name("Match-other"));
    Ok(())
}
