use crate::{
    config::{Settings, local},
    events::Job,
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

pub mod highlights;
pub mod recaps;
mod removal;
pub(crate) mod space;
mod watermark;
pub use removal::{Removal, plan};
pub struct Clip {
    search: String,
    full_match: bool,
    pub protection: Option<String>,
    modified: Option<std::time::SystemTime>,
    pub details: crate::catalog::Details,
    pub file: PathBuf,
    pub title: String,
    pub group: String,
    pub note: Option<(PathBuf, String)>,
    pub name: Option<(PathBuf, String)>,
    pub bytes: u64,
    pub export: bool,
    pub summary: Option<crate::events::Summary>,
}
impl Clip {
    pub fn recent(&self, days: u32) -> bool {
        days == 0
            || self
                .modified
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|d| d.as_secs() < u64::from(days) * 86400)
    }
    pub fn favourite(&self) -> bool {
        matches!(self.protection.as_deref(), Some("star" | "saved"))
    }
    pub fn is_match(&self) -> bool {
        self.full_match
    }
    pub fn matches_terms(&self, terms: &[&str]) -> bool {
        terms.iter().all(|term| self.search.contains(term))
    }
    fn match_title(title: &str) -> bool {
        if title
            .strip_prefix("Recovered ")
            .is_some_and(recovery::capture_name)
        {
            return true;
        }
        let Some((stamp, label)) = title.split_once(" - ") else {
            return false;
        };
        (label == "Full match"
            || label
                .strip_prefix("Full match (")
                .and_then(|s| s.strip_suffix(')'))
                .and_then(|s| s.parse::<u16>().ok())
                .is_some_and(|n| (2..=999).contains(&n)))
            && jiff::civil::Time::strptime("%H-%M-%S", stamp).is_ok()
    }
}
pub mod annotation;
pub mod recovery;
pub fn scan(root: &Path) -> Result<Vec<Clip>> {
    let mut clips = vec![];
    if !root.try_exists()? {
        return Ok(clips);
    }
    for entry in walkdir::WalkDir::new(root)
        .follow_root_links(false)
        .max_depth(6)
    {
        let e = entry?;
        let p = e.path();
        if !e.file_type().is_file()
            || !local(p)
            || !p
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("mkv") || x.eq_ignore_ascii_case("mp4"))
        {
            continue;
        }
        let parent = p.parent().context("Missing parent")?;
        let export = parent.ends_with("Discord");
        let group = if export {
            parent.parent().unwrap_or(parent)
        } else {
            parent
        };
        let group = group
            .strip_prefix(root)?
            .to_string_lossy()
            .replace('\\', "-");
        let title = p
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let meta = e.metadata()?;
        clips.push(Clip {
            search: String::new(),
            full_match: Clip::match_title(&title),
            protection: annotation::protection(p, &meta).ok(),
            modified: meta.modified().ok(),
            details: crate::catalog::Details::parse(&group, &title),
            group,
            title,
            file: p.to_owned(),
            name: annotation::Field::Name
                .location(p, &meta)
                .ok()
                .and_then(|path| {
                    annotation::Field::Name
                        .read(&path)
                        .ok()
                        .map(|name| (path, name))
                }),
            note: annotation::Field::Note
                .location(p, &meta)
                .ok()
                .and_then(|path| {
                    annotation::Field::Note
                        .read(&path)
                        .ok()
                        .map(|note| (path, note))
                }),
            bytes: meta.len(),
            export,
            summary: None,
        });
    }
    for clip in &mut clips {
        if let Some((_, name)) = &clip.name
            && !name.is_empty()
        {
            clip.details.headline.clone_from(name);
        }
    }
    clips.sort_by(|a, b| {
        (&b.group, b.details.sort, &b.title).cmp(&(&a.group, a.details.sort, &a.title))
    });
    for group in clips.chunk_by_mut(|a, b| a.group == b.group) {
        let summary = crate::events::Summary::load(root, &group[0].group);
        for clip in group {
            clip.summary = summary;
            let d = &clip.details;
            let note = clip.note.as_ref().map_or("", |(_, text)| text.as_str());
            clip.search = [
                clip.title.as_str(),
                &clip.group,
                &d.headline,
                &d.queue,
                &d.match_name,
                &d.captured,
                &d.day,
                note,
                &summary.map(|v| v.label()).unwrap_or_default(),
            ]
            .join("\n")
            .to_lowercase();
        }
    }
    Ok(clips)
}

