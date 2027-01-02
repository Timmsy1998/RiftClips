use super::*;
use analysis::{Topic::*, review};
use serde_json::json;

fn frame(t: u32, position: &str, end: Option<&str>, trade: bool) -> Value {
    let mut events = vec![];
    if t >= 1182 {
        events.push(json!({"EventID":1,"EventName":"ChampionKill","EventTime":1182.4,"KillerName":"two#123","VictimName":"one#123"}));
    }
    if trade && t >= 1190 {
        events.push(
            json!({"EventID":2,"EventName":"BaronKill","EventTime":1190,"KillerName":"three#123"}),
        );
    }
    if t >= 1206 {
        events.push(
            json!({"EventID":3,"EventName":"DragonKill","EventTime":1206,"KillerName":"two#123"}),
        );
    }
    if let Some(result) = end {
        events.push(json!({"EventID":4,"EventName":"GameEnd","EventTime":t,"Result":result}));
    }
    json!({"activePlayer":{"riotId":"one#123","currentGold":310,"championStats":{"currentHealth":180}},
        "gameData":{"gameTime":t,"mapNumber":11,"gameMode":"CLASSIC"},
        "allPlayers":[{"riotId":"one#123","position":position,"team":"ORDER","championName":"Skarner","level":7,"isDead":(1182..1216).contains(&t),"scores":{"creepScore":t.min(240)/10,"wardScore":2},"items":[{"displayName":"Boots"}]},
            {"riotId":"two#123","championName":"Ashe","team":"CHAOS","level":8,"position":position},
            {"riotId":"three#123","championName":"Ahri","team":"ORDER","level":8}],
        "events":{"Events":events}})
}
fn observe(c: &mut Collector, v: &Value, id: u64) -> Option<Match> {
    c.observe(
        v,
        id,
        Some(420),
        patch("16.24.1"),
        Some(("segment".into(), v["gameData"]["gameTime"].as_f64()?)),
    )
}
pub(crate) fn replay(position: &str, trade: bool, result: &str, start: u32) -> Match {
    let mut c = Collector::default();
    for t in (start..1240).step_by(2) {
        assert!(observe(&mut c, &frame(t, position, None, trade), 1).is_none());
    }
    let v = frame(1240, position, Some(result), trade);
    let m = observe(&mut c, &v, 1).unwrap();
    assert!(observe(&mut c, &v, 1).is_none());
    m
}
#[test]
fn skarner_trade_outcome_and_offsets() {
    let mut m = replay("JUNGLE", true, "Win", 1140);
    assert_eq!(m.events.len(), 3);
    let r = review(&m, &[]);
    let f = &r.findings[0];
    assert_eq!(f.topic, Availability);
    assert_eq!(f.t, 1182);
    for text in [
        "19:42",
        "20:06",
        "20:16",
        "Baron",
        "Contest and causation unknown",
    ] {
        assert!(f.fact.contains(text), "{text}");
    }
    assert!(r.trend.contains("1/1"));
    assert!(!f.fact.contains("lost"));
    assert_eq!(
        f.fact,
        review(&replay("JUNGLE", true, "Lose", 1140), &[]).findings[0].fact
    );
    assert_eq!(m.seek(f.t), Some(("segment", 1167.)));
    for s in &mut m.samples {
        s.video.as_mut().unwrap().1 -= 1000.;
    }
    assert_eq!(m.seek(f.t), Some(("segment", 167.)));
    m.samples[16].video = Some(("split".into(), 32.));
    assert!(m.seek(f.t).is_none());
    for s in &mut m.samples {
        s.video = None;
    }
    assert!(m.seek(f.t).is_none());
    assert_eq!(review(&m, &[]).findings[0].topic, Availability);
    m.samples.retain(|s| s.t.abs_diff(1206) > 6);
    assert!(review(&m, &[]).trend.contains("this game 0/0"));
    assert_eq!(review(&m, &[]).findings[0].topic, Survival);
    assert!(
        !String::from_utf8(serde_json::to_vec(&m).unwrap())
            .unwrap()
            .contains("#123")
    );
}
#[test]
fn disconnect_crash_remake_and_second_match() {
    let defaults = Preferences::default();
    assert!(defaults.enabled && defaults.ai && !defaults.online && !defaults.vulkan);
    let mut c = Collector::default();
    let end = frame(1240, "TOP", Some("Win"), false);
    assert!(observe(&mut c, &end, 1).is_none());
    assert!(observe(&mut c, &frame(100, "TOP", None, false), 1).is_none());
    assert!(observe(&mut c, &frame(150, "TOP", Some("Lose"), false), 1).is_none());
    assert!(observe(&mut c, &frame(1000, "TOP", None, false), 2).is_none());
    assert!(observe(&mut c, &Value::Null, 2).is_none());
    assert!(observe(&mut c, &end, 1).is_none());
    assert!(observe(&mut c, &frame(1150, "TOP", None, false), 3).is_none());
    let mut bad = end.clone();
    bad["events"]["Events"][2]["EventID"] = Value::Null;
    assert!(observe(&mut c, &bad, 3).is_none());
    assert!(observe(&mut Collector::default(), &end, 3).is_none());
    let m = observe(&mut c, &end, 3).unwrap();
    assert_eq!(m.samples[0].t, 1150);
    assert_eq!(m.id.game, 3);
    assert_eq!(m.gaps, 2);
    assert!(review(&m, &[]).trend.contains("this game 0/0"));
}
#[test]
fn labelled_role_examples_and_correction() {
    for (position, role, expected) in [
        ("TOP", "Top", Level),
        ("JUNGLE", "Jungle", Income),
        ("MIDDLE", "Middle", Level),
        ("BOTTOM", "Bottom", Survival),
        ("UTILITY", "Support", Vision),
    ] {
        let mut m = replay(position, false, "Lose", 120);
        m.events.retain(|e| e.death);
        assert_eq!(m.role, role);
        let r = review(&m, &[]);
        let labels = match role {
            "Support" => vec![Vision, Survival],
            "Jungle" => vec![Income, Survival],
            _ => vec![Level, Income, Survival],
        };
        assert!(r.findings.iter().any(|f| f.topic == expected));
        assert_eq!(r.findings.len(), labels.len());
        assert!(
            labels
                .iter()
                .all(|topic| r.findings.iter().any(|f| f.topic == *topic))
        );
        if role == "Bottom" {
            assert_eq!(r.findings[0].topic, Survival);
        }
        if role == "Support" {
            assert!(!r.findings.iter().any(|f| f.topic == Income));
            m.events.push(Event {
                kind: "ChampionKill".into(),
                allied: Some(true),
                involved: false,
                credit_known: true,
                death: false,
                t: 1230,
            });
            assert_eq!(review(&m, &[]).findings[0].topic, Participation);
            m.role = "Middle".into();
            assert!(review(&m, &[]).findings.iter().any(|f| f.topic == Income));
        }
    }
}
#[test]
fn compare_only_known_matching_history() {
    let m = replay("JUNGLE", false, "Win", 1140);
    let mut old = m.clone();
    old.id.game = 10;
    old.date = "2020-01-01 00:00".into();
    assert!(!review(&old, &[&m]).trend.contains("earlier 1/1"));
    assert!(review(&m, &[&old]).trend.contains("earlier 1/1"));
    for i in 0..5 {
        let mut other = old.clone();
        match i {
            0 => other.id.account.clear(),
            1 => other.id.champ.clear(),
            2 => other.role.clear(),
            3 => other.id.queue = None,
            _ => other.id.patch = patch("16.23.2"),
        }
        assert!(!m.comparable(&other));
    }
    assert!(review(&m, &[]).trend.contains("earlier 0/0"));
}

