//! Private, opt-in account history. Never include this in overlay or media data.
use crate::config;
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{io::Read, sync::Arc, time::Instant};

pub const SIDE: usize = 48;
const FILE: &str = "riot-accounts.json";
const MAX: usize = 16;
pub type Key = [u8; 32];

const VALID_DAYS: std::ops::RangeInclusive<i32> = 0..=1_000_000;

pub fn today() -> Option<i32> {
    let now = jiff::Zoned::try_from(std::time::SystemTime::now()).ok()?;
    history_day(now.date())
}

fn history_day(date: jiff::civil::Date) -> Option<i32> {
    let day = date.since(jiff::civil::date(1970, 1, 1)).ok()?.get_days();
    VALID_DAYS.contains(&day).then_some(day)
}

pub fn date(day: i32) -> jiff::civil::Date {
    jiff::civil::date(1970, 1, 1)
        .checked_add(jiff::Span::new().days(day))
        .unwrap()
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Score {
    pub(super) index: u8,
    pub(super) lp: u16,
}
impl Score {
    pub fn total(self) -> i64 {
        self.index.min(28) as i64 * 100 + self.lp as i64
    }
    pub fn label(self) -> String {
        let i = self.index as usize;
        if i < 28 {
            format!(
                "{} {}  {} LP",
                super::TIERS[i / 4],
                super::DIVS[i % 4],
                self.lp
            )
        } else {
            format!("{}  {} LP", super::TIERS[i - 21], self.lp)
        }
    }
    fn valid(self) -> bool {
        self.index <= 30 && self.lp <= 10000
    }
}
#[derive(Clone, PartialEq)]
pub struct Observation {
    pub key: Key,
    pub name: String,
    icon: Option<u32>,
    scores: [Option<Score>; 2],
}
fn valid_name(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 128 && !s.chars().any(char::is_control)
}
impl Observation {
    pub(super) fn new(
        id: &str,
        data: &serde_json::Value,
        scores: [Option<Score>; 2],
    ) -> Option<Self> {
        let field = |key: &str| data[key].as_str().filter(|s| valid_name(s));
        let mut name = field("gameName")
            .or_else(|| field("displayName"))?
            .trim()
            .to_owned();
        if name == id {
            return None;
        }
        if let Some(tag) = field("tagLine")
            && !name.contains('#')
        {
            name.push('#');
            name.push_str(tag.trim());
        }
        valid_name(&name).then(|| Self {
            key: Sha256::digest(id.as_bytes()).into(),
            name,
            icon: data["profileIconId"]
                .as_u64()
                .and_then(|v| v.try_into().ok()),
            scores,
        })
    }
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Day {
    pub day: i32,
    pub first: Score,
    pub last: Score,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub key: Key,
    pub name: String,
    pub seen: i32,
    icon: Option<(u32, String)>,
    pub queues: [Vec<Day>; 2],
}
impl Account {
    pub fn pixels(&self) -> Option<Vec<u8>> {
        STANDARD
            .decode(&self.icon.as_ref()?.1)
            .ok()
            .filter(|v| v.len() == SIDE * SIDE * 4)
    }
    fn update(&mut self, obs: &Observation, day: i32) {
        self.name.clone_from(&obs.name);
        self.seen = day;
        for (days, score) in self.queues.iter_mut().zip(obs.scores) {
            let Some(score) = score else { continue };
            match days.binary_search_by_key(&day, |d| d.day) {
                Ok(i) => days[i].last = score,
                Err(i) => days.insert(
                    i,
                    Day {
                        day,
                        first: score,
                        last: score,
                    },
                ),
            }
            if days.len() > 30 {
                days.remove(0);
            }
        }
    }
}

fn read(file: impl Read) -> Result<Vec<Account>> {
    let mut bytes = Vec::new();
    file.take(512 * 1024 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 512 * 1024);
    let records: Vec<Account> = serde_json::from_slice(&bytes)?;
    ensure!(records.len() <= MAX);
    for (i, a) in records.iter().enumerate() {
        ensure!(!records[..i].iter().any(|other| other.key == a.key));
        ensure!(valid_name(&a.name) && VALID_DAYS.contains(&a.seen));
        ensure!(a.icon.is_none() || a.pixels().is_some());
        for days in &a.queues {
            ensure!(days.len() <= 30 && days.windows(2).all(|w| w[0].day < w[1].day));
            ensure!(
                days.iter()
                    .all(|d| VALID_DAYS.contains(&d.day) && d.first.valid() && d.last.valid())
            );
        }
    }
    Ok(records)
}

pub enum Action {
    Remember(Key),
    Remove(Key),
}
#[derive(Clone, Default)]
pub struct Snapshot {
    pub saved: Arc<[Account]>,
    pub current: Option<(Key, String)>,
    pub error: Option<&'static str>,
}

#[derive(Default)]
pub struct History {
    view: Snapshot,
    previous: Option<(Option<i32>, Observation)>,
    retry: Option<Instant>,
    unavailable: bool,
}
impl History {
    pub fn load() -> Self {
        let mut history = Self::default();
        match std::fs::File::open(config::data().join(FILE)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            result => match result.map_err(anyhow::Error::from).and_then(read) {
                Ok(accounts) => history.view.saved = accounts.into(),
                Err(_) => {
                    history.unavailable = true;
                    history.view.error =
                        Some("Cannot read riot-accounts.json. The file was left unchanged.");
                }
            },
        }
        history
    }
    pub fn snapshot(&self) -> Snapshot {
        self.view.clone()
    }

    pub fn poll(
        &mut self,
        obs: Option<&Observation>,
        action: Option<Action>,
        icon: impl FnOnce(u32) -> Option<Vec<u8>>,
    ) -> bool {
        self.apply(obs, action, today(), icon, |records| {
            config::write(FILE, &serde_json::to_vec(records)?)
        })
    }

    fn apply(
        &mut self,
        obs: Option<&Observation>,
        action: Option<Action>,
        day: Option<i32>,
        icon: impl FnOnce(u32) -> Option<Vec<u8>>,
        save: impl FnOnce(&[Account]) -> Result<()>,
    ) -> bool {
        if self.unavailable {
            return false;
        }
        let unchanged = match (&self.previous, obs) {
            (Some((when, last)), Some(now)) => *when == day && last == now,
            (None, None) => true,
            _ => false,
        };
        if action.is_none() && unchanged && self.retry.is_none_or(|t| t > Instant::now()) {
            return false;
        }
        self.retry = None;
        // Removal or a stale request can coincide with a new reading on another account.
        // Let the next regular poll process that reading.
        if action.as_ref().is_none_or(
            |a| matches!(a, Action::Remember(key) if obs.is_some_and(|o| o.key == *key)),
        ) {
            self.previous = obs.map(|o| (day, o.clone()));
        } else {
            self.previous = None;
            self.retry = Some(Instant::now());
        }
        self.view.current = obs.map(|o| (o.key, o.name.clone()));
        self.view.error = None;
        let mut records = self.view.saved.to_vec();
        if let Some(Action::Remove(key)) = action {
            records.retain(|a| a.key != key);
        } else {
            if let Some(Action::Remember(key)) = action
                && obs.is_none_or(|o| o.key != key)
            {
                self.view.error =
                    Some("League account changed. Check the current name and try again.");
                return true;
            }
            let Some(o) = obs else { return true };
            let Some(day) = day else {
                self.view.error = Some("Account history paused. Check the system date.");
                return true;
            };
            let account = if let Some(a) = records.iter_mut().find(|a| a.key == o.key) {
                a
            } else if action.is_some() {
                if records.len() >= MAX {
                    self.view.error =
                        Some("Remove a saved account before adding another (limit 16).");
                    return true;
                }
                records.push(Account {
                    key: o.key,
                    name: o.name.clone(),
                    seen: day,
                    icon: None,
                    queues: Default::default(),
                });
                records.last_mut().unwrap()
            } else {
                return true;
            };
            account.update(o, day);
            if let Some(id) = o.icon
                && account.icon.as_ref().map(|i| i.0) != Some(id)
            {
                if let Some(bytes) = icon(id) {
                    account.icon = Some((id, STANDARD.encode(bytes)));
                } else {
                    self.retry = Some(Instant::now() + std::time::Duration::from_secs(300));
                }
            }
        }
        if records == self.view.saved.as_ref() {
            return true;
        }
        if save(&records).is_ok() {
            self.view.saved = records.into()
        } else {
            self.view.error = Some("Could not save account changes. Previous history is intact.");
            self.retry = Some(Instant::now() + std::time::Duration::from_secs(60));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn sample(id: &str, lp: u16) -> Observation {
        Observation::new(
            id,
            &json!({"gameName":"Example","tagLine":"EUW","profileIconId":7}),
            [Some(Score { index: 15, lp }), None],
        )
        .unwrap()
    }
    fn poll(h: &mut History, o: &Observation, action: Option<Action>, day: i32) {
        h.apply(Some(o), action, Some(day), |_| None, |_| Ok(()));
    }
    #[test]
    fn invalid_clock_preserves_history_and_allows_removal() {
        assert_eq!(history_day(date(-1)), None);
        assert_eq!(history_day(date(0)), Some(0));
        assert_eq!(history_day(date(1_000_000)), Some(1_000_000));
        assert_eq!(history_day(date(1_000_001)), None);
        let mut h = History::default();
        let a = sample("first", 15);
        poll(&mut h, &a, Some(Action::Remember(a.key)), 100);
        let saved = h.view.saved.clone();
        assert!(h.apply(Some(&a), None, None, |_| unreachable!(), |_| unreachable!()));
        assert!(h.view.error.is_some() && saved == h.view.saved);
        assert!(!h.apply(Some(&a), None, None, |_| unreachable!(), |_| unreachable!()));
        poll(&mut h, &a, None, 101);
        assert!(h.view.error.is_none());
        assert_eq!(h.view.saved[0].seen, 101);
        assert!(h.apply(
            None,
            Some(Action::Remove(a.key)),
            None,
            |_| unreachable!(),
            |_| Ok(())
        ));
        assert!(h.view.saved.is_empty());
    }

    #[test]
    fn remember_requires_matching_account_and_removal_survives_reconnect() {
        let mut h = History::default();
        let a = sample("first", 15);
        let b = sample("second", 12);
        poll(&mut h, &a, None, 100);
        poll(&mut h, &b, Some(Action::Remember(a.key)), 100);
        assert!(h.view.saved.is_empty() && h.view.error.is_some());
        poll(&mut h, &a, Some(Action::Remember(a.key)), 100);
        poll(&mut h, &b, Some(Action::Remember(b.key)), 100);
        assert_eq!(h.view.saved.len(), 2);
        h.apply(
            None,
            Some(Action::Remove(a.key)),
            Some(101),
            |_| unreachable!(),
            |_| Ok(()),
        );
        poll(&mut h, &a, None, 102);
        assert_eq!(h.view.saved.len(), 1);
        assert_eq!(h.view.saved[0].key, b.key);
    }

    #[test]
    fn removal_does_not_suppress_another_accounts_new_reading() {
        let mut h = History::default();
        let a = sample("first", 15);
        let mut b = sample("second", 12);
        b.icon = None;
        poll(&mut h, &a, Some(Action::Remember(a.key)), 100);
        poll(&mut h, &b, Some(Action::Remember(b.key)), 100);
        poll(&mut h, &b, Some(Action::Remove(a.key)), 101);
        poll(&mut h, &b, None, 101);
        assert_eq!(h.view.saved[0].seen, 101);
    }

    #[test]
    fn rename_preserves_daily_history_icon_and_queue_boundaries() {
        let mut h = History::default();
        let mut a = sample("private-identifier", 90);
        let pixels = vec![5; SIDE * SIDE * 4];
        h.apply(
            Some(&a),
            Some(Action::Remember(a.key)),
            Some(100),
            |_| Some(pixels.clone()),
            |_| Ok(()),
        );
        assert!(!h.apply(
            Some(&a),
            None,
            Some(100),
            |_| unreachable!(),
            |_| unreachable!()
        ));
        a.name = "New name#EUW".into();
        a.icon = Some(8);
        a.scores = [
            Some(Score { index: 16, lp: 10 }),
            Some(Score { index: 29, lp: 240 }),
        ];
        poll(&mut h, &a, None, 100);
        a.scores = [None, None];
        poll(&mut h, &a, None, 101);
        let json = serde_json::to_string(&h.view.saved[..]).unwrap();
        assert!(!json.contains("private-identifier"));
        let saved = read(json.as_bytes()).unwrap();
        assert_eq!(saved.len(), 1);
        let record = &saved[0];
        assert_eq!(record.name, a.name);
        assert_eq!(record.pixels().unwrap(), pixels);
        let solo = &record.queues[0];
        assert_eq!(solo.len(), 1);
        assert_eq!(solo[0].last.total() - solo[0].first.total(), 20);
        assert_eq!(record.queues[1][0].last.label(), "Grandmaster  240 LP");
    }

    #[test]
    fn limits_history_and_rejects_invalid_storage() {
        let mut h = History::default();
        let a = sample("a", 10);
        poll(&mut h, &a, Some(Action::Remember(a.key)), 1);
        for day in 2..=40 {
            poll(&mut h, &a, None, day);
        }
        let mut record = h.view.saved[0].clone();
        assert_eq!(record.queues[0].len(), 30);
        assert_eq!(record.queues[0][0].day, 11);
        record.queues[0][0].last.index = 255;
        assert!(read(serde_json::to_vec(&[record]).unwrap().as_slice()).is_err());
        assert!(read(&b"{"[..]).is_err());
        assert!(read(vec![32; 512 * 1024 + 1].as_slice()).is_err());
    }

    #[test]
    fn failed_removal_preserves_history() {
        let mut h = History::default();
        let a = sample("a", 10);
        poll(&mut h, &a, Some(Action::Remember(a.key)), 1);
        h.apply(
            None,
            Some(Action::Remove(a.key)),
            Some(2),
            |_| None,
            |_| anyhow::bail!("full"),
        );
        assert!(h.view.error.is_some());
        assert_eq!(h.view.saved.len(), 1);
    }
}