pub fn open_folder(path: &Path) -> Result<()> {
    ensure!(local(path) && path.exists(), "Path unavailable");
    let explorer = PathBuf::from(std::env::var_os("SystemRoot").context("Windows folder missing")?)
        .join("explorer.exe");
    let target = path.parent().context("No parent")?;
    Command::new(explorer).arg(target).spawn()?;
    Ok(())
}

pub fn start_obs(s: &Settings) -> Result<()> {
    ensure!(s.obs.is_file(), "Check OBS executable");
    Command::new(&s.obs)
        .current_dir(s.obs.parent().context("OBS folder missing")?)
        .spawn()?;
    Ok(())
}

fn run(
    s: &Settings,
    src: &Path,
    tmp: &NamedTempFile,
    input: &[&str],
    output: &[&str],
) -> Result<()> {
    run_inputs(s, src, tmp, std::iter::once(input.to_vec()), output)
}

fn run_inputs<'a>(
    s: &Settings,
    src: &Path,
    tmp: &NamedTempFile,
    inputs: impl Iterator<Item = Vec<&'a str>>,
    output: &[&str],
) -> Result<()> {
    let timeout = Duration::from_secs(
        if output.contains(&"framecrc") || output.contains(&"image2") {
            10
        } else if output.contains(&"libx264") || output.iter().any(|arg| arg.starts_with("av1_")) {
            21600
        } else if output.contains(&"copy") {
            1800
        } else {
            90
        },
    );
    run_files(s, tmp, inputs.map(|args| (src, args)), output, timeout)
}
fn run_files<'p, 'a>(
    s: &Settings,
    tmp: &NamedTempFile,
    inputs: impl Iterator<Item = (&'p Path, Vec<&'a str>)>,
    output: &[&str],
    timeout: Duration,
) -> Result<()> {
    let dir = tmp.path().parent().context("Missing output directory")?;
    let copying = output.contains(&"copy")
        && !output.contains(&"framecrc")
        && !output.contains(&"-t")
        && !output.contains(&"-ss");
    let mut needed = 0u64;
    let mut cmd = Command::new(s.ffmpeg_executable()?);
    cmd.creation_flags(0x08000000)
        .args(["-nostdin", "-v", "error", "-y"]);
    for (src, input) in inputs {
        ensure!(local(src) && src.is_file(), "Check clip path");
        if copying && !input.iter().any(|x| matches!(*x, "-ss" | "-sseof" | "-t")) {
            needed = needed.saturating_add(src.metadata()?.len());
        }
        cmd.args([
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            if input == ["-f", "mpegts"] {
                "mpegts"
            } else if input == ["-f", "png_pipe"] {
                "png_pipe"
            } else {
                "matroska,webm,mov,mp4,m4a,3gp,3g2,mj2"
            },
        ])
        .args(input)
        .arg("-i")
        .arg(src);
    }
    space::check(dir, needed)?;
    let mut child = cmd
        .args(output)
        .arg(tmp.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    let mut checked = start;
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success() && tmp.as_file().metadata()?.len() > 128,
                "FFmpeg failed. Check codecs and disk space."
            );
            return Ok(());
        }
        if checked.elapsed() >= Duration::from_secs(1) {
            if let Err(err) = space::check(dir, 0) {
                child.kill()?;
                child.wait()?;
                return Err(err);
            }
            checked = Instant::now();
        }
        if start.elapsed() > timeout {
            child.kill()?;
            child.wait()?;
            bail!("FFmpeg timed out");
        }
        std::thread::sleep(Duration::from_millis(60));
    }
}

