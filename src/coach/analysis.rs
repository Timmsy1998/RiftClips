use super::evidence::*;
use serde::{Deserialize, Serialize};

pub fn clock(t: u32) -> String {
    format!("{}:{:02}", t / 60, t % 60)
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Topic {
    Availability,
    Income,
    Level,
    Survival,
    Participation,
    Vision,
}
use Topic::*;
impl Topic {
    pub fn title(self) -> &'static str {
        match self {
            Availability => "Objective availability",
            Income => "Farm tempo",
            Level => "Level difference",
            Survival => "Survival",
            Participation => "Team involvement",
            Vision => "Vision evidence",
        }
    }
    pub fn options(self) -> [(&'static str, &'static str); 2] {
        match self {
            Availability => [
                (
                    "What did the team gain for the risk? If there was no viable trade, disengage earlier to keep the option to contest.",
                    "Before taking a risk, name a trade. Review deaths overlapping enemy objective takes per observed enemy take.",
                ),
                (
                    "If your team could trade on the other side, committing may have been worthwhile. Otherwise preserve the option to regroup.",
                    "After each game, check whether deaths overlapping enemy takes fell as a share of observed enemy takes.",
                ),
            ],
            Income => [
                (
                    "Compare what you gained away from farm. If there was no pressure or trade, collect safe resources before rotating.",
                    "Compare CS gained in consecutive two-minute windows around the flagged slowdown.",
                ),
                (
                    "If moving protected a teammate, the slower interval may be fine. Otherwise check for a safe collection opportunity.",
                    "Review the flagged two-minute CS slowdown and record the return from moving.",
                ),
            ],
            Level => [
                (
                    "If an even fight was optional, consider waiting for the next level. Numbers or a time-sensitive trade could justify acting sooner.",
                    "Before committing, check the visible level difference. Review the next game’s largest sampled gap.",
                ),
                (
                    "A teammate nearby can offset a level gap. Check the replay before deciding whether to give space.",
                    "Count fights you entered a level down without nearby help using your replay.",
                ),
            ],
            Survival => [
                (
                    "Review the last safe exit. If staying protected an ally or secured a trade it may have been worth it. Otherwise preserve your next damage window.",
                    "Review deaths per game and mark which had a clear trade before committing.",
                ),
                (
                    "Check whether regrouping was possible. If the fight was forced, focus on survival options visible in the replay.",
                    "Record how many deaths had a safe exit visible on replay.",
                ),
            ],
            Participation => [
                (
                    "Check whether joining was realistic. If moving would surrender more elsewhere, staying may have been right.",
                    "Review your share of allied champion kills with a kill or assist alongside the cost of rotating.",
                ),
                (
                    "Weigh grouping earlier against what your team needed elsewhere. Kill credit alone misses protective play.",
                    "Check the first allied kill without your involvement and record whether a rotation was feasible.",
                ),
            ],
            Vision => [
                (
                    "Check the replay for safe chances to establish vision with teammates. A low score alone cannot locate wards.",
                    "Compare changes in ward score over similar time windows and check the replay for safe opportunities.",
                ),
                (
                    "Avoid checking dangerous areas alone. Review whether a teammate could have covered a vision trip.",
                    "Review the first flat ward-score interval and count safe opportunities with a teammate.",
                ),
            ],
        }
    }
}
#[derive(Clone, Debug)]
pub struct Finding {
    pub topic: Topic,
    pub t: u32,
    pub fact: String,
    pub context: String,
    pub weight: u8,
}
#[derive(Default, Clone)]
pub struct Review {
    pub strength: Option<String>,
    pub findings: Vec<Finding>,
    pub trend: String,
    pub build: String,
    pub practice: Vec<String>,
    pub inventory: Vec<(String, String)>,
}
fn enemy_take(e: &Event) -> bool {
    e.allied == Some(false)
        && matches!(
            e.kind.as_str(),
            "DragonKill" | "BaronKill" | "HeraldKill" | "AtakhanKill"
        )
}
fn death_at(m: &Match, t: u32) -> Option<Option<u32>> {
    let i = m.samples.partition_point(|s| s.t < t);
    let (before, after) = (m.samples.get(i.checked_sub(1)?)?, m.samples.get(i)?);
    if after.t - before.t > 4 || before.dead? != after.dead? {
        return None;
    }
    if !before.dead? {
        return Some(None);
    }
    let death = m
        .events
        .iter()
        .rev()
        .find(|e| e.death && e.t <= before.t)?
        .t;
    let span = &m.samples[m.samples.partition_point(|s| s.t < death)..=i];
    if before.t - death > 120
        || span.first()?.t - death > 4
        || span.iter().any(|s| s.dead != Some(true))
        || span.windows(2).any(|p| p[1].t - p[0].t > 4)
    {
        return None;
    }
    Some(Some(death))
}
fn overlap(m: &Match) -> (usize, usize) {
    m.events
        .iter()
        .filter(|e| enemy_take(e))
        .filter_map(|e| death_at(m, e.t))
        .fold((0, 0), |(n, d), x| (n + usize::from(x.is_some()), d + 1))
}
fn context(m: &Match, t: u32) -> String {
    let Some(s) = m.samples.iter().rev().find(|s| s.t < t && t - s.t <= 5) else {
        return "Pre-decision state unknown.".into();
    };
    let mut facts = vec![];
    for (name, v) in [
        ("HP", s.hp),
        ("held gold", s.gold),
        ("level", s.level),
        ("CS", s.cs),
    ] {
        if let Some(v) = v {
            facts.push(format!("{name} {v}"))
        }
    }
    format!("Sample at {} · {}", clock(s.t), facts.join(" · "))
}
fn trade(m: &Match, t: u32) -> String {
    let gains = m
        .events
        .iter()
        .filter(|e| e.allied == Some(true) && e.t >= t && e.t - t <= 30)
        .map(|e| format!("{} at {}", e.kind, clock(e.t)))
        .take(4)
        .collect::<Vec<_>>();
    if gains.is_empty() {
        return "Other gains are unknown.".into();
    }
    format!(
        "Possible trade in the next 30s · {}. The connection is unknown.",
        gains.join(", ")
    )
}
fn candidates(m: &Match) -> Vec<Finding> {
    let mut out = vec![];
    let mut push = |topic, t, fact, weight| {
        out.push(Finding {
            topic,
            t,
            fact,
            context: context(m, t),
            weight,
        })
    };
    for e in m.events.iter().filter(|e| enemy_take(e)) {
        if let Some(Some(t)) = death_at(m, e.t) {
            let respawn = m
                .samples
                .iter()
                .find(|s| s.t > e.t && s.dead == Some(false))
                .map(|s| format!(" Alive again by {}.", clock(s.t)))
                .unwrap_or_default();
            push(
                Availability,
                t,
                format!(
                    "Death at {}. Dead across the enemy {} at {} (sampled).{respawn} Contest and causation unknown. {}",
                    clock(t),
                    e.kind.trim_end_matches("Kill").to_lowercase(),
                    clock(e.t),
                    trade(m, t)
                ),
                if m.role == "Jungle" { 10 } else { 9 },
            );
        }
    }
    let first_death = m.events.iter().find(|e| e.death);
    if let Some(e) = first_death {
        push(
            Survival,
            e.t,
            format!("Death recorded at {}. {}", clock(e.t), trade(m, e.t)),
            if m.role == "Bottom" { 8 } else { 5 },
        );
    }
    let allied = || {
        m.events
            .iter()
            .filter(|e| e.kind == "ChampionKill" && e.allied == Some(true) && e.credit_known)
    };
    if let Some(e) = allied().find(|e| !e.involved) {
        push(
            Participation,
            e.t,
            format!(
                "No kill or assist identified here. Involvement recorded on {}/{} allied champion kills with known credit. Proximity and fight size unknown.",
                allied().filter(|e| e.involved).count(),
                allied().count()
            ),
            if matches!(m.role.as_str(), "Support" | "Bottom") {
                7
            } else {
                4
            },
        );
    }
    if matches!(m.role.as_str(), "Top" | "Middle" | "Bottom")
        && let Some((gap, s, name, lvl)) = m
            .samples
            .iter()
            .filter(|s| s.t <= 900)
            .filter_map(|s| {
                let mut rivals = s.opponents.iter().filter(|o| o.0 == m.role);
                let (_, name, lvl) = rivals.next()?;
                if rivals.next().is_some() {
                    return None;
                }
                Some((lvl.checked_sub(s.level?)?, s, name, lvl))
            })
            .filter(|x| x.0 > 0)
            .max_by_key(|x| x.0)
    {
        push(
            Level,
            s.t,
            format!(
                "{name} level {lvl}, {gap} ahead in this sample. A level can change fight options. Lane assignments are estimated."
            ),
            7,
        );
    }
    for w in m.samples.iter().filter(|s| s.t >= 120 && s.t <= 1200) {
        let Some(b) = m
            .samples
            .get(m.samples.partition_point(|s| s.t < w.t + 120))
        else {
            break;
        };
        if b.t - w.t > 124 {
            continue;
        }
        if m.role == "Support" {
            if let (Some(a), Some(z)) = (w.ward, b.ward)
                && a == z
            {
                push(
                    Vision,
                    w.t,
                    format!(
                        "Ward score sampled at {a:.1} at both ends of {}–{}. Ward locations and coverage unknown.",
                        clock(w.t),
                        clock(b.t)
                    ),
                    5,
                );
                break;
            }
        } else if matches!(m.role.as_str(), "Top" | "Jungle" | "Middle" | "Bottom")
            && let Some(c) = m
                .samples
                .get(m.samples.partition_point(|s| s.t < b.t + 120))
            && c.t - b.t <= 124
            && let (Some(x), Some(y), Some(z)) = (w.cs, b.cs, c.cs)
            && x <= y
            && y <= z
            && y - x >= 2
            && (z - y).saturating_mul(2) < y - x
        {
            push(
                Income,
                b.t,
                format!(
                    "CS gained fell from {} ({}–{}) to {} ({}–{}). Sampled totals include monsters. This can slow income.",
                    y - x,
                    clock(w.t),
                    clock(b.t),
                    z - y,
                    clock(b.t),
                    clock(c.t)
                ),
                6,
            );
            break;
        }
    }
    out
}
// Describe observed changes. No price, damage type or item completion is
// inferred from a name, or from the post-purchase gold balance.
fn inventory(m: &Match) -> Vec<(String, String)> {
    m.samples
        .windows(2)
        .filter_map(|w| inventory_change(m, &w[0], &w[1]))
        .take(60)
        .collect()
}

