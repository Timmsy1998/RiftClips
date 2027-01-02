use jiff::civil::{Date, DateTime, Time};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashMap, sync::LazyLock};

#[derive(Deserialize)]
pub struct Champion {
    pub(crate) id: String,
    pub name: String,
    pub sheet: usize,
    pub x: u32,
    pub y: u32,
}
pub const SHEETS: [&[u8]; 6] = [
    include_bytes!("../assets/champion0.png"),
    include_bytes!("../assets/champion1.png"),
    include_bytes!("../assets/champion2.png"),
    include_bytes!("../assets/champion3.png"),
    include_bytes!("../assets/champion4.png"),
    include_bytes!("../assets/champion5.png"),
];
static ROSTER: LazyLock<Vec<Champion>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../assets/champions.json")).expect("bundled roster")
});
static INDEX: LazyLock<HashMap<String, &'static Champion>> = LazyLock::new(|| {
    let mut index = HashMap::new();
    for c in ROSTER.iter() {
        index.insert(key(&c.id), c);
        index.insert(key(&c.name), c);
    }
    index
});
fn key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}
pub fn champion(s: &str) -> Option<&'static Champion> {
    INDEX
        .get(&key(s
            .strip_prefix("game_character_displayname_")
            .unwrap_or(s)))
        .copied()
}

pub fn queue_id(data: &Value) -> Option<u64> {
    if data["isCustomGame"] == true
        || data["queue"]["isCustomGame"] == true
        || data["queue"]["type"] == "CUSTOM"
    {
        return Some(0);
    }
    [&data["queue"]["id"], &data["queueId"]]
        .into_iter()
        .find_map(|id| id.as_u64().or_else(|| id.as_str()?.parse().ok()))
}
pub fn token(data: &Value, client: impl FnOnce() -> Option<u64>) -> String {
    if let Some(id) = queue_id(data).or_else(client) {
        return format!("Q{id}");
    }
    data["gameMode"]
        .as_str()
        .filter(|s| {
            !s.is_empty() && s.len() <= 32 && s.bytes().all(|c| c.is_ascii_uppercase() || c == b'_')
        })
        .unwrap_or("UNKNOWN")
        .into()
}
fn queue(s: &str) -> String {
    match s {
        "Q0" => "Custom game",
        "Q313" => "Practice Tool",
        "Q400" => "Draft Pick",
        "Q420" => "Ranked Solo/Duo",
        "Q430" => "Blind Pick",
        "Q440" => "Ranked Flex",
        "Q450" | "ARAM" => "ARAM",
        "Q480" => "Swiftplay",
        "Q490" => "Quickplay",
        "Q700" => "Clash",
        "Q720" => "ARAM Clash",
        "Q870" => "Co-op vs. AI · Intro",
        "Q880" => "Co-op vs. AI · Beginner",
        "Q890" => "Co-op vs. AI · Intermediate",
        "Q900" => "ARURF",
        "Q1020" | "ONEFORALL" => "One for All",
        "Q1300" | "NEXUSBLITZ" => "Nexus Blitz",
        "Q1400" | "ULTBOOK" => "Ultimate Spellbook",
        "Q1700" | "Q1710" | "CHERRY" => "Arena",
        "Q1810" | "Q1820" | "Q1830" | "Q1840" | "STRAWBERRY" => "Swarm",
        "Q1900" | "URF" => "URF",
        "Q2000" | "Q2010" | "Q2020" => "Tutorial",
        "Q2300" => "Brawl",
        "Q2400" => "ARAM: Mayhem",
        "CLASSIC" => "Classic",
        "PRACTICETOOL" => "Practice Tool",
        "" | "UNKNOWN" => "Queue unavailable",
        other => {
            return match other.strip_prefix('Q').and_then(|n| n.parse::<u64>().ok()) {
                Some(n) => format!("Queue {n}"),
                None => other.replace('_', " "),
            };
        }
    }
    .into()
}