pub fn trim(s: &Settings, src: &Path, job: &Job) -> Result<PathBuf> {
    remux(
        s,
        src,
        &job.folder,
        &job.title,
        &["-sseof", &format!("-{}", job.length)],
    )
}
pub fn save_replay(s: &Settings, snap: crate::replay::Snapshot, job: &Job) -> Result<PathBuf> {
    let mut raw = NamedTempFile::new()?;
    space::check(
        raw.path().parent().context("Missing temporary directory")?,
        snap.bytes(),
    )?;
    snap.write(&mut raw)?;
    drop(snap);
    remux(s, raw.path(), &job.folder, &job.title, &["-f", "mpegts"])
}
pub fn finish_match(s: &Settings, src: &Path, folder: &str, title: &str) -> Result<PathBuf> {
    let path = remux(s, src, folder, title, &["-f", "mpegts"])
        .context("Match conversion failed. The original .ts is in the match folder.")?;
    fs::remove_file(src).context("Match saved. Could not remove temporary .ts file.")?;
    Ok(path)
}
fn remux(s: &Settings, src: &Path, folder: &str, title: &str, input: &[&str]) -> Result<PathBuf> {
    let dir = s.library.join(folder);
    fs::create_dir_all(&dir)?;
    let tmp = NamedTempFile::new_in(&dir)?;
    run(
        s,
        src,
        &tmp,
        input,
        &[
            "-map", "0:v:0", "-map", "0:a?", "-c", "copy", "-f", "matroska",
        ],
    )?;
    publish(&dir, title, tmp)
}

pub type Timeline = std::sync::Arc<std::sync::Mutex<Vec<(f64, usize)>>>;
pub(crate) fn marker_key(path: &Path) -> Result<String> {
    let normal: PathBuf = path.components().collect();
    timeline_key(&normal, &path.metadata()?)
}

fn timeline_key(path: &Path, info: &fs::Metadata) -> Result<String> {
    fingerprint(path, info.len(), info.modified()?)
}
impl Clip {
    pub fn video_key(&self) -> Option<String> {
        if !self.is_match() {
            return None;
        }
        fingerprint(
            &self.file.components().collect::<PathBuf>(),
            self.bytes,
            self.modified?,
        )
        .ok()
    }
}
fn fingerprint(path: &Path, len: u64, modified: std::time::SystemTime) -> Result<String> {
    use sha2::{Digest, Sha256};
    let digest = Sha256::new()
        .chain_update(path.as_os_str().as_encoded_bytes())
        .chain_update(len.to_le_bytes())
        .chain_update(
            modified
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
                .to_le_bytes(),
        )
        .finalize();
    Ok(format!("timeline-{digest:x}.json"))
}
pub fn save_markers(path: &Path, timeline: &Timeline) -> Result<()> {
    let markers = timeline
        .lock()
        .map_err(|_| anyhow::anyhow!("Cannot read timeline"))?;
    if !markers.is_empty() {
        crate::config::write(&marker_key(path)?, &serde_json::to_vec(&*markers)?)?;
    }
    Ok(())
}
// Existing match files store seconds from the start. OBS stream-copy trims can
// include an extra keyframe prefix, so resolve those offsets from the real end.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Markers {
    Start(Vec<(f64, usize)>),
    End { before_end: Vec<(f64, usize)> },
}
impl Markers {
    pub fn from_start(events: &[(Instant, usize)], start: Instant) -> Self {
        Self::Start(
            events
                .iter()
                .filter_map(|&(at, kind)| {
                    Some((at.checked_duration_since(start)?.as_secs_f64(), kind))
                })
                .collect(),
        )
    }
    pub fn from_end(events: &[(Instant, usize)], end: Instant) -> Self {
        Self::End {
            before_end: events
                .iter()
                .filter_map(|&(at, kind)| {
                    Some((end.checked_duration_since(at)?.as_secs_f64(), kind))
                })
                .collect(),
        }
    }
    pub fn selection(events: &[(f64, usize)], start: f64, end: f64) -> Self {
        Self::Start(
            events
                .iter()
                .filter_map(|&(at, kind)| (start..end).contains(&at).then_some((at - start, kind)))
                .collect(),
        )
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let (Self::Start(list) | Self::End { before_end: list }) = self;
        if !list.is_empty() {
            crate::config::write(&marker_key(path)?, &serde_json::to_vec(self)?)?;
        }
        Ok(())
    }
    fn resolve(self, duration: f64) -> Vec<(f64, usize)> {
        let mut list = match self {
            Self::Start(list) => list,
            Self::End { mut before_end } => {
                for (time, _) in &mut before_end {
                    *time = duration - *time;
                }
                before_end
            }
        };
        list.truncate(2048);
        list.retain(|(time, kind)| {
            (0.0..=duration).contains(time) && crate::events::marker_label(*kind).is_some()
        });
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        list
    }
}
pub fn markers(path: &Path, duration: f64) -> Option<Vec<(f64, usize)>> {
    read_markers(&crate::config::data(), path, duration)
}