// Only run on an isolated installation. A normal test run never downloads weights.
#[test]
fn local_inference() {
    if std::env::var_os("RIFTCLIPS_COACH_INFERENCE").is_none() {
        return;
    }
    std::fs::create_dir_all(config::data()).unwrap();
    runtime::install(false, &|| false).unwrap();
    if std::env::var_os("RIFTCLIPS_COACH_DOWNLOAD").is_some() && !model::path().exists() {
        std::fs::create_dir_all(config::data()).unwrap();
        let progress = AtomicU64::new(0);
        if model::download(&|| false, &progress).is_err() {
            panic!(
                "download failed after {} bytes",
                progress.load(Ordering::Relaxed)
            )
        }
        assert_eq!(progress.load(Ordering::Relaxed), model::SIZE);
    }
    let m = replay("JUNGLE", true, "Win", 120);
    let r = review(&m, &[]);
    let start = Instant::now();
    let c = model::choose(&r, &m.role, m.id.patch.as_deref(), None, false, &|| false).unwrap();
    println!(
        "CPU {:?}, {:?}, {:?}",
        start.elapsed(),
        c,
        r.findings[c.evidence].topic
    );
    assert!(c.action < 2);
}

// Run in isolation on Windows. Process I/O counters include cached transfers.
#[test]
fn synthetic_cost() {
    if std::env::var_os("RIFTCLIPS_COACH_MEASURE").is_none() {
        return;
    }
    fn counters() -> [i64; 5] {
        use windows_sys::Win32::{
            Foundation::FILETIME,
            System::{
                ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
                Threading::{
                    GetCurrentProcess, GetProcessIoCounters, GetProcessTimes, IO_COUNTERS,
                },
            },
        };
        let mut mem = PROCESS_MEMORY_COUNTERS_EX::default();
        let mut io = IO_COUNTERS::default();
        let [mut a, mut b, mut k, mut u] = [FILETIME::default(); 4];
        // The current-process pseudo-handle needs no close. Each output points
        // to writable stack storage for the duration of its call.
        unsafe {
            let process = GetCurrentProcess();
            let len = std::mem::size_of_val(&mem) as u32;
            assert_ne!(
                K32GetProcessMemoryInfo(process, (&raw mut mem).cast(), len),
                0
            );
            assert_ne!(GetProcessIoCounters(process, &mut io), 0);
            assert_ne!(GetProcessTimes(process, &mut a, &mut b, &mut k, &mut u), 0);
        }
        let ticks = |t: FILETIME| (i64::from(t.dwHighDateTime) << 32) + i64::from(t.dwLowDateTime);
        [
            (ticks(k) + ticks(u)) / 10,
            mem.WorkingSetSize as i64,
            mem.PrivateUsage as i64,
            io.ReadTransferCount as i64,
            io.WriteTransferCount as i64,
        ]
    }
    for trial in 0..4 {
        for enabled in [false, true] {
            let (tx, rx) = mpsc::sync_channel(2);
            let feed = Feed {
                tx,
                enabled: Arc::new(AtomicBool::new(enabled)),
                epoch: Arc::default(),
                busy: Arc::default(),
            };
            let mut c = Collector::default();
            let mut nanos = 0;
            let before = counters();
            for t in (0..3600).step_by(2) {
                let v = frame(t, "JUNGLE", None, false);
                let now = Instant::now();
                feed.send(v, None, now);
                nanos += now.elapsed().as_nanos();
                if let Ok(f) = rx.try_recv() {
                    std::hint::black_box(observe(&mut c, &f.value, 1));
                }
            }
            let mut delta = counters();
            for (d, b) in delta.iter_mut().zip(before) {
                *d -= b;
            }
            assert_eq!(c.current().is_some(), enabled);
            println!(
                "trial {trial} enabled={enabled} send_ns={} cpu_us/ws/private/read/write={delta:?}",
                nanos / 1800
            );
        }
    }
}

