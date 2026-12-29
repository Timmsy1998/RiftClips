use super::*;
use crate::config::Cadence;
use jiff::civil::{Date, Weekday};
use std::io::Write;

fn period(cadence: Cadence, today: Date) -> Result<Option<(Date, Date)>> {
    match cadence {
        Cadence::Off => Ok(None),
        Cadence::Monthly => {
            let end = today.first_of_month();
            Ok(Some((end.yesterday()?.first_of_month(), end)))
        }
        Cadence::Weekly => {
            let mut end = today;
            while end.weekday() != Weekday::Monday {
                end = end.yesterday()?;
            }
            let mut start = end;
            for _ in 0..7 {
                start = start.yesterday()?;
            }
            Ok(Some((start, end)))
        }
    }
}

pub fn generate(s: &Settings, today: Date) -> Result<bool> {
    let Some((start, end)) = period(s.recaps, today)? else {
        return Ok(false);
    };
    ensure!(local(&s.library), "Invalid library");
    let dir = s.library.join("Compilations");
    let label = if s.recaps == Cadence::Weekly {
        "Weekly"
    } else {
        "Monthly"
    };
    let stem = format!("{label} {start}");
    let report = dir.join(format!("{stem}.txt"));
    if dir.try_exists()? {
        ensure!(
            dir.canonicalize()? == s.library.canonicalize()?.join("Compilations"),
            "Invalid recap folder"
        );
        if report.try_exists()? {
            return Ok(false);
        }
    }
    let zone = jiff::tz::TimeZone::system();
    let mut seen = std::collections::HashSet::new();
    let mut session = crate::events::Session::default();
    let mut stats = None;
    let mut recordings = 0;
    let mut picks = Vec::new();
    for clip in scan(&s.library)? {
        if clip.export || clip.file.starts_with(&dir) {
            continue;
        }
        let Some(time) = clip.modified else { continue };
        let date = jiff::Timestamp::try_from(time)?
            .to_zoned(zone.clone())
            .date();
        if !(start..end).contains(&date) {
            continue;
        }
        recordings += 1;
        if let Some(game) = clip.summary
            && game.outcome().is_some()
            && seen.insert(clip.group.clone())
        {
            stats = session.add(game);
        }
        if !clip.is_match() {
            picks.push(clip);
        }
    }
    if recordings == 0 {
        return Ok(false);
    }
    fs::create_dir_all(&dir)?;
    ensure!(
        dir.canonicalize()? == s.library.canonicalize()?.join("Compilations"),
        "Invalid recap folder"
    );
    let mut tmp = NamedTempFile::new_in(&dir)?;
    writeln!(tmp, "{start} through {}", end.yesterday()?)?;
    writeln!(
        tmp,
        "{recordings} recordings, {} highlights, {} favourites",
        picks.len(),
        picks.iter().filter(|c| c.favourite()).count()
    )?;
    if let Some(text) = stats {
        writeln!(tmp, "Completed matches: {text}")?;
    }
    tmp.as_file().sync_all()?;
    let video = dir.join(format!("{stem}.mkv"));
    if !picks.is_empty() && !video.try_exists()? {
        picks.sort_by_key(|c| std::cmp::Reverse((c.favourite(), c.modified)));
        picks.truncate(5);
        picks.sort_by_key(|c| c.modified);
        let out = NamedTempFile::new_in(&dir)?;
        encode(s, &picks, &out)?;
        out.as_file().sync_all()?;
        out.persist_noclobber(video)?;
    }
    // Publish the report last so an interrupted encode is retried on the next check.
    tmp.persist_noclobber(report)?;
    Ok(true)
}

fn encode(s: &Settings, picks: &[Clip], tmp: &NamedTempFile) -> Result<()> {
    let mut graph = String::new();
    let mut streams = String::new();
    for (i, c) in picks.iter().enumerate() {
        graph.push_str(&format!("[{i}:v:0]setpts=PTS-STARTPTS,scale=1280:720:force_original_aspect_ratio=decrease,pad=1280:720:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=30,format=yuv420p[v{i}];"));
        if tracks(s, &c.file)? > 0 {
            graph.push_str(&format!("[{i}:a:0]asetpts=PTS-STARTPTS,aresample=48000,aformat=channel_layouts=stereo[a{i}];"));
        } else {
            graph.push_str(&format!("anullsrc=r=48000:cl=stereo:d=0.05[a{i}];"));
        }
        streams.push_str(&format!("[v{i}][a{i}]"));
    }
    graph.push_str(&format!(
        "{streams}concat=n={}:v=1:a=1[outv][outa]",
        picks.len()
    ));
    run_files(
        s,
        tmp,
        picks.iter().map(|c| {
            (
                c.file.as_path(),
                vec!["-threads", "2", "-sseof", "-10", "-t", "10"],
            )
        }),
        &[
            "-filter_complex_threads",
            "1",
            "-filter_complex",
            &graph,
            "-map",
            "[outv]",
            "-map",
            "[outa]",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-preset",
            "veryfast",
            "-crf",
            "21",
            "-c:a",
            "aac",
            "-f",
            "matroska",
        ],
        Duration::from_secs(180),
    )
}

#[test]
fn calendar_boundaries() -> Result<()> {
    use jiff::civil::date;
    assert_eq!(period(Cadence::Off, date(2024, 1, 1))?, None);
    assert_eq!(
        period(Cadence::Weekly, date(2024, 1, 1))?,
        Some((date(2023, 12, 25), date(2024, 1, 1)))
    );
    assert_eq!(
        period(Cadence::Monthly, date(2024, 3, 31))?,
        Some((date(2024, 2, 1), date(2024, 3, 1)))
    );
    Ok(())
}

#[test]
#[ignore = "requires FFmpeg"]
fn mixed_audio_recap_published_once() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let s = Settings {
        library: folder.path().to_owned(),
        recaps: Cadence::Weekly,
        ..Default::default()
    };
    for audio in [false, true] {
        let mut cmd = Command::new(s.ffmpeg_executable()?);
        cmd.creation_flags(0x08000000).args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=160x90:rate=15",
        ]);
        if audio {
            cmd.args(["-f", "lavfi", "-i", "sine=frequency=440"]);
        }
        assert!(
            cmd.args(["-t", "1", "-c:v", "libx264"])
                .arg(s.library.join(format!("{audio}.mkv")))
                .status()?
                .success()
        );
    }
    let mut today = jiff::Zoned::now().date();
    assert!(!generate(&s, today)?);
    for _ in 0..7 {
        today = today.tomorrow()?;
    }
    assert!(generate(&s, today)?);
    assert!(!generate(&s, today)?);
    let start = period(s.recaps, today)?.unwrap().0;
    let base = s
        .library
        .join("Compilations")
        .join(format!("Weekly {start}"));
    assert_eq!(tracks(&s, &base.with_extension("mkv"))?, 1);
    assert!(fs::read_to_string(base.with_extension("txt"))?.contains("2 highlights"));
    Ok(())
}
