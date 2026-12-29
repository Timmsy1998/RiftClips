//! Convert League client responses to display-only fields. Player IDs stay here.
pub mod accounts;
use serde_json::{Value, json};
use std::{thread, time::Duration};

pub const TIERS: [&str; 10] = [
    "Iron",
    "Bronze",
    "Silver",
    "Gold",
    "Platinum",
    "Emerald",
    "Diamond",
    "Master",
    "Grandmaster",
    "Challenger",
];
const DIVS: [&str; 4] = ["IV", "III", "II", "I"];
const SOLO: &str = "RANKED_SOLO_5x5";
const FLEX: &str = "RANKED_FLEX_SR";

fn mode(session: &Value, lobby: &Value) -> (&'static str, &'static str) {
    let game = &session["gameData"];
    let q = &game["queue"];
    let config = &lobby["gameConfig"];
    let phase = session["phase"].as_str().unwrap_or_default();
    let playing = matches!(
        phase,
        "ChampSelect"
            | "GameStart"
            | "InProgress"
            | "Reconnect"
            | "WaitingForStats"
            | "PreEndOfGame"
            | "EndOfGame"
    );
    let (id, custom) = if playing
        || (config.as_object().is_none_or(|c| c.is_empty())
            && matches!(phase, "Matchmaking" | "ReadyCheck"))
    {
        (
            q.get("id").unwrap_or(&game["queueId"]),
            game["isCustomGame"] == true || q["isCustomGame"] == true || q["type"] == "CUSTOM",
        )
    } else {
        (
            &config["queueId"],
            config["isCustom"] == true || lobby["isCustom"] == true,
        )
    };
    if custom {
        return ("Custom", SOLO);
    }
    let num = id.as_u64().or_else(|| id.as_str()?.parse().ok());
    let label = match num {
        Some(420) => "Ranked Solo/Duo",
        Some(440) => "Ranked Flex",
        Some(400) => "Normal Draft",
        Some(430) => "Normal Blind",
        Some(490) => "Quickplay",
        Some(480) => "Swiftplay",
        Some(450) => "ARAM",
        Some(0) => "Custom",
        Some(313) => "Practice Tool",
        Some(1700) => "Arena",
        Some(700) => "Clash",
        Some(900) => "URF",
        Some(1020) => "One for All",
        Some(_) => "Other mode",
        None if playing => "In game",
        None => "League client",
    };
    (label, if num == Some(440) { FLEX } else { SOLO })
}