fn read_markers(data: &Path, path: &Path, duration: f64) -> Option<Vec<(f64, usize)>> {
    use std::io::Read;
    let info = path.metadata().ok()?;
    let normal: PathBuf = path.components().collect();
    let input = match fs::File::open(data.join(timeline_key(&normal, &info).ok()?)) {
        Ok(input) => input,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // Older recorders joined a slash-delimited date/match folder
            // between the Windows library root and the filename.
            let root = normal.ancestors().nth(5)?;
            let folder = normal.parent()?.strip_prefix(root).ok()?.to_str()?;
            let legacy = root
                .join(folder.replace('\\', "/"))
                .join(normal.file_name()?);
            fs::File::open(data.join(timeline_key(&legacy, &info).ok()?)).ok()?
        }
        Err(_) => return None,
    };
    let markers: Markers = serde_json::from_reader(input.take(96 * 1024)).ok()?;
    Some(markers.resolve(duration))
}

#[test]
fn library_finds_recorded_and_legacy_markers() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let folder = dir.path().join("2026/01/02/match");
    fs::create_dir_all(&folder)?;
    let saved = folder.join("clip.mkv");
    fs::write(&saved, [])?;
    let scanned = dir.path().join(r"2026\01\02\match\clip.mkv");
    assert_eq!(marker_key(&saved)?, marker_key(&scanned)?);
    let legacy = timeline_key(&saved, &saved.metadata()?)?;
    fs::write(dir.path().join(legacy), "[[2,0]]")?;
    assert_eq!(read_markers(dir.path(), &scanned, 10.), Some(vec![(2., 0)]));
    fs::write(dir.path().join(marker_key(&saved)?), "[[3,1]]")?;
    assert_eq!(read_markers(dir.path(), &scanned, 10.), Some(vec![(3., 1)]));
    fs::write(&saved, [1])?;
    assert_eq!(read_markers(dir.path(), &scanned, 10.), None);
    Ok(())
}

#[test]
fn timeline_offsets_and_cuts() {
    let now = Instant::now();
    let events = [
        (now - Duration::from_secs(10), 0),
        (now - Duration::from_secs(3), 5),
    ];
    assert_eq!(
        Markers::from_start(&events, now - Duration::from_secs(6)).resolve(6.),
        [(3., 5)]
    );
    let bytes = serde_json::to_vec(&Markers::from_end(&events, now)).unwrap();
    assert_eq!(
        serde_json::from_slice::<Markers>(&bytes)
            .unwrap()
            .resolve(7.),
        [(4., 5)]
    );
    let old: Markers = serde_json::from_str("[[5,1],[1,0],[4,7],[2,999],[9,0]]").unwrap();
    let list = old.resolve(6.);
    assert_eq!(list, [(1., 0), (4., 7), (5., 1)]);
    assert_eq!(
        Markers::selection(&list, 1., 5.).resolve(4.),
        [(0., 0), (3., 7)]
    );
}

