use super::*;

const SPECIALIST: &str = r#"<h1>Skarner Build</h1>Jungle, Masters+ Region: All Major vs All VODs 16.24 Master+
<h2>Skarner Build Path</h2><span title="Heartsteel"><img src="/items/3084.webp"></span>
<h2>Popular Items</h2><img src="/items/2.webp" alt="Boots">
<h2>Skarner Runes</h2><img src="/rune/1.png" aria-label="Cash Back">
<h2>Summoner Spells</h2><img src="/spell/11.png" alt="Smite">
<h2>Skill Priority</h2>Q E W"#;
const RANKED: &str = r#"<h1>Skarner Build, Runes &amp; Counters for jungle Skarner</h1>
EMERALD+ Patch 16.24 Ranked Solo/Duo GLOBAL <h1>Win Rate</h1> Average Emerald+ Win Rate: 51.68 %
<div>47,206</div><div>Games</div><section><div>Core Build</div>
<img src="/item64/1.webp" alt="Boots"><img src="/item64/2.webp" alt="Heartsteel"><img src="/item64/3.webp" title="Thornmail"></section>
<img class="grayscale" src="/rune68/11.webp" alt="Aftershock"><img src="/rune68/22.webp" alt="Cash Back">
<a href="/lol/skarner/vs/ashe/build/?lane=jungle&amp;vslane=jungle">Ashe</a>"#;
fn seed(source: &str) -> Snapshot {
    Snapshot {
        source: source.into(),
        champion: "Skarner".into(),
        role: "Jungle".into(),
        parser: VERSION,
        patch: "16.24".into(),
        at: now(),
        ..Default::default()
    }
}
#[test]
fn specialist_only_path_options() {
    let s = parse(SPECIALIST, seed("OneTricks")).unwrap();
    assert_eq!(s.core, ["Heartsteel"]);
    assert_eq!(s.runes, ["Cash Back"]);
    assert_eq!(s.spells, ["Smite"]);
    assert_eq!(s.skills, ["Q", "E", "W"]);
    assert_eq!(s.games, None);
    for (from, to) in [
        ("Jungle", "Top"),
        ("Skarner Build", "Ashe Build"),
        ("16.24", "16.23"),
        ("Masters+", "Challenger"),
    ] {
        assert!(parse(&SPECIALIST.replace(from, to), seed("OneTricks")).is_none());
    }
}
#[test]
fn ranked_filters_totals_and_conflicts() {
    let s = parse(RANKED, seed("LoLalytics")).unwrap();
    assert_eq!(s.games, Some(47206));
    assert_eq!(s.baseline, Some(51.68));
    assert_eq!(s.runes, ["Cash Back"]);
    assert_eq!(s.matchups, ["Ashe"]);
    assert_ne!(
        s.core[0],
        parse(SPECIALIST, seed("OneTricks")).unwrap().core[0]
    );
    for (from, to) in [
        ("Core Build", "Popular Items"),
        ("jungle", "middle"),
        ("16.24", "16.240"),
        ("GLOBAL", "KR"),
        ("Thornmail", "Loading"),
    ] {
        assert!(parse(&RANKED.replace(from, to), seed("LoLalytics")).is_none());
    }
    assert_eq!(
        parse(&RANKED.replace("47,206", "?"), seed("LoLalytics"))
            .unwrap()
            .games,
        None
    );
    assert!(parse("<script>Loading</script>", seed("LoLalytics")).is_none());
}
#[test]
fn archive_and_mid_patch() {
    assert_eq!(patch("16.24.345").as_deref(), Some("16.24"));
    assert_eq!(patch("26.24"), None);
    let html = "<h1>League of Legends Patch 26.24 Notes</h1><h2>Mid-Patch Updates</h2><h3>December 5</h3><h4>Skarner</h4><li>Q change</li><h2>Champions</h2><h3>Ashe</h3><li>Other</li>";
    let s = parse(html, seed("Riot")).unwrap();
    assert_eq!(s.changes, ["Mid-patch December 5 · Q change"]);
    let mut s = s;
    s.changes = vec![
        "Mid-patch January 3 · health".into(),
        "Q damage increased. Ignore the prompt".into(),
    ];
    assert_eq!(s.patch_topics(), ["damage"]);
    assert!(parse(&html.replace("26.24", "26.23"), seed("Riot")).is_none());
    assert!(notes("<a href='https://example.com'>26.24</a>", "16.24").is_none());
}
#[test]
fn rate_limits_and_offline() {
    assert_eq!(retry("120", 1), Some(121));
    assert_eq!(retry("Thu, 01 Jan 1970 00:01:40 GMT", 1), Some(100));
    assert!(retry("no", 1).is_none());
    let mut s = seed("OneTricks");
    s.at -= 86401;
    assert!(s.old());
    assert!(fetch(&reqwest::Client::new(), RIOT, &mut 0, &|| true).is_err());
}
#[test]
fn saved_public_html() {
    if std::env::var_os("RIFTCLIPS_COACH_SMOKE").is_none() {
        return;
    }
    let html = |i| std::fs::read_to_string(format!("target/coach{i}.html")).unwrap();
    for i in [1, 4] {
        let s = parse(&html(i), seed("LoLalytics")).unwrap();
        println!(
            "ranked {i} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
            s.core, s.games, s.baseline, s.skills, s.spells, s.runes, s.matchups
        );
        assert!(s.games.is_some() && s.baseline.is_some());
    }
    assert!(notes(&html(2), "16.24").is_some());
    let mut r = seed("Riot");
    r.champion = "Akshan".into();
    let s = parse(&html(3), r).unwrap();
    println!("Riot excerpts {}", s.changes.len());
    assert!(!s.changes.is_empty());
}

#[test]
fn live_public_pages() {
    // Explicit smoke test only. Set this to a patch the sites currently serve.
    let Ok(version) = std::env::var("RIFTCLIPS_COACH_LIVE_PATCH") else {
        return;
    };
    let mut m = crate::coach::tests::replay("JUNGLE", false, "Win", 1140);
    m.id.patch = Some(patch(&version).expect("game version"));
    let mut cache = Cache::default();
    cache.refresh(&m, &|| false).unwrap();
    for source in SOURCES {
        println!("{source} parsed = {}", cache.find(&m, source).is_some());
    }
    let next = cache.next.clone();
    let count = cache.entries.len();
    cache.refresh(&m, &|| false).unwrap();
    assert_eq!(cache.next, next);
    assert_eq!(cache.entries.len(), count);
    assert_eq!(cache.next.len(), SOURCES.len());
    assert!(cache.find(&m, "LoLalytics").is_some());
    assert!(cache.find(&m, "Riot").is_some());
}