struct Rank {
    tier: String,
    division: &'static str,
    lp: Option<u64>,
    index: Option<usize>,
}
fn queue_row<'a>(stats: &'a Value, key: &str) -> Option<&'a Value> {
    let map = stats["queueMap"].as_object();
    let rows = stats["queues"].as_array();
    map.and_then(|m| m.get(key))
        .filter(|r| r.as_object().is_some_and(|o| !o.is_empty()))
        .or_else(|| rows?.iter().find(|r| r["queueType"] == key))
}
fn parse(stats: &Value, key: &str) -> Option<Rank> {
    if stats["queueMap"].as_object().is_none_or(|m| m.is_empty())
        && stats["queues"].as_array().is_none_or(|a| a.is_empty())
    {
        return None;
    }
    let row = queue_row(stats, key).unwrap_or(&Value::Null);
    let tier = row["tier"].as_str().unwrap_or_default();
    let Some(n) = TIERS.iter().position(|t| t.eq_ignore_ascii_case(tier)) else {
        return Some(Rank {
            tier: "UNRANKED".into(),
            division: "",
            lp: None,
            index: None,
        });
    };
    let div = DIVS
        .iter()
        .position(|d| row["division"] == *d)
        .filter(|_| n < 7);
    let points = &row["leaguePoints"];
    Some(Rank {
        tier: TIERS[n].to_ascii_uppercase(),
        division: div.map_or("", |d| DIVS[d]),
        lp: Some(
            points
                .as_u64()
                .or_else(|| points.as_str()?.parse().ok())
                .unwrap_or_default(),
        ),
        index: if n >= 7 {
            Some(28 + n - 7)
        } else {
            div.map(|d| 4 * n + d)
        },
    })
}
#[derive(Default)]
pub struct Points {
    pub observation: Option<accounts::Observation>,
    account: String,
    baseline: [Option<i64>; 2],
}
impl Points {
    pub fn read(&mut self, mut get: impl FnMut(&str) -> Value) -> String {
        self.observation = None;
        let account = get("/lol-summoner/v1/current-summoner");
        let Some(id) = account["puuid"].as_str().filter(|id| {
            (20..=120).contains(&id.len())
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        }) else {
            return "Waiting for League client".into();
        };
        if id != self.account {
            self.account = id.to_owned();
            self.baseline = [None; 2];
        }
        let stats = get(&format!("/lol-ranked/v1/ranked-stats/{id}"));
        let mut labels = Vec::new();
        let mut scores = [None; 2];
        for ((score, slot), (key, label)) in scores
            .iter_mut()
            .zip(self.baseline.iter_mut())
            .zip([(SOLO, "Solo/Duo"), (FLEX, "Flex")])
        {
            let Some(row) = queue_row(&stats, key) else {
                continue;
            };
            if row["tier"] == "UNRANKED" {
                *slot = None;
                continue;
            }
            let Some(index) = parse(&stats, key).and_then(|rank| rank.index) else {
                continue;
            };
            let lp = &row["leaguePoints"];
            let Some(points) = lp
                .as_i64()
                .or_else(|| lp.as_str()?.parse().ok())
                .filter(|p| (0..=10000).contains(p))
            else {
                continue;
            };
            let value = accounts::Score {
                index: index as u8,
                lp: points as u16,
            };
            *score = Some(value);
            let total = value.total();
            let change = total - *slot.get_or_insert(total);
            labels.push(format!("{label} {change:+} LP"));
        }
        self.observation = accounts::Observation::new(id, &account, scores);
        if labels.is_empty() {
            "No ranked LP available".into()
        } else {
            labels.join("   ")
        }
    }
}
#[test]
fn points_cross_divisions_and_reset_on_account_change() {
    let mut tracker = Points::default();
    let mut read = |id: &str, tier: &str, division: &str, lp: u32| {
        tracker.read(|path| {
            if path.ends_with("summoner") {
                json!({"puuid":id.repeat(20)})
            } else {
                json!({"queueMap":{(SOLO):{"tier":tier,"division":division,"leaguePoints":lp}}})
            }
        })
    };
    assert_eq!(read("a", "GOLD", "I", 90), "Solo/Duo +0 LP");
    assert_eq!(read("a", "PLATINUM", "IV", 12), "Solo/Duo +22 LP");
    assert_eq!(read("b", "MASTER", "I", 230), "Solo/Duo +0 LP");
    assert_eq!(read("b", "GRANDMASTER", "I", 280), "Solo/Duo +50 LP");
}
fn eligible(p: &Value) -> bool {
    ["isBot", "isAnonymous", "isHidden", "isMasked"]
        .iter()
        .all(|k| p[k].is_null() || p[k] == false)
        && (p["nameVisibilityType"].is_null()
            || matches!(p["nameVisibilityType"].as_str(), Some("VISIBLE" | "PUBLIC")))
}

fn visible(session: &Value, get: &mut impl FnMut(&str) -> Value) -> Vec<String> {
    let mut ids = Vec::new();
    let mut missing = Vec::new();
    if session["phase"] != "InProgress" {
        return ids;
    }
    for team in ["teamOne", "teamTwo"] {
        for p in session["gameData"][team].as_array().into_iter().flatten() {
            let Some(id) = p["puuid"].as_str() else {
                continue;
            };
            if !eligible(p)
                || id == "00000000-0000-0000-0000-000000000000"
                || !(20..=120).contains(&id.len())
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                || ids.iter().any(|s| s == id)
            {
                continue;
            }
            if ["summonerName", "gameName", "riotIdGameName"]
                .iter()
                .any(|k| p[k].as_str().is_some_and(|s| !s.trim().is_empty()))
            {
                ids.push(id.to_owned());
            } else if missing.len() < 10
                && let Some(sid) = p["summonerId"].as_u64().filter(|n| *n > 0)
            {
                missing.push((id, sid));
            }
            if ids.len() == 10 {
                return ids;
            }
        }
    }
    // Gameflow can omit every name. Only accept a resolved Riot ID if the
    // live game also shows its full name and tag on the player list.
    if !missing.is_empty() {
        add_visible_profiles(&mut ids, &missing, get);
    }
    ids
}