pub(crate) fn library_video(s: &Settings, src: &Path) -> Result<()> {
    ensure!(
        local(src)
            && local(&s.library)
            && src.starts_with(&s.library)
            && src.canonicalize()?.starts_with(s.library.canonicalize()?)
            && src
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("mkv") || e.eq_ignore_ascii_case("mp4")),
        "Choose a library video"
    );
    Ok(())
}

pub fn waveform(s: &Settings, src: &Path, track: usize, start: f64) -> Result<Vec<u8>> {
    library_video(s, src)?;
    ensure!(
        track < 8 && (0.0..=86400.).contains(&start),
        "Invalid waveform range"
    );
    let tmp = NamedTempFile::new_in(src.parent().context("Missing folder")?)?;
    run(
        s,
        src,
        &tmp,
        &["-ss", &format!("{start:.3}")],
        &[
            "-t",
            "60",
            "-map",
            &format!("0:a:{track}"),
            "-ac",
            "1",
            "-ar",
            "8000",
            "-f",
            "u8",
        ],
    )?;
    ensure!(
        tmp.as_file().metadata()?.len() <= 480000,
        "Unexpected waveform size"
    );
    let data = fs::read(tmp.path())?;
    Ok(data
        .chunks(800)
        .map(|samples| {
            samples
                .iter()
                .map(|x| x.abs_diff(128))
                .max()
                .unwrap_or_default()
        })
        .collect())
}

pub fn tracks(s: &Settings, src: &Path) -> Result<usize> {
    library_video(s, src)?;
    let tmp = NamedTempFile::new()?;
    run(
        s,
        src,
        &tmp,
        &[],
        &[
            "-map", "0:v:0", "-map", "0:a?", "-c", "copy", "-t", "0", "-f", "framecrc",
        ],
    )?;
    ensure!(tmp.as_file().metadata()?.len() < 65536, "Too many streams");
    let headers = fs::read_to_string(tmp.path())?;
    ensure!(headers.contains(": video"), "Missing video stream");
    Ok(headers
        .lines()
        .filter(|line| line.starts_with("#media_type") && line.ends_with(": audio"))
        .count())
}

fn edit_dir<'a>(s: &Settings, src: &'a Path) -> Result<&'a Path> {
    let mut dir = src.parent().context("Missing folder")?;
    if dir.ends_with("Discord") && dir != s.library {
        dir = dir.parent().context("Missing original folder")?;
    }
    Ok(dir)
}

pub enum AudioEdit {
    Separate(Vec<u16>),
    Stereo(Vec<u16>),
}

pub fn cut(s: &Settings, src: &Path, start: f64, end: f64, audio: AudioEdit) -> Result<PathBuf> {
    let (AudioEdit::Separate(levels) | AudioEdit::Stereo(levels)) = &audio;
    ensure!(
        (0.0..86400.).contains(&start) && (1.0..=21600.).contains(&(end - start)),
        "Choose 1 second to 6 hours"
    );
    ensure!(
        levels.len() <= 8 && levels.iter().all(|&v| v <= 200),
        "Invalid mix"
    );
    library_video(s, src)?;
    let dir = edit_dir(s, src)?;
    let tmp = NamedTempFile::new_in(dir)?;
    let duration = format!("{:.3}", end - start);
    let mut output = vec!["-t", &duration, "-map", "0:v:0"];
    let mut graph = String::new();
    let mut filters = Vec::new();
    if matches!(audio, AudioEdit::Separate(_)) || levels.is_empty() {
        output.extend(["-map", "0:a?"]);
        for (i, &gain) in levels.iter().enumerate() {
            if gain != 100 {
                filters.push(format!("-filter:a:{i}"));
                filters.push(format!("volume={:.2}", f64::from(gain) / 100.));
            }
        }
        output.extend(filters.iter().map(String::as_str));
    } else if levels.iter().all(|&v| v == 0) {
        output.push("-an");
    } else {
        let mut labels = String::new();
        let mut count = 0;
        for (i, &gain) in levels.iter().enumerate() {
            if gain == 0 {
                continue;
            }
            graph.push_str(&format!(
                "[0:a:{i}]aformat=channel_layouts=stereo,volume={:.2}[a{i}];",
                f64::from(gain) / 100.
            ));
            labels.push_str(&format!("[a{i}]"));
            count += 1;
        }
        graph.push_str(&format!("{labels}amix=inputs={count}:duration=longest:normalize=0,alimiter=limit=0.97:level=0:latency=1[mix]"));
        output.extend(["-filter_complex", &graph, "-map", "[mix]"]);
    }
    output.extend([
        "-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-c:a", "aac", "-f", "matroska",
    ]);
    run(s, src, &tmp, &["-ss", &format!("{start:.3}")], &output)?;
    publish(
        dir,
        &format!("{} - Selection", jiff::Zoned::now().strftime("%H-%M-%S")),
        tmp,
    )
}