fn inventory_change(
    m: &Match,
    a: &super::evidence::Sample,
    b: &super::evidence::Sample,
) -> Option<(String, String)> {
    let (prev, items) = (a.items.as_ref()?, b.items.as_ref()?);
    let added = items
        .iter()
        .filter(|i| !prev.contains(i))
        .cloned()
        .collect::<Vec<_>>();
    if added.is_empty() {
        return None;
    }
    let title = format!(
        "{}–{} · added to inventory · {}",
        clock(a.t),
        clock(b.t),
        added.join(", ")
    );
    let mut note = format!(
        "Earlier sample · {} held gold. Timing and affordability unknown.",
        a.gold.map_or("unknown".into(), |n| n.to_string())
    );
    if b.t - a.t > 4 {
        note.push_str(" Gap in observations. Check the replay before comparing options.");
        return Some((title, note));
    }
    if let Some((_, champ, lvl)) = a.opponents.iter().max_by_key(|x| x.2) {
        note += &format!(" {champ} reached level {lvl} by this sample.");
        if a.level.is_some_and(|l| l < *lvl) {
            note.push_str(" If that level lead threatened you, compare a defensive component with saving for your next core item.");
        }
    }
    if let Some(levels) = a.team_levels
        && a.opponents.len() == 5
    {
        let rivals = a.opponents.iter().map(|o| o.2).sum::<u16>();
        note += &format!(" Team levels {levels} vs {rivals}.");
        if levels < rivals {
            note.push_str(match m.role.as_str(){
                    "Support"|"Jungle"=>" If allies needed protection, weigh immediate utility against a slower personal purchase.",
                    "Bottom"|"Middle"=>" If allies could protect you, a damage purchase may still have been reasonable.",
                    _=>" If your team needed a front line, compare durability with side-lane pressure."
                });
        }
    }
    Some((title, note))
}

