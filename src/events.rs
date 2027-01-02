use crate::config::Settings;
use jiff::Zoned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    time::{Duration, Instant},
};

mod escape;

const FIGHT: usize = 16;
const COMEBACK: usize = 17;
const ESCAPE: usize = 18;
pub const EVENTS: [&str; 19] = [
    "Kill",
    "Double kill",
    "Triple kill",
    "Quadra kill",
    "Pentakill",
    "Death",
    "Assist",
    "Dragon steal",
    "Baron steal",
    "First blood",
    "Shutdown",
    "Dragon kill",
    "Baron kill",
    "Herald kill",
    "Turret kill",
    "Inhibitor kill",
    "Fight",
    "Comeback",
    "Close escape",
];
// Existing recordings store League markers 0..16 and game banners 16..30.
const BANNER_START: usize = 16;
const EXTRA_START: usize = 30;
fn marker_id(rule: usize) -> usize {
    if rule < BANNER_START {
        rule
    } else {
        EXTRA_START + (rule - BANNER_START)
    }
}
const BANNERS: &[&str] = &[
    "Augment selection",
    "Portal selection",
    "Ace",
    "Clutch",
    "Flawless",
    "Spike planted",
    "Round won",
    "Round lost",
    "Defuser planted",
    "Match victory",
    "Match defeat",
    "Victory",
    "Defeat",
    "TFT match end",
];
pub fn marker_label(kind: usize) -> Option<&'static str> {
    match kind {
        0..BANNER_START => EVENTS.get(kind),
        BANNER_START..EXTRA_START => BANNERS.get(kind - BANNER_START),
        _ => EVENTS.get(kind - EXTRA_START + BANNER_START),
    }
    .copied()
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub enabled: bool,
    pub before: u64,
    pub after: u64,
}
pub fn defaults() -> BTreeMap<String, Rule> {
    EVENTS
        .into_iter()
        .zip([
            (20, 10),
            (30, 10),
            (40, 10),
            (45, 15),
            (60, 15),
            (20, 5),
            (15, 5),
            (30, 10),
            (30, 10),
            (20, 10),
            (20, 10),
            (30, 10),
            (30, 10),
            (25, 10),
            (20, 10),
            (20, 10),
            (25, 10),
            (30, 10),
            (20, 5),
        ])
        .enumerate()
        .map(|(index, (name, (before, after)))| {
            (
                name.into(),
                Rule {
                    enabled: index < 9 && name != "Assist",
                    before,
                    after,
                },
            )
        })
        .collect()
}

pub(crate) fn name(v: &Value) -> String {
    v.as_str().unwrap_or_default().trim().to_lowercase()
}
fn aliases(v: &Value) -> HashSet<String> {
    ["riotId", "summonerName", "riotIdGameName"]
        .map(|k| name(&v[k]))
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect()
}
pub(crate) fn player(v: &Value) -> Option<(String, HashSet<String>)> {
    let active = &v["activePlayer"];
    let roster = v["allPlayers"].as_array()?;
    for k in ["riotId", "summonerName", "riotIdGameName"] {
        let id = name(&active[k]);
        let mut matches = roster.iter().filter(|p| aliases(p).contains(&id));
        if let Some(me) = matches.next()
            && matches.next().is_none()
        {
            let mut ids = aliases(me);
            ids.extend(aliases(active));
            for p in roster.iter().filter(|p| *p != me) {
                for a in aliases(p) {
                    ids.remove(&a);
                }
            }
            let known = ["rawChampionName", "championName"]
                .into_iter()
                .find_map(|k| crate::catalog::champion(me[k].as_str()?));
            if let Some(c) = known {
                return Some((c.name.clone(), ids));
            }
            let champ = me["championName"]
                .as_str()?
                .chars()
                .filter(|c| c.is_alphanumeric() || " -'".contains(*c))
                .take(48)
                .collect::<String>();
            return Some((champ.trim().to_string(), ids));
        }
    }
    None
}
pub(crate) fn unique_player<'a>(v: &'a Value, ids: &HashSet<String>) -> Option<&'a Value> {
    let mut players = v["allPlayers"]
        .as_array()?
        .iter()
        .filter(|p| !aliases(p).is_disjoint(ids));
    let player = players.next()?;
    players.next().is_none().then_some(player)
}

// Use the score before this play, even when several kills arrive in one poll.
fn kill_deficit(v: &Value, ids: &HashSet<String>, history: &[Value]) -> Option<i64> {
    let me = unique_player(v, ids)?;
    let team = me["team"].as_str()?;
    let mut sides = BTreeMap::new();
    let mut opponents = false;
    for p in v["allPlayers"].as_array()? {
        if !matches!(p["team"].as_str()?, "ORDER" | "CHAOS") {
            return None;
        }
        let ally = p["team"] == team;
        opponents |= !ally;
        for alias in aliases(p) {
            sides
                .entry(alias)
                .and_modify(|side| *side = 0)
                .or_insert(if ally { -1 } else { 1 });
        }
    }
    opponents.then(|| {
        history
            .iter()
            .filter(|e| e["EventName"] == "ChampionKill")
            .filter_map(|e| sides.get(&name(&e["KillerName"])))
            .sum()
    })
}

