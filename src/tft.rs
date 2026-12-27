//! Local TFT telemetry. Never infer an outcome from League kills or team IDs.
use crate::{config::Settings, events::Job, league, replay::Snapshot};
use reqwest::blocking::Client;
use serde_json::Value;
use std::time::{Duration, Instant};

const FLOW: &str = "/lol-gameflow/v1/session";
const RESULTS: &str = "/lol-end-of-game/v1/tft-eog-stats";

fn session_id(flow: &Value) -> Option<u64> {
    let game = &flow["gameData"];
    if flow["phase"] != "InProgress" || game["queue"]["gameMode"] != "TFT" {
        return None;
    }
    game["gameId"].as_u64().filter(|&id| id != 0)
}

fn placement(stats: &Value, id: u64) -> Option<u64> {
    if id == 0 || stats["gameId"].as_u64() != Some(id) {
        return None;
    }
    stats["localPlayer"]["ffaStanding"]
        .as_u64()
        .filter(|p| (1..=8).contains(p))
}

#[derive(Default)]
pub struct Session {
    next: Option<Instant>,
    id: Option<u64>,
    cursor: u64,
    other_mode: bool,
    native: bool,
    fallback: Option<(&'static str, Instant)>,
    finished: bool,
}

impl Session {
    pub fn other_mode(&self) -> bool {
        self.other_mode
    }

    fn observe(&mut self, clock: f64, data: &Value) -> bool {
        let Some(events) = data["Events"].as_array() else {
            return false;
        };
        for event in events {
            let Some(id) = event["EventID"].as_u64() else {
                continue;
            };
            if id < self.cursor {
                continue;
            }
            self.cursor = id.saturating_add(1);
            if event["EventName"] == "GameEnd"
                && event["EventTime"]
                    .as_f64()
                    .is_some_and(|t| t >= 0. && (-1.0..=5.0).contains(&(clock - t)))
            {
                return true;
            }
        }
        false
    }

    pub fn poll(&mut self, http: &Client, s: &Settings, now: Instant) {
        self.poll_with(
            now,
            || league::game_stats(http).ok(),
            |start| league::game_events(http, start).ok(),
            || league::lcu(http, s, FLOW).ok(),
        );
    }

    fn poll_with(
        &mut self,
        now: Instant,
        stats: impl FnOnce() -> Option<Value>,
        events: impl FnOnce(u64) -> Option<Value>,
        flow: impl FnOnce() -> Option<Value>,
    ) {
        if self.finished || self.native || self.next.is_some_and(|t| now < t) {
            return;
        }
        self.next = Some(now + Duration::from_secs(6));
        if let Some(stats) = stats()
            && let Some(mode) = stats["gameMode"].as_str()
        {
            self.other_mode = mode != "TFT";
            if self.other_mode {
                self.fallback = None;
                self.id = None;
                return;
            }
            if let Some(clock) = stats["gameTime"].as_f64().filter(|t| *t >= 0.)
                && let Some(events) = events(self.cursor)
            {
                self.next = Some(now + Duration::from_secs(2));
                self.native = self.observe(clock, &events);
            }
        }
        if self.id.is_none()
            && !self.native
            && let Some(flow) = flow()
        {
            self.id = session_id(&flow);
            self.other_mode = flow["phase"] == "InProgress"
                && flow["gameData"]["queue"]["gameMode"]
                    .as_str()
                    .is_some_and(|m| m != "TFT");
            if self.other_mode {
                self.fallback = None;
            }
        }
    }

    // Only compete for the same event. Selections have no verified native equivalent.
    pub fn banner(&mut self, event: &'static str, now: Instant) -> bool {
        if self.other_mode || self.finished || self.native {
            return false;
        }
        if matches!(event, "Victory" | "Defeat") {
            self.fallback.get_or_insert((event, now));
            return false;
        }
        true
    }

    pub fn banner_time(&self) -> Option<Instant> {
        self.fallback.map(|(_, at)| at)
    }