#[test]
fn history_retention_and_deletion() {
    // Keep configuration and environment changes outside the parallel test process.
    let Some(dir) = std::env::var_os("RIFTCLIPS_COACH_TEST_DATA") else {
        let root = tempfile::tempdir().unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "coach::tests::history_retention_and_deletion"])
            .env("LOCALAPPDATA", root.path())
            .env("RIFTCLIPS_COACH_TEST_DATA", root.path())
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        return;
    };
    let root = std::path::PathBuf::from(dir);
    assert!(root.starts_with(std::env::temp_dir()));
    assert_eq!(config::data().parent(), Some(root.as_path()));
    std::fs::create_dir(config::data()).unwrap();
    let m = replay("JUNGLE", false, "Win", 1140);
    assert!(m.valid());
    let mut old = m.clone();
    old.id.game = 10;
    write(
        HISTORY,
        &History {
            games: vec![m, old],
            videos: vec![("segment".into(), "key".into())],
        },
    )
    .unwrap();
    std::fs::write(config::data().join(PREFS), b"{").unwrap();
    let invalid = Service::new(&Settings::default());
    assert!(!invalid.prefs.enabled && !invalid.prefs.ai);
    drop(invalid);
    let off = Preferences {
        enabled: false,
        ai: false,
        ..Default::default()
    };
    write(PREFS, &off).unwrap();
    let mut s = Service::new(&Settings::default());
    assert!(!s.prefs.enabled && !s.prefs.ai);
    let p = Preferences {
        enabled: true,
        ai: false,
        limit: 1,
        ..Default::default()
    };
    s.configure(p);
    s.configure(off);
    assert!(!s.feed.enabled.load(Ordering::Acquire));
    s.configure(p);
    assert_eq!(s.feed.epoch.load(Ordering::Acquire), 3);
    s.correct(1, "Support".into());
    drop(s);
    let h = read::<History>(HISTORY, 1 << 20).unwrap();
    assert_eq!(h.games.len(), 1);
    assert_eq!(h.games[0].role, "Support");
    let s = Service::new(&Settings::default());
    s.delete();
    drop(s);
    let h = read::<History>(HISTORY, 1 << 20).unwrap();
    assert!(h.games.is_empty() && h.videos.is_empty());
}