fn allied_objective(v: &Value, e: &Value, ids: &HashSet<String>) -> Option<usize> {
    let kind = match e["EventName"].as_str()? {
        "DragonKill" => 11,
        "BaronKill" => 12,
        "HeraldKill" => 13,
        "TurretKilled" => 14,
        "InhibKilled" => 15,
        _ => return None,
    };
    let killer = name(&e["KillerName"]);
    if killer.is_empty() || ids.contains(&killer) {
        return None;
    }
    let me = unique_player(v, ids)?;
    let ally = unique_player(v, &HashSet::from([killer]))?;
    let team = me["team"].as_str()?;
    (matches!(team, "ORDER" | "CHAOS") && ally["team"] == team && ally != me).then_some(kind)
}

fn classify(e: &Value, ids: &HashSet<String>) -> Option<usize> {
    let mine = ids.contains(&name(&e["KillerName"]));
    match e["EventName"].as_str()? {
        "ChampionKill" if mine => Some(0),
        "ChampionKill" if ids.contains(&name(&e["VictimName"])) => Some(5),
        "ChampionKill"
            if e["Assisters"]
                .as_array()?
                .iter()
                .any(|a| ids.contains(&name(a))) =>
        {
            Some(6)
        }
        "Multikill" if mine => e["KillStreak"]
            .as_u64()
            .filter(|n| (2..=5).contains(n))
            .map(|n| n as usize - 1),
        "FirstBlood" if ids.contains(&name(&e["Recipient"])) => Some(9),
        kind @ ("DragonKill" | "BaronKill")
            if mine
                && (e["Stolen"] == true
                    || e["Stolen"].as_f64() == Some(1.)
                    || matches!(name(&e["Stolen"]).as_str(), "true" | "1" | "1.0")) =>
        {
            match kind {
                "DragonKill" => Some(7),
                "BaronKill" => Some(8),
                _ => None,
            }
        }
        "DragonKill" if mine => Some(11),
        "BaronKill" if mine => Some(12),
        "HeraldKill" if mine => Some(13),
        "TurretKilled" if mine => Some(14),
        "InhibKilled" if mine => Some(15),
        _ => None,
    }
}

