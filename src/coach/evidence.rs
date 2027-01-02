use super::*;
use crate::{catalog, events};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;

pub const ROLES: [&str; 5] = ["Top", "Jungle", "Middle", "Bottom", "Support"];
pub fn role(p: &Value) -> Option<&'static str> {
    let i = ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"]
        .iter()
        .position(|r| p["position"] == *r)?;
    Some(ROLES[i])
}

pub fn patch(version: &str) -> Option<String> {
    let mut parts = version.split('.');
    let season = parts.next()?.parse::<u8>().ok()?;
    let number = parts.next()?.parse::<u8>().ok()?;
    ((14..=19).contains(&season) && (1..=26).contains(&number))
        .then(|| format!("{season}.{number}"))
}

pub fn public_patch(p: &str) -> Option<String> {
    let (year, minor) = p.split_once('.')?;
    match year.parse::<u8>().ok()? {
        14 => Some(p.to_owned()),
        15 if minor.parse::<u8>().ok()? < 5 => None,
        n @ 15..=19 => Some(format!("{}.{minor}", n + 10)),
        _ => None,
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Identity {
    pub game: u64,
    pub account: String,
    pub champ: String,
    pub queue: Option<u64>,
    pub patch: Option<String>,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Sample {
    pub t: u32,
    pub cs: Option<u16>,
    pub level: Option<u16>,
    pub ward: Option<f64>,
    pub gold: Option<u16>,
    pub hp: Option<u16>,
    pub dead: Option<bool>,
    pub ranks: [Option<u16>; 4],
    #[serde(default)]
    pub team_levels: Option<u16>,
    pub opponents: Vec<(String, String, u16)>,
    pub items: Option<Vec<String>>,
    pub video: Option<(String, f64)>,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Event {
    pub t: u32,
    pub kind: String,
    pub allied: Option<bool>,
    pub involved: bool,
    pub credit_known: bool,
    pub death: bool,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Match {
    pub id: Identity,
    pub role: String,
    pub rune: Option<String>,
    pub samples: Vec<Sample>,
    pub events: Vec<Event>,
    pub end: u32,
    pub date: String,
    pub gaps: usize,
}
#[derive(Default)]
pub struct Collector {
    pending: Option<Match>,
    last_event: Option<u64>,
    roster: String,
}
fn stat(x: &Value) -> Option<u16> {
    x.as_f64()
        .filter(|n| (0.0..65536.).contains(n))
        .map(|n| n as u16)
}
fn label(x: &Value) -> Option<String> {
    let s = x.as_str()?.trim();
    (!s.is_empty()
        && s.len() <= 80
        && s.chars()
            .all(|c| c.is_alphanumeric() || " ':-.,&()+%".contains(c)))
    .then(|| s.to_owned())
}
fn event(e: &Value, v: &Value, ids: &HashSet<String>, team: &str) -> Option<Event> {
    let kind = e["EventName"].as_str()?;
    if !matches!(
        kind,
        "ChampionKill"
            | "DragonKill"
            | "BaronKill"
            | "HeraldKill"
            | "TurretKilled"
            | "InhibKilled"
            | "AtakhanKill"
            | "HordeKill"
    ) {
        return None;
    }
    let killer = events::name(&e["KillerName"]);
    let allied = events::unique_player(v, &HashSet::from([killer.clone()]))
        .and_then(|p| p["team"].as_str())
        .filter(|s| matches!(*s, "ORDER" | "CHAOS"))
        .map(|s| s == team);
    let involved = ids.contains(&killer)
        || e["Assisters"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| ids.contains(&events::name(x))));
    // A missing assist list or ambiguous shortened name cannot establish
    // that the player had no involvement.
    let credit_known = involved
        || e["Assisters"].as_array().is_some_and(|a| {
            a.len() <= 9
                && a.iter()
                    .all(|x| events::unique_player(v, &HashSet::from([events::name(x)])).is_some())
        });
    Some(Event {
        credit_known,
        t: e["EventTime"].as_f64()? as u32,
        kind: kind.into(),
        allied,
        involved,
        death: kind == "ChampionKill" && ids.contains(&events::name(&e["VictimName"])),
    })
}
fn sample(v: &Value, me: &Value, t: u32, video: Option<(String, f64)>) -> Sample {
    let a = &v["activePlayer"];
    let allies: Vec<_> = v["allPlayers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["team"] == me["team"])
        .filter_map(|p| stat(&p["level"]).filter(|n| (1..=30).contains(n)))
        .collect();
    let opponents = v["allPlayers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| {
            p["team"] != me["team"] && matches!(p["team"].as_str(), Some("ORDER" | "CHAOS"))
        })
        .filter_map(|p| {
            let c = ["rawChampionName", "championName"]
                .into_iter()
                .find_map(|key| catalog::champion(p[key].as_str()?))?;
            Some((
                role(p).unwrap_or("Unknown").into(),
                c.name.clone(),
                stat(&p["level"]).filter(|n| (1..=30).contains(n))?,
            ))
        })
        .collect();
    Sample {
        t,
        cs: stat(&me["scores"]["creepScore"]),
        ward: me["scores"]["wardScore"]
            .as_f64()
            .filter(|x| (0.0..=10000.).contains(x)),
        level: stat(&me["level"]),
        dead: me["isDead"].as_bool(),
        gold: stat(&a["currentGold"]),
        hp: stat(&a["championStats"]["currentHealth"]),
        ranks: ["Q", "W", "E", "R"].map(|k| stat(&a["abilities"][k]["abilityLevel"])),
        team_levels: (allies.len() == 5).then(|| allies.iter().sum()),
        opponents,
        items: me["items"]
            .as_array()
            .filter(|x| x.len() <= 10)
            .and_then(|x| x.iter().map(|i| label(&i["displayName"])).collect()),
        video,
    }
}

impl Collector {
    pub fn uses(&self, key: &str) -> bool {
        self.pending.as_ref().is_some_and(|m| m.uses(key))
    }
    pub fn restart(&self, v: &Value) -> bool {
        self.pending
            .as_ref()
            .and_then(|m| m.samples.last())
            .is_some_and(|s| {
                v["gameData"]["gameTime"]
                    .as_f64()
                    .is_some_and(|t| t < f64::from(s.t))
            })
    }

    pub fn current(&self) -> Option<&Identity> {
        self.pending.as_ref().map(|m| &m.id)
    }
    // GameEnd is accepted only in a continuous, identified gameflow session.
    // A final snapshot alone cannot unlock a report after a restart.
    pub fn observe(
        &mut self,
        v: &Value,
        game: u64,
        queue: Option<u64>,
        version: Option<String>,
        video: Option<(String, f64)>,
    ) -> Option<Match> {
        let d = &v["gameData"];
        if game == 0
            || v["allPlayers"].as_array()?.len() > 10
            || d["gameMode"] != "CLASSIC"
            || d["mapNumber"] != 11
        {
            return None;
        }
        let t = d["gameTime"]
            .as_f64()
            .filter(|t| (0.0..=14400.0).contains(t))? as u32;
        let (champ, ids) = events::player(v)?;
        catalog::champion(&champ)?;
        let me = events::unique_player(v, &ids)?;
        let team = me["team"].as_str()?;
        if !matches!(team, "ORDER" | "CHAOS") {
            return None;
        }
        let riot = events::name(&me["riotId"]);
        if !riot.contains('#') || !ids.contains(&riot) {
            return None;
        }
        let account = format!("{:x}", Sha256::digest(riot.as_bytes()));
        let mut roster: Vec<_> = v["allPlayers"]
            .as_array()?
            .iter()
            .map(|p| (&p["team"], &p["championName"], &p["riotId"]))
            .map(|(a, b, c)| format!("{a}/{b}/{c}"))
            .collect();
        roster.sort();
        let roster = format!("{:x}", Sha256::digest(roster.join("\n")));
        let id = Identity {
            game,
            account,
            champ,
            queue,
            patch: version,
        };
        let list = v["events"]["Events"].as_array()?;
        let mut ends = list.iter().filter(|e| e["EventName"] == "GameEnd");
        let end = ends.next();
        if ends.next().is_some()
            || end.is_some_and(|e| {
                e["EventID"]
                    .as_u64()
                    .is_none_or(|n| self.last_event.is_some_and(|last| n <= last))
            })
        {
            return None;
        }
        if self.current() != Some(&id)
            || self.roster != roster
            || self
                .pending
                .as_ref()
                .and_then(|m| m.samples.last())
                .is_some_and(|s| s.t > t)
        {
            *self = Self::default();
            if end.is_some() {
                return None;
            }
            self.roster = roster;
            self.pending = Some(Match {
                id,
                role: role(me).unwrap_or("Unknown").into(),
                rune: label(&me["runes"]["keystone"]["displayName"]),
                samples: vec![],
                events: vec![],
                end: 0,
                date: String::new(),
                gaps: 0,
            });
        }
        let m = self.pending.as_mut()?;
        if m.role == "Unknown"
            && let Some(r) = role(me)
        {
            m.role = r.into()
        }
        for e in list.iter().filter(|e| e["EventID"].as_u64().is_some()) {
            let n = e["EventID"].as_u64()?;
            if self.last_event.is_some_and(|last| n <= last) {
                continue;
            }
            if !(0.0..=f64::from(t + 2)).contains(&e["EventTime"].as_f64()?) {
                return None;
            }
            if m.events.len() < 2048
                && let Some(event) = event(e, v, &ids, team)
            {
                m.events.push(event)
            }
            self.last_event = Some(n);
        }
        let prev = m.samples.last();
        if prev.is_none_or(|s| s.t + 2 <= t || s.t < t && s.dead != me["isDead"].as_bool())
            && m.samples.len() < 4800
        {
            if prev.map_or(t, |s| t - s.t) > 5 {
                m.gaps += 1;
            }
            m.samples.push(sample(v, me, t, video));
        }
        let end = end?;
        let at = end["EventTime"].as_f64()? as u32;
        if !matches!(end["Result"].as_str(), Some("Win" | "Lose"))
            || at < 300
            || at.abs_diff(t) > 5
            || end["EventID"].as_u64() != self.last_event
            || list.last() != Some(end)
            || m.samples.len() < 2
        {
            return None;
        }
        m.end = at;
        if !m.valid() {
            return None;
        }
        m.date = jiff::Zoned::now().strftime("%Y-%m-%d %H:%M").to_string();
        self.pending.take()
    }
}

impl Match {
    pub fn valid(&self) -> bool {
        (300..=14402).contains(&self.end)
            && self.id.game != 0
            && self.id.account.len() == 64
            && self.id.account.bytes().all(|b| b.is_ascii_hexdigit())
            && catalog::champion(&self.id.champ).is_some_and(|c| c.name == self.id.champ)
            && self
                .id
                .patch
                .as_ref()
                .is_none_or(|p| patch(p).as_ref() == Some(p))
            && (self.role == "Unknown" || ROLES.contains(&self.role.as_str()))
            && self.events.len() <= 2048
            && self.events.iter().all(|e| {
                e.t <= self.end + 7
                    && matches!(
                        e.kind.as_str(),
                        "ChampionKill"
                            | "DragonKill"
                            | "BaronKill"
                            | "HeraldKill"
                            | "TurretKilled"
                            | "InhibKilled"
                            | "AtakhanKill"
                            | "HordeKill"
                    )
            })
            && (2..=4800).contains(&self.samples.len())
            && self.samples.windows(2).all(|w| w[0].t < w[1].t)
            && self.samples.iter().all(|s| {
                s.t <= self.end + 5
                    && s.opponents.len() <= 9
                    && s.opponents.iter().all(|(_, name, level)| {
                        *level <= 30 && catalog::champion(name).is_some_and(|c| c.name == *name)
                    })
                    && s.video
                        .as_ref()
                        .is_none_or(|(_, t)| (0.0..=86400.).contains(t))
                    && s.ward.is_none_or(|x| (0.0..=10000.).contains(&x))
            })
    }
    pub fn uses(&self, key: &str) -> bool {
        self.samples
            .iter()
            .any(|s| s.video.as_ref().is_some_and(|v| v.0 == key))
    }
    pub fn comparable(&self, other: &Self) -> bool {
        let a = &self.id;
        let b = &other.id;
        a.account == b.account
            && a.champ == b.champ
            && self.role == other.role
            && ROLES.contains(&self.role.as_str())
            && a.queue.is_some()
            && a.queue == b.queue
            && a.patch.is_some()
            && a.patch == b.patch
    }
    pub fn seek(&self, at: u32) -> Option<(&str, f64)> {
        let target = at.checked_sub(15)?;
        let from = self
            .samples
            .partition_point(|s| s.t <= target)
            .checked_sub(1)?;
        let to = self.samples.partition_point(|s| s.t < at);
        let span = self.samples.get(from..=to)?;
        let first = span.first()?;
        let (key, start) = first.video.as_ref()?;
        for pair in span.windows(2) {
            let (k, offset) = pair[1].video.as_ref()?;
            if key != k
                || pair[1].t - pair[0].t > 4
                || (offset - start - f64::from(pair[1].t - first.t)).abs() > 1.5
            {
                return None;
            }
        }
        Some((key, start + f64::from(target - first.t)))
    }
}