#[test]
fn purchase_window_uses_earlier_information() {
    let mut m = replay("JUNGLE", false, "Win", 1140);
    m.samples[1]
        .items
        .as_mut()
        .unwrap()
        .push("Heartsteel".into());
    m.samples[1].gold = Some(12);
    let r = review(&m, &[]);
    let (when, context) = &r.inventory[0];
    assert!(when.contains("19:00") && when.contains("19:02"));
    assert!(context.contains("310 held gold") && !context.contains("12 held gold"));
    let mut invalid = m.clone();
    invalid.samples[1].t = 0;
    assert!(!invalid.valid());
    invalid = m;
    invalid.id.patch = Some("../other".into());
    assert!(!invalid.valid());
}

#[test]
fn unknown_role_keeps_farm_advice_locked() {
    let mut m = replay("JUNGLE", false, "Win", 120);
    m.role = "Unknown".into();
    assert!(review(&m, &[]).findings.iter().all(|f| f.topic != Income));
}

// Opt-in export for evaluating the real Dashboard in a disposable test profile.
#[test]
fn preview_coach() {
    let Some(path) = std::env::var_os("RIFTCLIPS_COACH_PREVIEW") else {
        return;
    };
    let root = std::path::PathBuf::from(path);
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    let name = root.file_name().unwrap().to_str().unwrap();
    assert_eq!(name.len(), 36);
    assert!(name.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'));
    std::fs::create_dir(&root).unwrap();
    let dir = root.join(config::data().file_name().unwrap());
    std::fs::create_dir(&dir).unwrap();
    let mut m = replay("JUNGLE", true, "Win", 1140);
    m.date = "Synthetic fixture".into();
    for s in &mut m.samples {
        s.video = None
    }
    assert!(m.valid());
    let history = History {
        games: vec![m],
        videos: vec![],
    };
    let prefs = Preferences {
        enabled: true,
        ai: false,
        ..Default::default()
    };
    std::fs::write(dir.join(HISTORY), serde_json::to_vec(&history).unwrap()).unwrap();
    std::fs::write(dir.join(PREFS), serde_json::to_vec(&prefs).unwrap()).unwrap();
}

#[test]
fn missing_credit_is_not_a_missed_rotation() {
    for (assists, expected) in [
        (Value::Null, false),
        (json!(["unknown"]), false),
        (json!(["one#123"]), false),
        (json!([]), true),
    ] {
        let mut c = Collector::default();
        let mut game = None;
        for t in [600, 602, 604] {
            let mut v = frame(t, "UTILITY", (t == 604).then_some("Win"), false);
            v["events"]["Events"].as_array_mut().unwrap().insert(0,json!({"EventID":1,"EventName":"ChampionKill","EventTime":600,"KillerName":"three#123","VictimName":"two#123","Assisters":assists}));
            game = observe(&mut c, &v, 1);
        }
        let r = review(&game.unwrap(), &[]);
        assert_eq!(
            r.findings.iter().any(|f| f.topic == Participation),
            expected
        );
    }
}