    pub fn outcome(&mut self, closing: bool, now: Instant) -> Option<Outcome> {
        if self.finished || self.other_mode {
            return None;
        }
        let outcome = if self.native {
            Outcome::Live
        } else if closing
            || self
                .banner_time()
                .is_some_and(|at| now.duration_since(at) >= Duration::from_secs(5))
        {
            let banner = self.fallback.map(|(name, _)| name);
            match self.id {
                Some(id) => Outcome::Check(id, banner),
                None => Outcome::Banner(banner?),
            }
        } else {
            return None;
        };
        self.finished = true;
        Some(outcome)
    }
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Live,
    Check(u64, Option<&'static str>),
    Banner(&'static str),
}

// Keep one shared replay tail while the desktop client publishes results.
// No encoder, OCR process or sleeping media worker is needed for the wait.
pub struct Pending {
    id: u64,
    fallback: Option<&'static str>,
    job: Job,
    data: Snapshot,
    next: Instant,
    expires: Instant,
}

impl Pending {
    pub fn new(id: u64, fallback: Option<&'static str>, job: Job, data: Snapshot) -> Self {
        let now = Instant::now();
        Self {
            id,
            fallback,
            job,
            data,
            next: now,
            expires: now + Duration::from_secs(20),
        }
    }

    pub fn resolve(
        slot: &mut Option<Self>,
        http: &Client,
        s: &Settings,
        now: Instant,
    ) -> Option<(Job, Snapshot)> {
        Self::resolve_with(slot, now, || league::lcu(http, s, RESULTS).ok())
    }

    fn resolve_with(
        slot: &mut Option<Self>,
        now: Instant,
        read: impl FnOnce() -> Option<Value>,
    ) -> Option<(Job, Snapshot)> {
        let pending = slot.as_mut()?;
        let label = if now >= pending.expires {
            let name = pending.fallback;
            if name.is_none() {
                *slot = None;
            }
            name?.to_owned()
        } else {
            if now < pending.next {
                return None;
            }
            pending.next = now + Duration::from_secs(2);
            let stats = read()?;
            let place = placement(&stats, pending.id)?;
            format!("Place {place}")
        };
        let mut result = slot.take()?;
        result.job.title.push_str(" - ");
        result.job.title.push_str(&label);
        Some((result.job, result.data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn require_active_tft_and_matching_local_placement() {
        let mut flow =
            json!({"phase":"InProgress","gameData":{"queue":{"gameMode":"TFT"},"gameId":42}});
        assert_eq!(session_id(&flow), Some(42));
        flow["gameData"]["queue"]["gameMode"] = json!("CLASSIC");
        assert_eq!(session_id(&flow), None);
        flow["gameData"]["queue"]["gameMode"] = json!("TFT");
        flow["phase"] = json!("EndOfGame");
        assert_eq!(session_id(&flow), None);
        for standing in [0, 9, 255] {
            assert_eq!(
                placement(
                    &json!({"gameId":42,"localPlayer":{"ffaStanding":standing}}),
                    42
                ),
                None
            );
        }
        assert_eq!(
            placement(&json!({"gameId":42,"players":[{"ffaStanding":3}]}), 42),
            None
        );
    }

    #[test]
    fn classic_never_triggers_tft_or_reads_events() {
        let mut session = Session::default();
        let now = Instant::now();
        session.poll_with(
            now,
            || Some(json!({"gameMode":"CLASSIC","gameTime":10})),
            |_| panic!("wrong mode"),
            || panic!("wrong mode"),
        );
        assert!(session.other_mode());
        assert!(!session.banner("Victory", now));
        assert!(!session.banner("Portal selection", now));
        assert_eq!(session.outcome(true, now), None);
        session.poll_with(now, || panic!("no backoff"), |_| None, || None);
    }

    #[test]
    fn missing_live_api_still_allows_matching_results() {
        let mut session = Session::default();
        let now = Instant::now();
        session.poll_with(
            now,
            || None,
            |_| panic!("no clock"),
            || {
                Some(json!({
                    "phase":"InProgress", "gameData":{"queue":{"gameMode":"TFT"},"gameId":42}
                }))
            },
        );
        assert_eq!(session.outcome(true, now), Some(Outcome::Check(42, None)));
    }

    #[test]
    fn live_end_supersedes_banner_once() {
        let mut session = Session::default();
        let now = Instant::now();
        assert!(session.banner("Augment selection", now));
        assert!(!session.banner("Victory", now));
        assert_eq!(session.outcome(false, now), None);
        let end = |id| json!({"Events":[{"EventName":"GameEnd","EventTime":60,"EventID":id}]});
        assert!(!session.observe(100., &end(1)));
        assert!(!session.observe(61., &end(1)));
        session.poll_with(
            now,
            || Some(json!({"gameMode":"TFT","gameTime":61})),
            |cursor| {
                assert_eq!(cursor, 2);
                Some(end(cursor))
            },
            || panic!("already resolved"),
        );
        assert_eq!(session.outcome(false, now), Some(Outcome::Live));
        assert_eq!(session.outcome(true, now), None);
        assert!(!session.banner("Defeat", now));
    }

    #[test]
    fn hold_only_results_for_post_game() {
        let mut session = Session {
            id: Some(42),
            ..Default::default()
        };
        let now = Instant::now();
        assert_eq!(session.outcome(false, now), None);
        assert_eq!(session.outcome(true, now), Some(Outcome::Check(42, None)));
        let mut session = Session {
            id: Some(42),
            ..Default::default()
        };
        assert!(!session.banner("Defeat", now));
        assert_eq!(
            session.outcome(false, now + Duration::from_secs(5)),
            Some(Outcome::Check(42, Some("Defeat")))
        );
        let mut session = Session::default();
        assert!(!session.banner("Victory", now));
        assert_eq!(session.outcome(true, now), Some(Outcome::Banner("Victory")));
    }

    fn pending(fallback: Option<&'static str>) -> Option<Pending> {
        Some(Pending::new(
            42,
            fallback,
            crate::events::Tracker::default().highlight("TFT match end", None),
            Snapshot::default(),
        ))
    }

    #[test]
    fn delayed_matching_result_beats_ocr() {
        let mut slot = pending(Some("Victory"));
        let now = Instant::now();
        let stats = |id| Some(json!({"gameId":id,"localPlayer":{"ffaStanding":7}}));
        assert!(Pending::resolve_with(&mut slot, now, || stats(41)).is_none());
        assert!(Pending::resolve_with(&mut slot, now, || panic!("polled too soon")).is_none());
        let (job, _) =
            Pending::resolve_with(&mut slot, now + Duration::from_secs(3), || stats(42)).unwrap();
        assert!(job.title.ends_with("Place 7"));
        assert!(slot.is_none());
    }

    #[test]
    fn timeout_releases_buffer_and_only_uses_observed_ocr() {
        for fallback in [None, Some("Defeat")] {
            let mut slot = pending(fallback);
            let expired = Instant::now() + Duration::from_secs(21);
            let job = Pending::resolve_with(&mut slot, expired, || panic!("expired"));
            assert_eq!(
                job.map(|(job, _)| job.title.ends_with("Defeat")),
                fallback.map(|_| true)
            );
            assert!(slot.is_none());
        }
    }
}