pub struct Details {
    pub portrait: Option<&'static Champion>,
    pub headline: String,
    pub match_name: String,
    pub queue: String,
    pub captured: String,
    pub day: String,
    pub started: String,
    pub sort: Option<DateTime>,
}
fn format_time(t: DateTime) -> String {
    t.strftime("%a, %d %b %Y    %H:%M:%S").to_string()
}
impl Details {
    pub fn parse(group: &str, title: &str) -> Self {
        let mut fields = group.split(" - ");
        let stamp = fields.next().unwrap_or_default();
        let start = DateTime::strptime("%Y-%m-%d-%H-%M-%S", stamp).ok();
        let date = start
            .map(|t| t.date())
            .or_else(|| Date::strptime("%Y-%m-%d", stamp).ok());
        let (clock, label) = title
            .split_once(" - ")
            .and_then(|(c, l)| Some((Time::strptime("%H-%M-%S", c).ok()?, l)))
            .unzip();
        let captured = date.zip(clock).and_then(|(day, t)| {
            let dt = day.to_datetime(t);
            if start.is_some_and(|s| dt < s) {
                Some(day.tomorrow().ok()?.to_datetime(t))
            } else {
                Some(dt)
            }
        });
        let label = label.unwrap_or(title);
        let (who, event) = label.split_once(" - ").unwrap_or(("", label));
        let raw = if start.is_some() {
            fields.next().unwrap_or(who)
        } else {
            who
        };
        let portrait = champion(raw);
        let name = portrait.map_or(raw, |c| c.name.as_str());
        let headline = if who != "Test"
            && !name.is_empty()
            && (who.is_empty() || key(who) == key(raw) || champion(who).is_some())
        {
            format!("{name}   /   {event}")
        } else {
            label.to_string()
        };
        Self {
            portrait,
            headline,
            match_name: if start.is_some() && !name.is_empty() {
                name.into()
            } else if start.is_none() && date.is_some() && group == stamp {
                "Ungrouped clips".into()
            } else if group.is_empty() {
                "Library".into()
            } else {
                group.into()
            },
            queue: if start.is_some() {
                queue(fields.next().unwrap_or_default())
            } else {
                String::new()
            },
            captured: captured
                .map(format_time)
                .or_else(|| clock.map(|c| c.to_string()))
                .unwrap_or_default(),
            day: date
                .map(|d| d.strftime("%A, %d %B %Y").to_string())
                .unwrap_or_else(|| "Unknown date".into()),
            started: start
                .map(|t| t.strftime("%H:%M:%S").to_string())
                .unwrap_or_default(),
            sort: captured.or(start),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roster_matches_sheets() {
        let images = SHEETS.map(|bytes| image::load_from_memory(bytes).unwrap());
        for c in ROSTER.iter() {
            assert_eq!(champion(&c.name).unwrap().id, c.id);
            assert!(c.x + 48 <= images[c.sheet].width() && c.y + 48 <= images[c.sheet].height());
        }
        assert_eq!(
            champion("game_character_displayname_MonkeyKing")
                .unwrap()
                .name,
            "Wukong"
        );
    }
    #[test]
    fn date_only_clips_do_not_claim_a_match() {
        let d = Details::parse("2026-12-25", "14-00-00 - Test - Game capture");
        assert_eq!(d.day, "Friday, 25 December 2026");
        assert_eq!(d.match_name, "Ungrouped clips");
        assert!(d.queue.is_empty());
        assert_eq!(d.headline, "Test - Game capture");
    }
    #[test]
    fn local_midnight_and_legacy_names() {
        let d = Details::parse(
            "2026-12-31-23-45-10 - Kaisa - Q420",
            "00-01-03 - Kaisa - Kill",
        );
        assert_eq!(d.captured, "Fri, 01 Jan 2027    00:01:03");
        assert_eq!(d.day, "Thursday, 31 December 2026");
        assert_eq!(d.queue, "Ranked Solo/Duo");
        assert_eq!(d.headline, "Kai'Sa   /   Kill");
        assert_eq!(
            Details::parse("2026-12-25-14-00-00 - Jinx", "my-clip").queue,
            "Queue unavailable"
        );
        assert_eq!(Details::parse("", "my-clip").headline, "my-clip");
        assert_eq!(queue("Q99999"), "Queue 99999");
    }
}