// Live Client Data doesn't expose gold bounties. Detect a broken killing spree.
fn shutdown(history: &[Value], victim: &Value, v: &Value) -> bool {
    let Some(enemy) = unique_player(v, &HashSet::from([name(victim)])) else {
        return false;
    };
    let names = aliases(enemy);
    let mut unique = names.clone();
    for other in v["allPlayers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| *p != enemy)
    {
        for alias in aliases(other) {
            unique.remove(&alias);
        }
    }
    // An ambiguous death may have ended the streak. Never credit an ambiguous kill.
    history
        .iter()
        .rev()
        .filter(|e| e["EventName"] == "ChampionKill")
        .take_while(|e| !names.contains(&name(&e["VictimName"])))
        .filter(|e| unique.contains(&name(&e["KillerName"])))
        .take(3)
        .count()
        == 3
}

pub const TEST_SECONDS: u64 = 8;
pub const BANNER_SECONDS: u64 = 25;

pub struct Job {
    pub folder: String,
    pub title: String,
    pub length: u64,
    pub due: Instant,
    pub events: Vec<(Instant, usize)>,
    at: Instant,
    kind: usize,
}
impl Job {
    pub fn test(folder: Option<String>, source: &str) -> Self {
        let now = Zoned::now();
        Self {
            folder: folder.unwrap_or_else(|| now.strftime("%Y/%m/%d").to_string()),
            title: format!("{} - Test - {source}", now.strftime("%H-%M-%S")),
            length: TEST_SECONDS,
            due: Instant::now() + Duration::from_secs(TEST_SECONDS),
            events: vec![],
            at: Instant::now(),
            kind: usize::MAX,
        }
    }
}
#[derive(Default)]
pub struct Tracker {
    pub tft: crate::tft::Session,
    pub markers: Vec<(Instant, usize)>,
    recent: Vec<(Instant, usize)>,
    last: Option<u64>,
    last_combat: Option<(f64, String)>,
    rally: Option<(f64, i64)>,
    escape: escape::Escape,
    game: f64,
    folder: String,
    pub pending: Vec<Job>,
    pub summary: Option<Summary>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Summary {
    kills: u16,
    deaths: u16,
    assists: u16,
    cs: Option<u16>,
    seconds: u32,
    win: Option<bool>,
}
#[derive(Default)]
pub struct Session {
    streak: i64,
    wins: u64,
    losses: u64,
    kills: u64,
    deaths: u64,
    assists: u64,
    seconds: u64,
}
impl Session {
    pub fn add(&mut self, game: Summary) -> Option<String> {
        if game.win? {
            self.streak = self.streak.max(0) + 1;
            self.wins += 1;
        } else {
            self.streak = self.streak.min(0) - 1;
            self.losses += 1;
        }
        self.kills += u64::from(game.kills);
        self.deaths += u64::from(game.deaths);
        self.assists += u64::from(game.assists);
        self.seconds += u64::from(game.seconds);
        Some(format!(
            "{}W {}L   {}/{}/{} K/D/A   {}m",
            self.wins,
            self.losses,
            self.kills,
            self.deaths,
            self.assists,
            self.seconds / 60
        ))
    }

    pub fn highlights(&self) -> String {
        let games = (self.wins + self.losses).max(1);
        format!(
            "{:.0}% wins   {:.2} KDA   {}{} streak",
            self.wins as f64 * 100. / games as f64,
            (self.kills + self.assists) as f64 / self.deaths.max(1) as f64,
            self.streak.unsigned_abs(),
            if self.streak > 0 { "W" } else { "L" }
        )
    }
}
#[test]
fn session_counts_only_finished_games() {
    let mut session = Session::default();
    let mut sample = Summary {
        win: None,
        kills: 1,
        deaths: 2,
        assists: 3,
        cs: None,
        seconds: 90,
    };
    assert!(session.add(sample).is_none());
    sample.win = Some(true);
    session.add(sample);
    sample.win = Some(false);
    assert_eq!(session.add(sample).unwrap(), "1W 1L   2/4/6 K/D/A   3m");
    assert_eq!(session.highlights(), "50% wins   2.00 KDA   1L streak");
    session.add(sample);
    assert_eq!(session.highlights(), "33% wins   2.00 KDA   2L streak");
}
impl Summary {
    pub fn kda(self) -> (u16, u16, u16) {
        (self.kills, self.deaths, self.assists)
    }
    pub fn farm(self) -> Option<(u16, u32)> {
        self.cs
            .filter(|_| self.seconds > 0)
            .map(|cs| (cs, self.seconds))
    }
    pub fn outcome(self) -> Option<bool> {
        self.win
    }
    fn sample(v: &Value, ids: &HashSet<String>, game: f64, events: &[Value]) -> Option<Self> {
        let mut players = v["allPlayers"]
            .as_array()?
            .iter()
            .filter(|p| !aliases(p).is_disjoint(ids));
        let scores = &players.next()?["scores"];
        if players.next().is_some() {
            return None;
        }
        let stat = |key: &str| u16::try_from(scores[key].as_u64()?).ok();
        let end = events.iter().rev().find(|e| e["EventName"] == "GameEnd");
        let win = match end.and_then(|e| e["Result"].as_str()) {
            Some("Win") => Some(true),
            Some("Lose") => Some(false),
            _ => None,
        };
        Some(Self {
            kills: stat("kills")?,
            deaths: stat("deaths")?,
            assists: stat("assists")?,
            cs: stat("creepScore"),
            seconds: game as u32,
            win,
        })
    }
    pub fn label(self) -> String {
        let result = match self.win {
            Some(true) => "Victory",
            Some(false) => "Defeat",
            None => "Last seen",
        };
        let cs = self
            .cs
            .map(|n| format!("    ·    {n} CS"))
            .unwrap_or_default();
        format!(
            "{result}   {}:{:02}    ·    {}/{}/{} K/D/A{cs}",
            self.seconds / 60,
            self.seconds % 60,
            self.kills,
            self.deaths,
            self.assists
        )
    }
    fn key(root: &std::path::Path, group: &str) -> String {
        use sha2::{Digest, Sha256};
        let digest = Sha256::new()
            .chain_update(root.as_os_str().as_encoded_bytes())
            .chain_update([0])
            .chain_update(group)
            .finalize();
        format!("summary-{digest:x}.json")
    }
    pub fn save(self, root: &std::path::Path, folder: &str) -> anyhow::Result<()> {
        crate::config::write(
            &Self::key(root, &folder.replace('/', "-")),
            &serde_json::to_vec(&self)?,
        )
    }
    pub fn load(root: &std::path::Path, group: &str) -> Option<Self> {
        use std::io::Read;
        let file = std::fs::File::open(crate::config::data().join(Self::key(root, group))).ok()?;
        serde_json::from_reader(file.take(512)).ok()
    }
}
#[test]
fn match_summary_uses_only_own_scores_and_known_results() {
    let v = serde_json::json!({"allPlayers":[{"riotId":"someone"},{"riotId":"me","scores":{"kills":7,"deaths":2,"assists":3}}]});
    let ids = aliases(&v["allPlayers"][1]);
    let end = serde_json::json!({"EventName":"GameEnd","Result":"Win"});
    let sample = Summary::sample(&v, &ids, 749., &[end]).unwrap();
    assert_eq!(sample.label(), "Victory   12:29    ·    7/2/3 K/D/A");
    let legacy: Summary =
        serde_json::from_str(r#"{"kills":7,"deaths":2,"assists":3,"seconds":749,"win":true}"#)
            .unwrap();
    assert_eq!(legacy.label(), sample.label());
    let mut scored = v.clone();
    for cs in [0, 154, 70000] {
        scored["allPlayers"][1]["scores"]["creepScore"] = cs.into();
        let summary = Summary::sample(&scored, &ids, 749., &[]).unwrap();
        assert_eq!(summary.cs, u16::try_from(cs).ok());
        assert_eq!(summary.label().ends_with(&format!("{cs} CS")), cs < 70000);
    }
    assert_eq!(Summary::sample(&v, &ids, 10., &[]).unwrap().win, None);
    assert!(Summary::sample(&v, &HashSet::new(), 10., &[]).is_none());
}

fn game_time(v: &Value) -> Option<f64> {
    v["gameData"]["gameTime"]
        .as_f64()
        .filter(|t| (0.0..86400.).contains(t))
}

fn match_folder(
    stamp: &Zoned,
    game: f64,
    champ: &str,
    v: &Value,
    s: &Settings,
    lookup: impl FnOnce() -> Option<u64>,
) -> Option<String> {
    let start = stamp.checked_sub(Duration::from_secs_f64(game)).ok()?;
    let token = crate::catalog::token(
        &v["gameData"],
        || if s.exact_queue { lookup() } else { None },
    );
    Some(format!(
        "{} - {champ} - {token}",
        start.strftime("%Y/%m/%d/%H-%M-%S")
    ))
}

pub fn test_folder(
    v: &Value,
    s: &Settings,
    lookup: impl FnOnce() -> Option<u64>,
) -> Option<String> {
    match_folder(&Zoned::now(), game_time(v)?, &player(v)?.0, v, s, lookup)
}

// Merge only overlapping, still buffered player combat. Never shorten either clip.
fn merge_fight(previous: &mut Job, next: &Job, capacity: u64) -> bool {
    let combat = |k| matches!(k, 0..=6 | 9 | 10 | FIGHT | COMEBACK | ESCAPE);
    if !combat(previous.kind)
        || !combat(next.kind)
        || previous.folder != next.folder
        || next.at > previous.due
        || next.at.duration_since(previous.at) > Duration::from_secs(12)
    {
        return false;
    }
    let end = previous.due.max(next.due);
    let extend = |job: &Job| {
        job.length
            + end
                .duration_since(job.due)
                .as_nanos()
                .div_ceil(1_000_000_000) as u64
    };
    let length = extend(previous).max(extend(next));
    if length > capacity {
        return false;
    }
    let score = |k| match k {
        1..=4 => 10 + k,
        9 | 10 => 5,
        COMEBACK => 6,
        ESCAPE => 4,
        FIGHT => 3,
        0 => 4,
        5 => 2,
        _ => 1,
    };
    if score(next.kind) > score(previous.kind) {
        previous.title.clone_from(&next.title);
        previous.kind = next.kind;
    }
    previous.length = length;
    previous.due = end;
    previous.at = next.at;
    true
}

#[test]
fn fight_windows_preserve_both_edges_and_respect_buffer() {
    let mut first = Job::test(None, "game");
    first.kind = 0;
    first.length = 30;
    first.due = first.at + Duration::from_secs(10);
    let mut next = Job::test(None, "game");
    next.folder.clone_from(&first.folder);
    next.kind = 5;
    next.length = 25;
    next.at = first.at + Duration::from_millis(6500);
    next.due = next.at + Duration::from_secs(5);
    assert!(!merge_fight(&mut first, &next, 31));
    assert!(merge_fight(&mut first, &next, 32));
    assert_eq!(first.length, 32);
    next.kind = 7;
    assert!(!merge_fight(&mut first, &next, 90));
    next.kind = 0;
    next.at += Duration::from_secs(14);
    assert!(!merge_fight(&mut first, &next, 90));
}

impl Tracker {
    // Keep both clips when a higher-priority event cannot cover the earlier
    // play. Only remove a pending job after its entire interval fits.
    fn enqueue(&mut self, mut next: Job, capacity: u64) {
        for i in (0..self.pending.len()).rev() {
            if merge_fight(&mut self.pending[i], &next, capacity) {
                next = self.pending.remove(i);
            }
        }
        if self.pending.len() < 64 {
            self.pending.push(next);
        }
    }

    pub fn window(&mut self, label: &str) -> String {
        if self.folder.is_empty() {
            self.folder = format!("{} - {label}", Zoned::now().strftime("%Y/%m/%d/%H-%M-%S"));
        }
        label.to_owned()
    }
    fn note(&mut self, at: Instant, kind: usize, now: Instant, for_match: bool) {
        if for_match && self.markers.len() < 2048 {
            self.markers.push((at, kind));
        }
        // Include neighbouring events, even when their own clip rule is off or merged.
        self.recent
            .retain(|(t, _)| now.duration_since(*t) <= Duration::from_secs(100));
        if self.recent.len() < 2048 {
            self.recent.push((at, kind));
        }
    }

    pub fn take_job(&mut self, index: usize) -> Job {
        let mut job = self.pending.remove(index);
        if job.kind != usize::MAX {
            job.events.clone_from(&self.recent);
        }
        job
    }

    pub fn highlight(&mut self, event: &str, at: Option<Instant>) -> Job {
        let now = Instant::now();
        let kind = BANNERS
            .iter()
            .position(|&name| name == event)
            .map_or(usize::MAX, |i| i + BANNER_START);
        if let Some(at) = at
            && kind != usize::MAX
        {
            self.note(at, kind, now, true);
        }
        Job {
            folder: self.folder.clone(),
            title: format!("{} - {event}", Zoned::now().strftime("%H-%M-%S")),
            length: BANNER_SECONDS,
            due: now + Duration::from_secs(5),
            events: self.recent.clone(),
            at: now,
            kind,
        }
    }
    pub fn banner(&mut self, event: &'static str) {
        let job = self.highlight(event, Some(Instant::now()));
        self.pending.push(job);
    }
    pub fn folder(&self) -> &str {
        &self.folder
    }

    fn comeback(&mut self, time: f64, deficit: i64) -> bool {
        if let Some((start, behind)) = self.rally.take()
            && (0.0..=20.).contains(&(time - start))
            && deficit < behind
        {
            return true;
        }
        self.rally = (deficit >= 5).then_some((time, deficit));
        false
    }

    fn fight(&mut self, e: &Value, game: f64) -> bool {
        let Some(time) = e["EventTime"].as_f64().filter(|t| (0.0..=game).contains(t)) else {
            return false;
        };
        let victim = name(&e["VictimName"]);
        if victim.is_empty() {
            return false;
        }
        let hit = self.last_combat.as_ref().is_some_and(|(previous, other)| {
            other != &victim && (0.0..=12.).contains(&(time - previous))
        });
        self.last_combat = Some((time, victim));
        hit
    }

    fn combat_window(&self, rule: &Rule, at: Instant, now: Instant) -> (u64, u64) {
        let mut start = at;
        // Walk back through the same exchange, including plays whose own
        // clip rule is disabled. Never extend across a break in combat.
        for &(time, marker) in self.recent.iter().rev() {
            if !matches!(marker, 0..=6 | 9 | 10) || time > start {
                continue;
            }
            if start.duration_since(time) > Duration::from_secs(12) {
                break;
            }
            start = time;
        }
        let after = rule.after.max(5);
        let elapsed = now.duration_since(start).as_nanos().div_ceil(1_000_000_000) as u64;
        ((rule.before + after + elapsed).min(90), after)
    }

    fn trigger(&mut self, s: &Settings, champ: &str, kind: usize, at: Instant, now: Instant) {
        self.note(at, marker_id(kind), now, s.record_match());
        // Preserve the shutdown marker even when only ordinary kills are saved.
        let kind = if kind == 10 && !s.rules["Shutdown"].enabled {
            0
        } else {
            kind
        };
        let label = EVENTS[kind];
        let rule = &s.rules[label];
        if !rule.enabled || (s.record_match() && !s.match_clips) {
            return;
        }
        let (length, after) =
            if s.dynamic_clips && matches!(kind, 0..=6 | 9 | 10 | FIGHT | COMEBACK | ESCAPE) {
                self.combat_window(rule, at, now)
            } else {
                (rule.before + rule.after, rule.after)
            };
        let next = Job {
            folder: self.folder.clone(),
            title: format!("{} - {champ} - {label}", Zoned::now().strftime("%H-%M-%S")),
            length,
            due: now + Duration::from_secs(after),
            events: vec![],
            at: now,
            kind,
        };
        self.enqueue(next, s.clip_capacity());
    }

    pub fn update(
        &mut self,
        v: &Value,
        s: &Settings,
        now: Instant,
        lookup: impl FnOnce() -> Option<u64>,
    ) -> Option<String> {
        let (champ, ids) = player(v)?;
        let game = game_time(v)?;
        let events = v["events"]["Events"].as_array()?;
        let stamp = Zoned::now();
        if self.folder.is_empty() || game + 3. < self.game {
            *self = Self::default();
            self.folder = match_folder(&stamp, game, &champ, v, s, lookup)?;
            self.last = events
                .iter()
                .filter(|e| e["EventTime"].as_f64().is_some_and(|t| t < game - 2.))
                .filter_map(|e| e["EventID"].as_u64())
                .max();
        }
        self.game = game;
        if (s.record_match() || s.events_enabled())
            && let Some(sample) = Summary::sample(v, &ids, game, events)
        {
            self.summary = Some(sample);
        }
        for (position, e) in events.iter().enumerate() {
            let Some(id) = e["EventID"].as_u64() else {
                continue;
            };
            if self.last.is_some_and(|last| id <= last) {
                continue;
            }
            self.last = Some(id);
            let Some(kind) = classify(e, &ids).or_else(|| {
                if s.allied_objectives {
                    allied_objective(v, e, &ids)
                } else {
                    None
                }
            }) else {
                continue;
            };
            let kind = match kind {
                0 if shutdown(&events[..position], &e["VictimName"], v) => 10,
                7 | 8 if !s.rules[EVENTS[kind]].enabled && s.rules[EVENTS[kind + 4]].enabled => {
                    kind + 4
                }
                _ => kind,
            };
            let delay = e["EventTime"]
                .as_f64()
                .map_or(0., |t| (game - t).clamp(0., 86400.));
            let Some(at) = now.checked_sub(Duration::from_secs_f64(delay)) else {
                continue;
            };
            self.trigger(s, &champ, kind, at, now);
            if kind == 5 {
                self.rally = None;
                self.escape = escape::Escape::default();
            } else if matches!(kind, 0 | 6 | 10)
                && let Some(time) = e["EventTime"].as_f64().filter(|t| (0.0..=game).contains(t))
                && let Some(deficit) = kill_deficit(v, &ids, &events[..position])
                && self.comeback(time, deficit)
            {
                self.trigger(s, &champ, COMEBACK, at, now);
            }
            if matches!(kind, 0 | 5 | 6 | 10) && self.fight(e, game) {
                self.trigger(s, &champ, FIGHT, at, now);
            }
        }
        if self.escape.sample(v, &ids, game) {
            self.trigger(s, &champ, ESCAPE, now, now);
        }
        Some(champ)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn objectives_and_sprees_are_player_specific() {
        let ids = HashSet::from(["me".to_string()]);
        for (i, event) in [
            "DragonKill",
            "BaronKill",
            "HeraldKill",
            "TurretKilled",
            "InhibKilled",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(
                classify(&json!({"EventName":event,"KillerName":"me"}), &ids),
                Some(11 + i)
            );
            assert_eq!(
                classify(&json!({"EventName":event,"KillerName":"other"}), &ids),
                None
            );
        }
        assert_eq!(
            classify(&json!({"EventName":"FirstBlood","Recipient":"Me"}), &ids),
            Some(9)
        );
        let mut history = vec![json!({"EventName":"ChampionKill","KillerName":"enemy"}); 3];
        let v = json!({"allPlayers":[{"riotId":"enemy#1","summonerName":"enemy"}]});
        assert!(shutdown(&history, &json!("Enemy#1"), &v));
        let mut ambiguous = v.clone();
        ambiguous["allPlayers"]
            .as_array_mut()
            .unwrap()
            .push(json!({"riotId":"enemy#2","summonerName":"enemy"}));
        assert!(!shutdown(&history, &json!("Enemy#1"), &ambiguous));
        history.push(json!({"EventName":"ChampionKill","VictimName":"enemy"}));
        assert!(!shutdown(&history, &json!("enemy#1"), &v));
    }

    #[test]
    fn shutdown_marker_preserves_kill_capture() {
        let mut tracker = Tracker::default();
        let now = Instant::now();
        let mut s = Settings::default();
        s.rules.get_mut("Shutdown").unwrap().enabled = false;
        tracker.trigger(&s, "Jinx", 10, now, now);
        assert_eq!(tracker.pending[0].kind, 0);
        assert_eq!(tracker.recent.last().unwrap().1, 10);
    }
    #[test]
    fn merge_and_deduplicate() {
        let v = json!({"activePlayer":{"riotId":"me#1"},"allPlayers":[{"riotId":"me#1","summonerName":"me","championName":"Jinx"}],"gameData":{"gameTime":40},"events":{"Events":[
 {"EventID":0,"EventTime":2,"EventName":"ChampionKill","VictimName":"me"},
 {"EventID":1,"EventTime":39,"EventName":"ChampionKill","KillerName":"me"},
 {"EventID":2,"EventTime":40,"EventName":"Multikill","KillerName":"Me","KillStreak":2}]}});
        let mut tracker = Tracker::default();
        for _ in 0..2 {
            tracker
                .update(&v, &Settings::default(), Instant::now(), || None)
                .unwrap();
        }
        let mut quiet = Tracker::default();
        let settings = Settings {
            engine: crate::config::Engine::Lightweight,
            full_match: true,
            match_clips: false,
            ..Default::default()
        };
        assert!(
            quiet
                .update(&v, &settings, Instant::now(), || None)
                .is_some()
        );
        assert!(quiet.pending.is_empty());
        assert_eq!(tracker.pending.len(), 1);
        assert_eq!(tracker.pending[0].length, 40);
        let job = tracker.take_job(0);
        assert_eq!(job.events.len(), 2);
        assert_eq!(job.events[0], (job.at - Duration::from_secs(1), 0));
        assert_eq!(job.events[1], (job.at, 1));
        assert!(job.title.ends_with("Double kill"));
    }
    #[test]
    fn multikill_never_discards_uncovered_footage() {
        let mut t = Tracker::default();
        let start = Instant::now();
        for (kind, offset, length) in [(0, 0, 30), (1, 7, 20)] {
            let mut j = Job::test(Some("game".into()), "");
            j.kind = kind;
            j.length = length;
            j.at = start + Duration::from_secs(offset);
            j.due = j.at + Duration::from_secs(10);
            t.enqueue(j, 30);
        }
        assert_eq!(t.pending.len(), 2);
        let mut last = t.pending.pop().unwrap();
        last.kind = 2;
        t.enqueue(last, 37);
        assert_eq!(t.pending.len(), 1);
        assert_eq!((t.pending[0].kind, t.pending[0].length), (2, 37));
    }

    #[test]
    fn local_fights_use_distinct_victims_and_stable_marker_ids() {
        assert_eq!(marker_label(16), Some("Augment selection"));
        assert_eq!(marker_label(29), Some("TFT match end"));
        assert_eq!(marker_label(marker_id(FIGHT)), Some("Fight"));
        assert_eq!(marker_label(usize::MAX), None);
        let mut s = Settings::default();
        for (label, r) in &mut s.rules {
            r.enabled = label == "Fight";
        }
        let mut t = Tracker::default();
        let mut v = json!({"activePlayer":{"riotId":"me"},"allPlayers":[{"riotId":"me","championName":"Jinx"}],"gameData":{"gameTime":40},"events":{"Events":[]}});
        for (i, (time, victim, assister)) in [
            (40, "a", "me"),
            (41, "a", "me"),
            (42, "b", "other"),
            (55, "c", "me"),
            (62, "d", "me"),
        ]
        .into_iter()
        .enumerate()
        {
            v["gameData"]["gameTime"] = json!(time);
            v["events"]["Events"].as_array_mut().unwrap().push(json!({"EventID":i,"EventName":"ChampionKill","EventTime":time,"VictimName":victim,"Assisters":[assister]}));
            t.update(&v, &s, Instant::now(), || None).unwrap();
            assert_eq!(t.pending.len(), usize::from(i == 4));
        }
        assert!(t.pending[0].title.ends_with("Fight"));
    }

    #[test]
    fn dynamic_length_tracks_unclipped_assists_and_stops_at_a_gap() {
        let mut t = Tracker::default();
        let mut s = Settings {
            dynamic_clips: true,
            ..Default::default()
        };
        let now = Instant::now();
        for seconds in [34, 16, 8] {
            t.trigger(&s, "Jinx", 6, now - Duration::from_secs(seconds), now);
        }
        t.trigger(&s, "Jinx", 0, now, now);
        assert_eq!(t.pending.len(), 1);
        assert_eq!(t.pending[0].length, 46);
        let r = s.rules.get_mut("Kill").unwrap();
        r.before = 75;
        r.after = 15;
        assert_eq!(t.combat_window(r, now, now), (90, 15));
        r.before = 1;
        r.after = 0;
        assert_eq!(t.combat_window(r, now, now), (22, 5));
    }
    #[test]
    fn allied_captures_require_an_unambiguous_teammate() {
        let mut v = json!({"activePlayer":{"riotId":"me"},"allPlayers":[{"riotId":"me","championName":"Jinx","team":"ORDER"},{"riotId":"ally","team":"ORDER"},{"riotId":"enemy","team":"CHAOS"}],"gameData":{"gameTime":40},"events":{"Events":[{"EventID":1,"EventName":"DragonKill","EventTime":40,"KillerName":"ally","Stolen":true}]}});
        let mut s = Settings::default();
        s.rules.get_mut("Dragon kill").unwrap().enabled = true;
        let check = |v: &Value, s: &Settings| {
            let mut t = Tracker::default();
            t.update(v, s, Instant::now(), || None).unwrap();
            t.pending.into_iter().map(|j| j.kind).collect::<Vec<_>>()
        };
        assert!(check(&v, &s).is_empty());
        s.allied_objectives = true;
        assert_eq!(check(&v, &s), [11]);
        v["events"]["Events"][0]["KillerName"] = json!("enemy");
        assert!(check(&v, &s).is_empty());
        v["allPlayers"][1]["summonerName"] = json!("enemy");
        assert!(check(&v, &s).is_empty());
    }
    #[test]
    fn comeback_counts_history_and_batched_assists() {
        let mut t = Tracker::default();
        let mut s = Settings::default();
        for (label, r) in &mut s.rules {
            r.enabled = label == "Comeback";
        }
        let mut events: Vec<_> = (0..5).map(|i| json!({"EventID":i,"EventTime":i,"EventName":"ChampionKill","KillerName":"enemy"})).collect();
        events.push(json!({"EventID":5,"EventTime":39,"EventName":"ChampionKill","KillerName":"me","VictimName":"a"}));
        events.push(json!({"EventID":6,"EventTime":40,"EventName":"ChampionKill","KillerName":"ally","Assisters":["me"],"VictimName":"b"}));
        let v = json!({"activePlayer":{"riotId":"me"},"allPlayers":[{"riotId":"me","championName":"Jinx","team":"ORDER"},{"riotId":"ally","team":"ORDER"},{"riotId":"enemy","team":"CHAOS"}],"gameData":{"gameTime":40},"events":{"Events":events}});
        for _ in 0..2 {
            t.update(&v, &s, Instant::now(), || None).unwrap();
        }
        assert_eq!(t.pending.len(), 1);
        assert_eq!(t.pending[0].kind, COMEBACK);
        assert_eq!(marker_label(marker_id(COMEBACK)), Some("Comeback"));
        assert!(!t.comeback(50., 4));
        assert!(!t.comeback(51., 5));
        assert!(!t.comeback(72., 4));
        assert!(!t.comeback(73., 5));
        assert!(!t.comeback(74., 5));
    }

    #[test]
    fn close_escape_marks_only_confirmed_survival() {
        let mut t = Tracker::default();
        let mut s = Settings::default();
        s.rules.get_mut("Close escape").unwrap().enabled = true;
        let mut v = json!({"activePlayer":{"riotId":"me","championStats":{"maxHealth":1000}},"allPlayers":[{"riotId":"me","championName":"Jinx","isDead":false}],"gameData":{},"events":{"Events":[]}});
        for (time, hp) in [
            (10, 300),
            (11, 150),
            (12, 80),
            (14, 60),
            (16, 65),
            (18, 70),
            (19, 75),
            (21, 80),
        ] {
            v["gameData"]["gameTime"] = json!(time);
            v["activePlayer"]["championStats"]["currentHealth"] = json!(hp);
            t.update(&v, &s, Instant::now(), || None).unwrap();
            assert_eq!(t.pending.len(), usize::from(time >= 19));
        }
        assert_eq!(t.pending[0].kind, ESCAPE);
        assert_eq!(marker_label(marker_id(ESCAPE)), Some("Close escape"));
    }

    #[test]
    fn queue_lookup_is_opt_in_and_once_per_match() {
        let v = json!({"activePlayer":{"riotId":"a"},"allPlayers":[{"riotId":"a","championName":"MonkeyKing"}],"gameData":{"gameTime":40,"gameMode":"CLASSIC"},"events":{"Events":[]}});
        let mut tracker = Tracker::default();
        let mut s = Settings::default();
        tracker
            .update(&v, &s, Instant::now(), || panic!("unauthorized lookup"))
            .unwrap();
        assert!(tracker.folder.ends_with("Wukong - CLASSIC"));
        s.exact_queue = true;
        tracker = Tracker::default();
        tracker
            .update(&v, &s, Instant::now(), || Some(440))
            .unwrap();
        tracker
            .update(&v, &s, Instant::now(), || panic!("duplicate lookup"))
            .unwrap();
        assert!(tracker.folder.ends_with("Wukong - Q440"));
    }
    #[test]
    fn manual_test_uses_live_metadata_without_events() {
        let mut v = json!({"activePlayer":{"riotId":"a"},"allPlayers":[{"riotId":"a","championName":"Jinx"}],"gameData":{"gameTime":40,"gameMode":"CLASSIC"}});
        let mut s = Settings::default();
        let folder = test_folder(&v, &s, || panic!("unauthorized lookup")).unwrap();
        assert!(folder.ends_with("Jinx - CLASSIC"));
        s.exact_queue = true;
        let folder = test_folder(&v, &s, || Some(420)).unwrap();
        for source in ["OBS", "Game capture"] {
            let job = Job::test(Some(folder.clone()), source);
            let d = crate::catalog::Details::parse(&job.folder.replace('/', "-"), &job.title);
            assert_eq!(d.queue, "Ranked Solo/Duo");
            assert_eq!(d.match_name, "Jinx");
            assert_eq!(d.headline, format!("Test - {source}"));
        }
        v["gameData"]["queueId"] = json!("450");
        assert!(
            test_folder(&v, &s, || panic!("unnecessary lookup"))
                .unwrap()
                .ends_with("Jinx - Q450")
        );
        v["gameData"]["gameTime"] = json!(-1);
        assert!(test_folder(&v, &s, || panic!()).is_none());
    }
    #[test]
    fn ambiguous_names_and_steals() {
        let v = json!({"activePlayer":{"riotId":"me#1"},"allPlayers":[{"riotId":"me#1","summonerName":"me","championName":"Jinx"},{"riotId":"me#2","summonerName":"me"}]});
        let (_, ids) = player(&v).unwrap();
        assert!(!ids.contains("me"));
        let mut e = json!({"KillerName":"me#1","EventName":"BaronKill"});
        assert_eq!(classify(&e, &ids), Some(12));
        e["Stolen"] = json!(true);
        assert_eq!(classify(&e, &ids), Some(8));
    }
}
