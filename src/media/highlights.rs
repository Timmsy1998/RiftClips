use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub start: f64,
    pub end: f64,
    pub score: u32,
    pub peak: usize,
    pub fight: bool,
}

// League multikills and steals outrank ordinary kills. Other games use
// their own saved banner labels. No extra capture or video analysis needed.
fn weight(kind: usize) -> u32 {
    match crate::events::marker_label(kind) {
        Some("Pentakill" | "Ace" | "Baron steal") => 100,
        Some("Quadra kill" | "Clutch" | "Dragon steal") => 75,
        Some("Triple kill" | "Flawless") => 55,
        Some("Double kill" | "Shutdown" | "First blood") => 35,
        Some("Fight" | "Comeback" | "Close escape") => 25,
        Some("Death" | "Assist") => 5,
        Some("Kill") => 15,
        Some(_) => 10,
        None => 0,
    }
}

pub fn moments(events: &[(f64, usize)], duration: f64) -> Vec<Moment> {
    let mut result: Vec<Moment> = Vec::new();
    let mut combat = None;
    for &(at, kind) in events {
        if !(0.0..=duration).contains(&at) || weight(kind) == 0 {
            continue;
        }
        let start = (at - 8.).max(0.);
        let end = (at + 5.).min(duration);
        let fight = crate::events::marker_label(kind) == Some("Fight");
        let hit = fight || matches!(kind, 0..=6 | 9 | 10 | 18..=20);
        // Keep neighbouring plays together, but bound a prolonged fight.
        if let Some(m) = result.last_mut()
            && start <= m.end
            && end - m.start <= 35.
        {
            m.end = end;
            m.fight |= fight;
            m.score += weight(kind);
            if weight(kind) > weight(m.peak) {
                m.peak = kind;
            }
            if hit {
                if let Some(previous) = combat {
                    m.fight |= at - previous >= 0.25 && at - previous <= 12.;
                }
                combat = Some(at);
            }
        } else {
            let start = result.last_mut().map_or(start, |m| {
                m.end = m.end.min(at);
                start.max(m.end)
            });
            combat = hit.then_some(at);
            result.push(Moment {
                start,
                end,
                score: weight(kind),
                peak: kind,
                fight,
            });
        }
    }
    result.retain(|m| m.end - m.start >= 1.);
    result.sort_by_key(|m| std::cmp::Reverse(m.score));
    result
}

pub fn best(moments: &[Moment]) -> Vec<Moment> {
    let mut chosen: Vec<_> = moments.iter().take(5).copied().collect();
    chosen.sort_by(|a, b| a.start.total_cmp(&b.start));
    chosen
}

pub fn rebase(events: &[(f64, usize)], segments: &[Moment]) -> Markers {
    let mut offset = 0.;
    let mut markers = vec![];
    for m in segments {
        markers.extend(events.iter().filter_map(|&(t, k)| {
            (m.start..m.end)
                .contains(&t)
                .then_some((offset + t - m.start, k))
        }));
        offset += m.end - m.start;
    }
    Markers::Start(markers)
}

pub fn reel(s: &Settings, src: &Path, segments: &[Moment]) -> Result<PathBuf> {
    library_video(s, src)?;
    ensure!(
        (1..=5).contains(&segments.len()),
        "Choose up to five moments"
    );
    let mut last = 0.;
    for m in segments {
        ensure!(
            m.start >= last && m.end <= 86400. && (1.0..=35.).contains(&(m.end - m.start)),
            "Invalid reel range"
        );
        last = m.end;
    }
    let tracks = tracks(s, src)?;
    ensure!(tracks <= 8, "Too many audio tracks");
    let dir = edit_dir(s, src)?;
    let tmp = NamedTempFile::new_in(dir)?;
    let mut graph = String::new();
    let mut streams = String::new();
    let mut inputs = vec![];
    for (i, m) in segments.iter().enumerate() {
        inputs.push(vec![
            "-threads".to_owned(),
            "1".into(),
            "-ss".into(),
            format!("{:.3}", m.start),
            "-t".into(),
            format!("{:.3}", m.end - m.start),
        ]);
        graph.push_str(&format!("[{i}:v:0]setpts=PTS-STARTPTS[v{i}];"));
        streams.push_str(&format!("[v{i}]"));
        for j in 0..tracks {
            graph.push_str(&format!("[{i}:a:{j}]asetpts=PTS-STARTPTS[a{i}_{j}];"));
            streams.push_str(&format!("[a{i}_{j}]"));
        }
    }
    graph.push_str(&format!(
        "{streams}concat=n={}:v=1:a={tracks}[out]",
        segments.len()
    ));
    let labels: Vec<_> = (0..tracks).map(|i| format!("[track{i}]")).collect();
    for label in &labels {
        graph.push_str(label);
    }
    let mut output = vec![
        "-filter_complex_threads",
        "1",
        "-filter_complex",
        &graph,
        "-map",
        "[out]",
    ];
    for label in &labels {
        output.extend(["-map", label.as_str()]);
    }
    output.extend([
        "-c:v", "libx264", "-threads", "2", "-preset", "veryfast", "-crf", "18", "-c:a", "aac",
        "-f", "matroska",
    ]);
    run_inputs(
        s,
        src,
        &tmp,
        inputs
            .iter()
            .map(|args| args.iter().map(String::as_str).collect()),
        &output,
    )?;
    publish(
        dir,
        &format!(
            "{} - Highlight reel",
            jiff::Zoned::now().strftime("%H-%M-%S")
        ),
        tmp,
    )
}

#[test]
fn ranked_fights_keep_chronology_and_trim_edges() {
    let events = [(1., 0), (1., 9), (30., 0), (35., 1), (36., 4), (84., 5)];
    let list = moments(&events, 85.);
    assert_eq!(list.len(), 3);
    assert!(list[0].fight);
    assert_eq!(list[0].peak, 4);
    assert!(!list[1].fight);
    let picks = best(&list);
    assert_eq!(picks[0].start, 0.);
    assert_eq!(picks[2].end, 85.);
    assert_eq!(rebase(&events, &picks).resolve(40.)[2], (14., 0));
    let busy: Vec<_> = (0..120).map(|i| (i as f64, 0)).collect();
    let picks = best(&moments(&busy, 120.));
    assert_eq!(rebase(&busy, &picks).resolve(120.).len(), busy.len());
    assert!(picks.windows(2).all(|w| w[0].end <= w[1].start));
    assert!(picks.iter().all(|m| m.end - m.start <= 35.));
}