fn publish(dir: &Path, title: &str, tmp: NamedTempFile) -> Result<PathBuf> {
    publish_as(dir, title, tmp, "mkv")
}
fn publish_as(dir: &Path, title: &str, tmp: NamedTempFile, extension: &str) -> Result<PathBuf> {
    for n in 1..=999 {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!(" ({n})")
        };
        let dst = dir.join(format!("{title}{suffix}.{extension}"));
        if !dst.try_exists()? {
            tmp.persist_noclobber(&dst)?;
            return Ok(dst);
        }
    }
    bail!("Too many duplicate clip names")
}

pub fn thumbnail(s: &Settings, path: &Path) -> Result<image::RgbaImage> {
    thumbnail_at(s, path, 1)
}

// Half-second buckets give the player a bounded set of reusable preview keys.
pub fn thumbnail_at(s: &Settings, path: &Path, tick: u64) -> Result<image::RgbaImage> {
    let tmp = NamedTempFile::new()?;
    run(
        s,
        path,
        &tmp,
        &["-ss", &format!("{:.1}", tick as f64 * 0.5)],
        &[
            "-frames:v",
            "1",
            "-vf",
            "scale=320:180:force_original_aspect_ratio=decrease,pad=320:180:(ow-iw)/2:(oh-ih)/2",
            "-c:v",
            "png",
            "-f",
            "image2",
        ],
    )?;
    Ok(image::load_from_memory(&fs::read(tmp.path())?)?.into_rgba8())
}

#[derive(Clone, Copy)]
pub enum Conversion {
    Av1,
    Remux,
}

pub fn convert(s: &Settings, src: &Path, mode: Conversion) -> Result<PathBuf> {
    library_video(s, src)?;
    let dir = edit_dir(s, src)?;
    let tmp = NamedTempFile::new_in(dir)?;
    let stem = src
        .file_stem()
        .and_then(|v| v.to_str())
        .context("Invalid video name")?;
    match mode {
        Conversion::Remux => {
            let (format, ext) = if src
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("mkv"))
            {
                ("mp4", "mp4")
            } else {
                ("matroska", "mkv")
            };
            run(
                s,
                src,
                &tmp,
                &[],
                &["-map", "0", "-c", "copy", "-f", format],
            )
            .context("Cannot remux all tracks. Check container compatibility and free space.")?;
            publish_as(dir, &format!("{stem} - Remux"), tmp, ext)
        }
        Conversion::Av1 => {
            let codec = crate::encoder::av1(s)?
                .context("No working AV1 hardware encoder. Check GPU support and drivers.")?;
            run(
                s,
                src,
                &tmp,
                &[],
                &[
                    "-map",
                    "0:v:0",
                    "-map",
                    "0:a?",
                    "-vf",
                    "format=nv12",
                    "-c:v",
                    codec,
                    "-b:v",
                    s.quality.rates().0,
                    "-c:a",
                    "copy",
                    "-f",
                    "matroska",
                ],
            )?;
            publish(dir, &format!("{stem} - AV1"), tmp)
        }
    }
}