fn practice(topic: Topic, m: &Match, peers: &[&Match]) -> String {
    if topic == Availability {
        return String::new();
    }
    let metric = |game: &Match| -> Option<(u64, u64)> {
        let a = game.samples.first()?;
        let b = game.samples.last()?;
        let duration = u64::from(b.t.checked_sub(a.t)?);
        let pair = match topic {
            Income => (u64::from(b.cs?.checked_sub(a.cs?)?) * 60, duration),
            Survival => (
                game.events
                    .iter()
                    .filter(|e| e.death && e.t >= a.t && e.t <= b.t)
                    .count() as u64
                    * 600,
                duration,
            ),
            Participation => {
                let kills = game.events.iter().filter(|e| {
                    e.kind == "ChampionKill" && e.allied == Some(true) && e.credit_known
                });
                (
                    kills.clone().filter(|e| e.involved).count() as u64,
                    kills.count() as u64,
                )
            }
            Level => {
                let mut gaps = game.samples.iter().filter(|s| s.t <= 900).filter_map(|s| {
                    let mut opp = s.opponents.iter().filter(|o| o.0 == game.role);
                    let gap = opp.next()?.2.saturating_sub(s.level?);
                    opp.next().is_none().then_some(gap)
                });
                (u64::from(gaps.by_ref().max()?), 1)
            }
            Vision => {
                let gain = b.ward? - a.ward?;
                if !(0.0..=10000.0).contains(&gain) {
                    return None;
                }
                ((gain * 600.).round() as u64, duration)
            }
            Availability => return None,
        };
        (pair.1 > 0).then_some(pair)
    };
    let name = match topic {
        Income => "CS per sampled minute",
        Survival => "Recorded deaths per ten sampled minutes",
        Participation => "Share of identified allied kills with credit",
        Level => "Largest sampled early level deficit",
        Vision => "Ward score gained per ten sampled minutes",
        Availability => unreachable!(),
    };
    let Some((a, b)) = metric(m) else {
        return format!("{name} · unknown");
    };
    let mut games = 0;
    let (x, y) = peers
        .iter()
        .filter_map(|p| metric(p))
        .fold((0u64, 0u64), |(x, y), (a, b)| {
            games += 1;
            (x + a, y + b)
        });
    let earlier = if y > 0 {
        format!(
            "{:.2} across {games}/{} comparable games",
            x as f64 / y as f64,
            peers.len()
        )
    } else {
        "unknown".into()
    };
    format!(
        "{name} · {:.2} this game · earlier {earlier}. Coverage and trade-offs can differ.",
        a as f64 / b as f64
    )
}

