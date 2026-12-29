use super::{HashSet, Value, unique_player};

#[derive(Default)]
pub(super) struct Escape {
    last: Option<(f64, f64)>,
    healthy: Option<f64>,
    surviving_since: Option<f64>,
}

fn health(v: &Value, ids: &HashSet<String>) -> Option<f64> {
    if unique_player(v, ids)?["isDead"].as_bool()? {
        return None;
    }
    let stats = &v["activePlayer"]["championStats"];
    let hp = stats["currentHealth"].as_f64()?;
    let max = stats["maxHealth"].as_f64()?;
    (hp > 0. && hp <= max).then(|| hp / max)
}

impl Escape {
    pub(super) fn sample(&mut self, v: &Value, ids: &HashSet<String>, time: f64) -> bool {
        let Some(hp) = health(v, ids) else {
            *self = Self::default();
            return false;
        };
        if self
            .last
            .is_some_and(|(at, _)| !(0.0..=3.).contains(&(time - at)))
        {
            *self = Self::default();
        }
        let previous = self.last.replace((time, hp));
        if let Some(start) = &mut self.surviving_since {
            if previous.is_some_and(|(_, before)| hp < before) {
                *start = time;
            }
            if time - *start >= 5. {
                self.surviving_since = None;
                return true;
            }
        } else if hp >= 0.25 {
            self.healthy = Some(time);
        } else if hp <= 0.10 && self.healthy.take().is_some_and(|at| time - at <= 3.) {
            self.surviving_since = Some(time);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn death_invalid_health_or_feed_gap_cancels_survival() {
        let ids = HashSet::from(["me".to_owned()]);
        for (dead, health, gap) in [
            (true, 10, 1),
            (false, 0, 1),
            (false, 101, 1),
            (false, 10, 4),
        ] {
            let mut escape = Escape::default();
            for (at, hp, is_dead) in [
                (0, 25, false),
                (1, 10, false),
                (1 + gap, health, dead),
                (6, 10, false),
                (8, 10, false),
                (10, 10, false),
                (12, 10, false),
            ] {
                let v = json!({"activePlayer":{"championStats":{"currentHealth":hp,"maxHealth":100}},"allPlayers":[{"riotId":"me","isDead":is_dead}]});
                assert!(!escape.sample(&v, &ids, at as f64));
            }
        }
    }
}