pub fn export(s: &Settings, src: &Path) -> Result<PathBuf> {
    let dir = src.parent().context("Missing parent")?.join("Discord");
    fs::create_dir_all(&dir)?;
    let stem = src.file_stem().context("Missing name")?.to_string_lossy();
    let mark = watermark::Overlay::prepare(s)?;
    let suffix = &mark.suffix;
    let target = dir.join(format!("{stem}{suffix} [{} MB max].mp4", s.cap));
    let cap = s.cap as u64 * 1_000_000;
    if target.try_exists()? {
        ensure!(
            target.is_file()
                && (129..=cap).contains(&target.metadata()?.len())
                && target.metadata()?.modified()? >= src.metadata()?.modified()?,
            "Move stale export out of Discord folder first"
        );
        return Ok(target);
    }
    let tmp = NamedTempFile::new_in(&dir)?;
    for (quality, height) in [("21", 1080), ("26", 720), ("31", 540), ("36", 360)] {
        let graph = format!(
            "[0:v:0]scale=-2:trunc(min(ih\\,{height})/2)*2{}[out]",
            mark.filter
        );
        let inputs = std::iter::once((src, vec![])).chain(
            mark.image
                .iter()
                .map(|file| (file.path(), vec!["-f", "png_pipe"])),
        );
        run_files(
            s,
            &tmp,
            inputs,
            &[
                "-map",
                "[out]",
                "-map",
                "0:a:0?",
                "-map_metadata",
                "-1",
                "-filter_complex",
                &graph,
                "-c:v",
                "libx264",
                "-threads",
                "4",
                "-preset",
                "fast",
                "-crf",
                quality,
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "96k",
                "-movflags",
                "+faststart",
                "-f",
                "mp4",
            ],
            Duration::from_secs(21600),
        )?;
        if tmp.as_file().metadata()?.len() <= cap {
            tmp.persist_noclobber(&target)?;
            return Ok(target);
        }
    }
    bail!("Export too large. Increase the upload limit.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn library_separates_matches_and_clips() {
        let root = tempfile::tempdir().unwrap();
        for name in [
            "12-00-01 - Full match.mkv",
            "12-00-01 - Full match (2).mkv",
            "12-00-02 - Jinx - Kill.mkv",
            "My video - Full match.mp4",
            "Match-abc.ts",
        ] {
            fs::write(root.path().join(name), []).unwrap();
        }
        let items = scan(root.path()).unwrap();
        assert_eq!(items.len(), 4);
        assert_eq!(
            items
                .iter()
                .filter(|item| item.matches_terms(&["kill", "jinx"]))
                .count(),
            1
        );
        assert!(
            !items
                .iter()
                .any(|item| item.matches_terms(&["jinx", "full match"]))
        );
        assert_eq!(items.iter().filter(|item| item.is_match()).count(), 2);
    }

    #[test]
    fn reject_nonlocal_paths() {
        for p in [
            r"\\server\share\a.mkv",
            r"C:\clips\..\other",
            r"C:\clips\a:stream",
            "relative",
        ] {
            assert!(!local(Path::new(p)));
        }
    }
    #[test]
    #[ignore = "requires FFmpeg"]
    fn round_trip() {
        let root = tempfile::tempdir().unwrap();
        let s = Settings {
            library: root.path().join("library"),
            ..Settings::default()
        };
        let raw = root.path().join("raw.mkv");
        assert!(
            Command::new(&s.ffmpeg)
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=320x180:rate=15",
                    "-t",
                    "9",
                    "-c:v",
                    "libx264"
                ])
                .arg(&raw)
                .status()
                .unwrap()
                .success()
        );
        let j = Job::test(None, "OBS");
        let first = trim(&s, &raw, &j).unwrap();
        assert_ne!(first, trim(&s, &raw, &j).unwrap());
        assert!(convert(&s, &raw, Conversion::Av1).is_err());
        if crate::encoder::av1(&s).unwrap().is_some() {
            let video = convert(&s, &first, Conversion::Av1).unwrap();
            assert_eq!(thumbnail(&s, &video).unwrap().dimensions(), (320, 180));
            fs::remove_file(video).unwrap();
        }
        assert_eq!(thumbnail(&s, &first).unwrap().dimensions(), (320, 180));
        assert_eq!(
            thumbnail_at(&s, &first, 0).unwrap().dimensions(),
            (320, 180)
        );
        let mp4 = export(&s, &first).unwrap();
        assert!(mp4.metadata().unwrap().len() <= 10_000_000);
        assert_eq!(mp4, export(&s, &first).unwrap());
        fs::OpenOptions::new()
            .write(true)
            .open(&mp4)
            .unwrap()
            .set_len(10_000_001)
            .unwrap();
        assert!(export(&s, &first).is_err());
        assert_eq!(scan(&s.library).unwrap().len(), 3);
        let mut branded = s.clone();
        branded.watermark = "AA_7 - Channel".into();
        let copy = export(&branded, &first).unwrap();
        assert_ne!(copy, mp4);
        assert_ne!(
            thumbnail(&s, &copy).unwrap(),
            thumbnail(&s, &first).unwrap()
        );
        branded.watermark = "a:b,drawtext".into();
        assert!(export(&branded, &first).is_err());
        let mut picks = highlights::moments(&[(2., 0)], 3.);
        picks.push(highlights::Moment {
            start: 4.,
            end: 6.,
            ..picks[0]
        });
        let reel = highlights::reel(&s, &first, &picks).unwrap();
        assert_eq!(tracks(&s, &reel).unwrap(), 0);
        let audio = first.with_file_name("stems.mkv");
        assert!(
            Command::new(&s.ffmpeg)
                .args(["-v", "error", "-i"])
                .arg(&first)
                .args([
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=duration=9",
                    "-map",
                    "0:v",
                    "-map",
                    "1:a",
                    "-map",
                    "1:a",
                    "-c:v",
                    "copy",
                    "-c:a",
                    "aac"
                ])
                .arg(&audio)
                .status()
                .unwrap()
                .success()
        );
        assert!(convert(&s, &raw, Conversion::Remux).is_err());
        let original = fs::read(&audio).unwrap();
        let copy = convert(&s, &audio, Conversion::Remux).unwrap();
        assert_eq!(copy.extension().unwrap(), "mp4");
        assert_ne!(copy, convert(&s, &audio, Conversion::Remux).unwrap());
        let back = convert(&s, &copy, Conversion::Remux).unwrap();
        assert_eq!(back.extension().unwrap(), "mkv");
        assert_eq!(original, fs::read(&audio).unwrap());
        let video_hash = |path: &Path| {
            let result = Command::new(&s.ffmpeg)
                .creation_flags(0x08000000)
                .args(["-v", "error", "-i"])
                .arg(path)
                .args(["-map", "0:v", "-fps_mode", "passthrough", "-f", "hash", "-"])
                .output()
                .unwrap();
            assert!(result.status.success() && !result.stdout.is_empty());
            result.stdout
        };
        let hash = video_hash(&audio);
        for file in [&copy, &back] {
            assert_eq!(tracks(&s, file).unwrap(), 2);
            assert_eq!(hash, video_hash(file));
        }
        let mixed = highlights::reel(&s, &audio, &picks).unwrap();
        assert_eq!(tracks(&s, &mixed).unwrap(), 2);
        let peaks = waveform(&s, &mixed, 1, 0.).unwrap();
        assert!((48..=53).contains(&peaks.len()));
        assert!(peaks.iter().all(|p| *p > 0));
        assert!(waveform(&s, &mixed, 8, 0.).is_err());
        picks.reverse();
        assert!(highlights::reel(&s, &first, &picks).is_err());
        assert!(raw.exists());
    }
}