pub fn review(m: &Match, history: &[&Match]) -> Review {
    let peers: Vec<_> = history
        .iter()
        .copied()
        .filter(|p| m.comparable(p) && p.id.game != m.id.game && p.date < m.date)
        .collect();
    let past: Vec<_> = peers.iter().map(|p| candidates(p)).collect();
    let mut findings = candidates(m);
    let count = |topic| {
        past.iter()
            .filter(|fs| fs.iter().any(|f| f.topic == topic))
            .count()
    };
    findings.sort_by_key(|f| std::cmp::Reverse(usize::from(f.weight) + count(f.topic).min(2)));
    let mut chosen = vec![];
    for mut f in findings {
        if chosen
            .iter()
            .any(|c: &Finding| c.topic == f.topic || c.t == f.t)
        {
            continue;
        }
        if !past.is_empty() {
            f.context += &format!(
                " · Similar flag in {}/{} earlier games.",
                count(f.topic),
                past.len()
            )
        }
        chosen.push(f);
        if chosen.len() == 3 {
            break;
        }
    }
    let strength = m
        .events
        .iter()
        .find(|e| {
            e.involved
                && e.allied == Some(true)
                && matches!(
                    e.kind.as_str(),
                    "DragonKill" | "BaronKill" | "HeraldKill" | "TurretKilled" | "ChampionKill"
                )
        })
        .map(|e| format!("Recorded contribution to {} at {}.", e.kind, clock(e.t)));
    let (n, d) = overlap(m);
    let (pn, pd) = peers
        .iter()
        .map(|p| overlap(p))
        .fold((0, 0), |(a, b), (x, y)| (a + x, b + y));
    let trend = format!(
        "Deaths overlapping enemy objective takes with known status · this game {n}/{d} · earlier {pn}/{pd} across {} comparable games. {}",
        peers.len(),
        if peers.len() < 5 {
            "Sparse history."
        } else {
            "Same account, champion, role, queue and patch."
        }
    );
    let mut build = format!("Keystone · {}", m.rune.as_deref().unwrap_or("unknown"));
    if let Some(s) = m.samples.last() {
        build += &format!(
            "   Inventory · {}",
            s.items
                .as_ref()
                .map(|i| i.join(", "))
                .filter(|s| !s.is_empty())
                .unwrap_or("unknown".into())
        );
        if let [Some(q), Some(w), Some(e), Some(r)] = s.ranks {
            build += &format!("   Q/W/E/R · {q}/{w}/{e}/{r}")
        }
    }
    if let Some(first) = m.samples.first()
        && ROLES.contains(&m.role.as_str())
    {
        let mut opponents = first.opponents.iter().filter(|o| o.0 == m.role);
        if let Some((_, name, _)) = opponents.next()
            && opponents.next().is_none()
        {
            let trade = match m.role.as_str() {
                "Jungle" => {
                    "If your team needed you to start fights, compare durability with the damage needed for early skirmishes."
                }
                "Support" => {
                    "Compare protection for your carry with the value of a stronger engage."
                }
                "Bottom" => "Compare sustain against pressure with damage in a longer fight.",
                _ => {
                    "Compare sustain in short trades with damage if you could safely extend the fight."
                }
            };
            build += &format!(
                "\nFirst observed opposing {} · {name}. Keystone check for a similar draft: {trade}",
                m.role
            );
        }
    }
    Review {
        inventory: inventory(m),
        practice: chosen
            .iter()
            .map(|f| practice(f.topic, m, &peers))
            .collect(),
        strength,
        findings: chosen,
        trend,
        build,
    }
}
