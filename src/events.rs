use crate::config::Settings;
use jiff::Zoned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    time::{Duration, Instant},
};

pub const EVENTS: [&str; 9] = [
    "Kill",
    "Double kill",
    "Triple kill",
    "Quadra kill",
    "Pentakill",
    "Death",
    "Assist",
    "Dragon steal",
    "Baron steal",
];
#[derive(Clone, Serialize, Deserialize)]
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
        ])
        .map(|(name, (before, after))| {
            (
                name.into(),
                Rule {
                    enabled: name != "Assist",
                    before,
                    after,
                },
            )
        })
        .collect()
}

fn name(v: &Value) -> String {
    v.as_str().unwrap_or_default().trim().to_lowercase()
}
fn aliases(v: &Value) -> HashSet<String> {
    ["riotId", "summonerName", "riotIdGameName"]
        .map(|k| name(&v[k]))
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect()
}
fn player(v: &Value) -> Option<(String, HashSet<String>)> {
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
        kind if mine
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
        _ => None,
    }
}

pub struct Job {
    pub folder: String,
    pub title: String,
    pub length: u64,
    pub due: Instant,
    at: Instant,
    kind: usize,
}
impl Job {
    pub fn test(folder: Option<String>, source: &str) -> Self {
        let now = Zoned::now();
        Self {
            folder: folder.unwrap_or_else(|| now.strftime("%Y/%m/%d").to_string()),
            title: format!("{} - Test - {source}", now.strftime("%H-%M-%S")),
            length: 8,
            due: Instant::now() + Duration::from_secs(8),
            at: Instant::now(),
            kind: 9,
        }
    }
}
#[derive(Default)]
pub struct Tracker {
    pub markers: Vec<(Instant, usize)>,
    last: Option<u64>,
    game: f64,
    folder: String,
    pub pending: Vec<Job>,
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

impl Tracker {
    pub fn folder(&self) -> &str {
        &self.folder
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
        for e in events {
            let Some(id) = e["EventID"].as_u64() else {
                continue;
            };
            if self.last.is_some_and(|last| id <= last) {
                continue;
            }
            self.last = Some(id);
            let Some(kind) = classify(e, &ids) else {
                continue;
            };
            if s.record_match() && self.markers.len() < 2048 {
                let delay = e["EventTime"]
                    .as_f64()
                    .map_or(0., |t| (game - t).clamp(0., 86400.));
                if let Some(at) = now.checked_sub(Duration::from_secs_f64(delay)) {
                    self.markers.push((at, kind));
                }
            }
            let label = EVENTS[kind];
            let rule = &s.rules[label];
            if !rule.enabled || (s.record_match() && !s.match_clips) {
                continue;
            }
            if (1..=4).contains(&kind) {
                let mut remaining = kind + 1;
                for i in (0..self.pending.len()).rev() {
                    let j = &self.pending[i];
                    if remaining > 0 && j.kind <= 4 && now.duration_since(j.at).as_secs() <= 30 {
                        remaining = remaining.saturating_sub(j.kind + 1);
                        self.pending.remove(i);
                    }
                }
            }
            if self.pending.len() < 64 {
                self.pending.push(Job {
                    folder: self.folder.clone(),
                    title: format!("{} - {champ} - {label}", stamp.strftime("%H-%M-%S")),
                    length: rule.before + rule.after,
                    due: now + Duration::from_secs(rule.after),
                    at: now,
                    kind,
                });
            }
        }
        Some(champ)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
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
            engine: crate::config::Engine::Nvidia,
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
        assert!(tracker.pending[0].title.ends_with("Double kill"));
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
        assert_eq!(classify(&e, &ids), None);
        e["Stolen"] = json!(true);
        assert_eq!(classify(&e, &ids), Some(8));
    }
}