fn add_visible_profiles(
    ids: &mut Vec<String>,
    missing: &[(&str, u64)],
    get: &mut impl FnMut(&str) -> Value,
) {
    let live = get("/liveclientdata/playerlist");
    let Some(players) = live.as_array().filter(|rows| !rows.is_empty()) else {
        return;
    };
    let query = missing
        .iter()
        .map(|(_, sid)| sid.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let profiles = get(&format!("/lol-summoner/v2/summoners?ids=[{query}]"));
    for profile in profiles.as_array().into_iter().flatten() {
        let (Some(id), Some(sid)) = (profile["puuid"].as_str(), profile["summonerId"].as_u64())
        else {
            continue;
        };
        if missing.contains(&(id, sid))
            && !ids.iter().any(|s| s == id)
            && eligible(profile)
            && ["gameName", "tagLine"]
                .iter()
                .all(|k| profile[k].as_str().is_some_and(|s| !s.trim().is_empty()))
            && players.iter().any(|p| {
                eligible(p)
                    && p["riotIdGameName"] == profile["gameName"]
                    && p["riotIdTagLine"] == profile["tagLine"]
            })
        {
            ids.push(id.to_owned());
            if ids.len() == 10 {
                break;
            }
        }
    }
}

fn mean(indices: &[usize]) -> (String, usize) {
    let count = indices.len();
    if count < 2 {
        return (String::new(), 0);
    }
    let i = (indices.iter().sum::<usize>() + count / 2) / count;
    (
        if i < 28 {
            format!("{} {}", TIERS[i / 4], DIVS[i % 4])
        } else {
            TIERS[i - 28 + 7].into()
        },
        count,
    )
}

#[derive(Default)]
pub struct Feed {
    ids: Vec<String>,
    key: &'static str,
    indices: Vec<(String, usize)>,
    retry: Option<std::time::Instant>,
}
impl Feed {
    pub fn read(&mut self, mut get: impl FnMut(&str) -> Value, average: bool) -> (Value, String) {
        let session = get("/lol-gameflow/v1/session");
        let lobby = if matches!(
            session["phase"].as_str(),
            None | Some("None" | "Lobby" | "Matchmaking" | "ReadyCheck")
        ) {
            get("/lol-lobby/v2/lobby")
        } else {
            Value::Null
        };
        let (queue, key) = mode(&session, &lobby);
        let Some(rank) = parse(&get("/lol-ranked/v1/current-ranked-stats"), key) else {
            *self = Self::default();
            return (json!({}), String::new());
        };
        let mut ids = if average {
            visible(&session, &mut get)
        } else {
            vec![]
        };
        ids.sort_unstable();
        if self.ids != ids
            || self.key != key
            || self.retry.is_some_and(|at| std::time::Instant::now() >= at)
        {
            self.retry = None;
            self.indices.clear();
            for id in &ids {
                match parse(&get(&format!("/lol-ranked/v1/ranked-stats/{id}")), key) {
                    Some(rank) => self
                        .indices
                        .extend(rank.index.map(|index| (id.clone(), index))),
                    None => self.retry = Some(std::time::Instant::now() + Duration::from_secs(30)),
                }
                thread::sleep(Duration::from_millis(100));
            }
            self.ids = ids;
            self.key = key;
        }
        let (average, count) = mean(&self.indices.iter().map(|p| p.1).collect::<Vec<_>>());
        let teams = ["teamOne", "teamTwo"].map(|team| {
            let roster = session["gameData"][team].as_array();
            let indices = self
                .indices
                .iter()
                .filter(|(id, _)| {
                    roster.is_some_and(|players| {
                        players.iter().any(|p| p["puuid"] == *id && eligible(p))
                    })
                })
                .map(|p| p.1)
                .collect::<Vec<_>>();
            mean(&indices)
        });
        let basis = if key == FLEX { "Flex" } else { "Solo/Duo" };
        let Rank {
            tier, division, lp, ..
        } = rank;
        let mut text = match lp {
            Some(lp) => format!("{basis}   {tier} {division}   {lp} LP"),
            None => format!("{basis}   Unranked"),
        };
        if count >= 2 {
            text.push_str(&format!("   Lobby average {average} ({count} ranked)"));
        }
        let mut data = json!({"queue":queue,"basis":basis,"tier":tier,"division":division,"lp":lp,"average":average,"count":count});
        if teams.iter().all(|(_, n)| *n >= 2) {
            text.push_str(&format!(
                "   Blue {} ({})   Red {} ({})",
                teams[0].0, teams[0].1, teams[1].0, teams[1].1
            ));
            data["blue"] = json!(teams[0].0);
            data["red"] = json!(teams[1].0);
        }
        (data, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modes_and_ranks() {
        assert_eq!(
            mode(
                &json!({"phase":"Matchmaking","gameData":{"queueId":440}}),
                &Value::Null
            ),
            ("Ranked Flex", FLEX)
        );
        assert_eq!(
            mode(&Value::Null, &json!({"gameConfig":{"queueId":"400"}})),
            ("Normal Draft", SOLO)
        );
        assert_eq!(
            mode(
                &json!({"phase":"InProgress","gameData":{"queue":{"id":440,"type":"CUSTOM"}}}),
                &Value::Null
            ),
            ("Custom", SOLO)
        );
        assert_eq!(mean(&[28, 29]), ("Grandmaster".into(), 2));
        assert_eq!(mean(&[27]), (String::new(), 0));
        assert_eq!(
            parse(
                &json!({"queues":[{"queueType":FLEX,"tier":"MASTER","division":"I"}]}),
                FLEX
            )
            .unwrap()
            .division,
            ""
        );
    }
    #[test]
    fn missing_names_require_visible_matching_riot_ids() {
        let session = json!({"phase":"InProgress","gameData":{
            "teamOne":[
                {"summonerId":1,"puuid":"aaaaaaaaaaaaaaaaaaaa","summonerName":""},
                {"summonerId":2,"puuid":"bbbbbbbbbbbbbbbbbbbb","isHidden":true},
                {"summonerId":3,"puuid":"cccccccccccccccccccc","isBot":true}
            ],
            "teamTwo":[
                {"summonerId":4,"puuid":"dddddddddddddddddddd"},
                {"summonerId":5,"puuid":"eeeeeeeeeeeeeeeeeeee"},
                {"summonerId":6,"puuid":"ffffffffffffffffffff"}
            ]
        }});
        let mut feed = Feed::default();
        for (enabled, live, count) in [(false, true, 0), (true, false, 0), (true, true, 2)] {
            let (data, text) = feed.read(|path| match path {
                "/lol-gameflow/v1/session" => session.clone(),
                "/lol-ranked/v1/current-ranked-stats" => json!({"queueMap":{(SOLO):{"tier":"GOLD","division":"I"}}}),
                "/liveclientdata/playerlist" if enabled && !live => Value::Null,
                "/liveclientdata/playerlist" if enabled => json!([
                    {"riotIdGameName":"A","riotIdTagLine":"EUW"},
                    {"riotIdGameName":"D","riotIdTagLine":"EUW"},
                    {"riotIdGameName":"E","riotIdTagLine":"OTHER"},
                    {"riotIdGameName":"F","riotIdTagLine":"EUW","isMasked":true}
                ]),
                "/lol-summoner/v2/summoners?ids=[1,4,5,6]" if live => json!([
                    {"summonerId":4,"puuid":"dddddddddddddddddddd","gameName":"D","tagLine":"EUW"},
                    {"summonerId":1,"puuid":"aaaaaaaaaaaaaaaaaaaa","gameName":"A","tagLine":"EUW"},
                    {"summonerId":5,"puuid":"eeeeeeeeeeeeeeeeeeee","gameName":"E","tagLine":"EUW"},
                    {"summonerId":6,"puuid":"ffffffffffffffffffff","gameName":"F","tagLine":"EUW"}
                ]),
                "/lol-ranked/v1/ranked-stats/aaaaaaaaaaaaaaaaaaaa"
                | "/lol-ranked/v1/ranked-stats/dddddddddddddddddddd" => json!({"queueMap":{(SOLO):{"tier":"EMERALD","division":"II"}}}),
                _ => panic!("unexpected request"),
            }, enabled);
            assert_eq!(data["count"], count);
            assert_eq!(
                text.contains("Lobby average Emerald II (2 ranked)"),
                count == 2
            );
        }
    }

    #[test]
    fn retry_missing_stats() {
        let mut feed = Feed::default();
        for ready in [false, true] {
            let (data,_)=feed.read(|path|match path {
 "/lol-gameflow/v1/session"=>json!({"phase":"InProgress","gameData":{"queueId":440,"teamOne":[{"gameName":"A","puuid":"aaaaaaaaaaaaaaaaaaaa"},{"gameName":"B","puuid":"bbbbbbbbbbbbbbbbbbbb"}]}}),
 _ if !ready && path.ends_with("bbbbbbbbbbbbbbbbbbbb")=>Value::Null,
 _=>json!({"queueMap":{(FLEX):{"tier":"GOLD","division":"III"}}})
 },true);
            assert_eq!(data["count"], if ready { 2 } else { 0 });
            assert_eq!(feed.retry.is_some(), !ready);
            feed.retry = Some(std::time::Instant::now());
        }
    }
    #[test]
    fn team_means_reuse_visible_ranks() {
        let mut feed = Feed::default();
        let mut session = json!({"phase":"InProgress","gameData":{"queueId":420}});
        for (team, letters) in [("teamOne", "ab"), ("teamTwo", "cd")] {
            session["gameData"][team] = json!(
                letters
                    .chars()
                    .map(|c| json!({"gameName":"Name","puuid":c.to_string().repeat(20)}))
                    .collect::<Vec<_>>()
            );
        }
        for swapped in [false, true] {
            let (data, text) = feed.read(
                |path| {
                    if path.ends_with("/session") {
                        return session.clone();
                    }
                    let tier = if path.ends_with('a') || path.ends_with('b') {
                        "GOLD"
                    } else {
                        "SILVER"
                    };
                    json!({"queueMap":{(SOLO):{"tier":tier,"division":"I"}}})
                },
                true,
            );
            assert_eq!(data["blue"], if swapped { "Silver I" } else { "Gold I" });
            assert_eq!(data["red"], if swapped { "Gold I" } else { "Silver I" });
            assert!(text.contains("Blue") && !data.to_string().contains("puuid"));
            let old = session["gameData"]["teamOne"].take();
            session["gameData"]["teamOne"] = session["gameData"]["teamTwo"].take();
            session["gameData"]["teamTwo"] = old;
        }
    }
    #[test]
    fn average_is_private_opt_in_and_cached() {
        let mut feed = Feed::default();
        let mut calls = vec![];
        for enabled in [false, true, true] {
            let (data,text)=feed.read(|path|match path{
 "/lol-gameflow/v1/session"=>json!({"phase":"InProgress","gameData":{"queueId":440,"teamOne":[
 {"gameName":"Private","puuid":"aaaaaaaaaaaaaaaaaaaa","isHidden":true},
 {"gameName":"Private","puuid":"bbbbbbbbbbbbbbbbbbbb","nameVisibilityType":"HIDDEN"},
 {"gameName":"Private","puuid":"cccccccccccccccccccc"},
 {"gameName":"Private","puuid":"dddddddddddddddddddd"}]}}),
 "/lol-ranked/v1/current-ranked-stats"=>json!({"queueMap":{(FLEX):{"tier":"GOLD","division":"III","leaguePoints":12}}}),
 _=>{calls.push(path.to_string());json!({"queueMap":{(FLEX):{"tier":"PLATINUM","division":"I"}}})}
 },enabled);
            assert_eq!(
                data,
                json!({"queue":"Ranked Flex","basis":"Flex","tier":"GOLD","division":"III","lp":12,"average":if enabled{"Platinum I"}else{""},"count":if enabled{2}else{0}})
            );
            assert_eq!(
                text.contains("Lobby average Platinum I (2 ranked)"),
                enabled
            );
            assert_eq!(calls.len(), if enabled { 2 } else { 0 });
        }
        assert!(
            calls[0].ends_with("cccccccccccccccccccc")
                && calls[1].ends_with("dddddddddddddddddddd")
        );
    }
}
