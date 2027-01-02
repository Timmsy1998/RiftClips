use super::*;
use crate::catalog;
use anyhow::{Context, Result, ensure};
use scraper::{ElementRef, Html, Selector};
use std::{collections::BTreeMap, io::Read};

const RIOT: &str = "https://www.leagueoflegends.com/en-gb/news/tags/patch-notes/";
pub const SOURCES: [&str; 3] = ["OneTricks", "LoLalytics", "Riot"];
const VERSION: u8 = 1;
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Snapshot {
    pub url: String,
    pub at: u64,
    pub parser: u8,
    pub patch: String,
    pub champion: String,
    pub role: String,
    pub source: String,
    pub cohort: String,
    pub games: Option<u32>,
    pub baseline: Option<f32>,
    pub core: Vec<String>,
    pub runes: Vec<String>,
    pub spells: Vec<String>,
    pub skills: Vec<String>,
    pub matchups: Vec<String>,
    pub changes: Vec<String>,
    pub stale: bool,
    #[serde(default)]
    pub imported: bool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Cache {
    pub entries: Vec<Snapshot>,
    next: BTreeMap<String, u64>,
    failures: BTreeMap<String, u32>,
}
fn select(css: &str) -> Selector {
    Selector::parse(css).expect("static selector")
}
fn text(e: ElementRef) -> String {
    e.text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}
fn visible(doc: &Html) -> String {
    doc.root_element()
        .descendants()
        .filter_map(|n| {
            let t = n.value().as_text()?;
            (!n.ancestors().filter_map(ElementRef::wrap).any(|p| {
                matches!(
                    p.value().name(),
                    "script" | "style" | "template" | "noscript" | "head"
                ) || p.attr("hidden").is_some()
            }))
            .then_some(t.text.as_ref())
        })
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}
fn icon(img: ElementRef) -> Option<String> {
    let label = ["alt", "title", "aria-label", "data-original-title"]
        .into_iter()
        .find_map(|k| {
            img.attr(k)
                .or_else(|| img.parent().and_then(ElementRef::wrap)?.attr(k))
                .map(str::trim)
                .filter(|x| !x.is_empty())
        })?;
    (label.len() <= 60
        && !matches!(label, "Image" | "Unknown" | "Loading" | "Item" | "Rune")
        && label
            .chars()
            .all(|c| c.is_alphanumeric() || " &'+-:.,()".contains(c)))
    .then(|| label.to_owned())
}
fn lane(role: &str) -> Option<&'static str> {
    Some(["top", "jungle", "middle", "bottom", "support"][ROLES.iter().position(|x| *x == role)?])
}
fn priority(labels: impl Iterator<Item = String>) -> Vec<String> {
    let v: Vec<_> = labels.take(3).collect();
    if ["Q", "W", "E"].iter().all(|k| v.iter().any(|x| x == k)) {
        v
    } else {
        vec![]
    }
}
fn lol(doc: &Html, s: &mut Snapshot, h: &str, body: &str) -> Option<()> {
    let lane = lane(&s.role)?;
    let c = &s.champion;
    if h != format!("{c} Build, Runes & Counters for {lane} {c}")
        || !body.contains(&format!(
            "EMERALD+ Patch {} Ranked Solo/Duo GLOBAL",
            s.patch
        ))
    {
        return None;
    }
    s.cohort = "Emerald+ · ranked solo/duo · global · all opponents".into();
    s.baseline = body
        .split_once("Average Emerald+ Win Rate: ")?
        .1
        .split_once('%')?
        .0
        .trim()
        .parse()
        .ok()
        .filter(|v| (0.0..=100.0).contains(v));
    s.games = body
        .split_once(" Games ")
        .and_then(|p| p.0.split_whitespace().last()?.replace(',', "").parse().ok())
        .filter(|n| *n > 0);
    let imgs = select("img[src]");
    for el in doc.select(&select("div,span")) {
        let Some(label) = el
            .children()
            .find_map(|x| x.value().as_text())
            .map(|t| t.trim())
        else {
            continue;
        };
        let Some(parent) = el.parent().and_then(ElementRef::wrap) else {
            continue;
        };
        let icons = |dir: &'static str| {
            parent
                .select(&imgs)
                .filter(move |i| i.attr("src").is_some_and(|x| x.contains(dir)))
                .filter_map(icon)
        };
        match label {
            "Core Build" if s.core.is_empty() => s.core = icons("/item64/").take(3).collect(),
            "Skill Priority" if s.skills.is_empty() => {
                s.skills = priority(icons("/skill").filter_map(|x| {
                    Some(
                        x.strip_prefix(&format!("{c} "))?
                            .strip_suffix(" Skill")?
                            .to_owned(),
                    )
                }))
            }
            _ => {}
        }
    }
    for img in doc.select(&imgs) {
        let src = img.attr("src")?;
        let class = img.attr("class").unwrap_or_default();
        if class.contains("grayscale") || class.contains("opacity-") {
            continue;
        }
        if src.contains("/rune68/")
            && s.runes.len() < 6
            && let Some(x) = icon(img)
        {
            s.runes.push(x)
        }
        if src.contains("/spell64/")
            && s.spells.len() < 2
            && let Some(x) = icon(img)
        {
            s.spells.push(x)
        }
    }
    for a in doc.select(&select("a[href]")) {
        let href = a.attr("href")?;
        if href.contains("/vs/")
            && href.contains(&format!("?lane={lane}&vslane={lane}"))
            && let Some(champ) = catalog::champion(&text(a))
            && !s.matchups.contains(&champ.name)
        {
            s.matchups.push(champ.name.clone());
            if s.matchups.len() == 12 {
                break;
            }
        }
    }
    (s.core.len() == 3).then_some(())
}
fn specialist(doc: &Html, s: &mut Snapshot, h: &str, body: &str) -> Option<()> {
    let role = match s.role.as_str() {
        "Middle" => "Mid",
        "Bottom" => "Bot",
        x => x,
    };
    if h != format!("{} Build", s.champion)
        || ![role, &s.role]
            .iter()
            .any(|r| body.contains(&format!("{h} {r}, Masters+ ")))
        || !body.contains(&format!("Region: All Major vs All VODs {} ", s.patch))
    {
        return None;
    }
    s.cohort = "Masters+ specialists · all major regions · all opponents · queue unknown".into();
    let mut section = 0;
    for el in doc.select(&select("h2,h3,h4,img")) {
        if el.value().name() != "img" {
            let t = text(el);
            section = if t.ends_with("Build Path") {
                1
            } else if t.ends_with("Runes") {
                2
            } else if t.ends_with("Spells") {
                3
            } else {
                0
            };
            continue;
        }
        let Some(x) = icon(el) else { continue };
        let src = el.attr("src").unwrap_or_default().to_ascii_lowercase();
        let dst = match section {
            1 if src.contains("item") => &mut s.core,
            2 if src.contains("rune") || src.contains("perk") => &mut s.runes,
            3 if (src.contains("spell") || src.contains("summoner")) && s.spells.len() < 2 => {
                &mut s.spells
            }
            _ => continue,
        };
        if dst.len() < 6 && !dst.contains(&x) {
            dst.push(x)
        }
    }
    if let Some((_, p)) = body.split_once("Skill Priority ") {
        s.skills = priority(p.split_whitespace().map(str::to_owned))
    }
    (!s.core.is_empty() || !s.runes.is_empty() || !s.skills.is_empty()).then_some(())
}
fn riot(doc: &Html, s: &mut Snapshot, h: &str) -> Option<()> {
    let patch = public_patch(&s.patch)?;
    if h != format!("League of Legends Patch {patch} Notes") && h != format!("Patch {patch} Notes")
    {
        return None;
    }
    s.cohort = format!("Official notes · {patch}");
    let mut mid = false;
    let mut date = String::new();
    let mut relevant = false;
    let mut found = false;
    for el in doc.select(&select("h2,h3,h4,li")) {
        let line = text(el);
        let lower = line.to_lowercase();
        match el.value().name() {
            "h2" => {
                found |= lower == "champions";
                mid = lower.contains("mid-patch") || lower.contains("hotfix");
                relevant = false;
                date.clear();
            }
            "h3" | "h4" if mid && line.chars().any(|c| c.is_ascii_digit()) && line.len() < 70 => {
                date = line;
                relevant = false;
            }
            "h3" | "h4" if catalog::champion(&line).is_some() => relevant = line == s.champion,
            "h3" => relevant = false,
            "li" if (relevant || (mid && lower.contains(&s.champion.to_lowercase())))
                && line.len() <= 240
                && line.chars().all(|c| !c.is_control()) =>
            {
                s.changes.push(if mid {
                    format!("Mid-patch {date} · {line}")
                } else {
                    line
                });
                if s.changes.len() == 8 {
                    break;
                }
            }
            _ => {}
        }
    }
    (found || !s.changes.is_empty()).then_some(())
}
fn parse(html: &str, mut s: Snapshot) -> Option<Snapshot> {
    let doc = Html::parse_document(html);
    let mut headings = doc
        .select(&select("h1"))
        .map(text)
        .filter(|t| s.source != "LoLalytics" || t.contains("Build, Runes & Counters"))
        .collect::<Vec<_>>();
    if headings.len() != 1 {
        return None;
    }
    let h = headings.pop()?;
    match s.source.as_str() {
        "OneTricks" => specialist(&doc, &mut s, &h, &visible(&doc))?,
        "LoLalytics" => lol(&doc, &mut s, &h, &visible(&doc))?,
        "Riot" => riot(&doc, &mut s, &h)?,
        _ => return None,
    }
    Some(s)
}
pub fn now() -> u64 {
    std::time::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_secs()
}
fn retry(value: &str, at: u64) -> Option<u64> {
    value
        .trim()
        .parse::<u64>()
        .ok()
        .map(|secs| at.saturating_add(secs))
        .or_else(|| {
            let t = jiff::fmt::rfc2822::parse(value).ok()?;
            t.timestamp().as_second().try_into().ok()
        })
}
fn fetch(
    client: &reqwest::Client,
    url: &str,
    next: &mut u64,
    stop: &impl Fn() -> bool,
) -> Result<String> {
    ensure!(!stop());
    interruptible(stop, async {
        let mut res = client.get(url).send().await?;
        if let Some(t) = res
            .headers()
            .get("Retry-After")
            .and_then(|h| retry(h.to_str().ok()?, now()))
        {
            *next = (*next).max(t)
        }
        ensure!(
            res.status().is_success()
                && res
                    .headers()
                    .get("Content-Type")
                    .is_some_and(|v| v.as_bytes().starts_with(b"text/html"))
        );
        let mut buf = vec![];
        while let Some(block) = res.chunk().await? {
            ensure!(!stop() && buf.len() + block.len() <= 4 * 1024 * 1024);
            buf.extend_from_slice(&block);
        }
        Ok(String::from_utf8(buf)?)
    })
}
fn notes(index: &str, patch: &str) -> Option<String> {
    let expected = format!(
        "/en-gb/news/game-updates/league-of-legends-patch-{}-notes",
        public_patch(patch)?.replace('.', "-")
    );
    Html::parse_document(index)
        .select(&select("a[href]"))
        .any(|a| {
            a.attr("href")
                .is_some_and(|v| v.trim_end_matches('/') == expected)
        })
        .then(|| format!("https://www.leagueoflegends.com{expected}/"))
}
impl Snapshot {
    pub fn matches(&self, m: &Match, source: &str) -> bool {
        self.parser == VERSION
            && self.source == source
            && self.champion == m.id.champ
            && self.role == m.role
            && Some(&self.patch) == m.id.patch.as_ref()
    }
    // Pass only a fixed vocabulary to inference. A later hotfix may not
    // have applied to this match, so never use it as decision evidence.
    pub fn patch_topics(&self) -> Vec<&'static str> {
        if self.source != "Riot" || self.old() {
            return vec![];
        }
        [
            "damage", "cooldown", "armor", "health", "mana", "duration", "range", "speed", "shield",
        ]
        .into_iter()
        .filter(|key| {
            self.changes
                .iter()
                .filter(|line| !line.starts_with("Mid-patch"))
                .any(|line| {
                    line.split(|c: char| !c.is_ascii_alphabetic())
                        .any(|w| w.eq_ignore_ascii_case(key))
                })
        })
        .collect()
    }
    pub fn old(&self) -> bool {
        self.stale || now().saturating_sub(self.at) > 86400 || self.at > now()
    }
}
impl Cache {
    pub fn find(&self, m: &Match, source: &str) -> Option<&Snapshot> {
        self.entries.iter().rev().find(|e| e.matches(m, source))
    }
    fn insert(&mut self, s: Snapshot) {
        self.entries.push(s);
        if self.entries.len() > 120 {
            self.entries.remove(0);
        }
    }
    // Only read a user-exported DOM. Never execute page scripts or follow embedded links.
    pub fn import(&mut self, m: &Match) -> Result<()> {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
        };
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(config::data().join("OneTricks.html"))?;
        let meta = file.metadata()?;
        const LIMIT: u64 = 4 * 1024 * 1024;
        ensure!(
            meta.is_file()
                && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
                && meta.len() <= LIMIT
        );
        let mut html = String::new();
        file.take(LIMIT + 1).read_to_string(&mut html)?;
        ensure!(html.len() <= LIMIT as usize);
        let champ = catalog::champion(&m.id.champ).context("champion")?;
        lane(&m.role).context("role")?;
        self.insert(
            parse(
                &html,
                Snapshot {
                    source: "OneTricks".into(),
                    url: format!("https://www.onetricks.gg/champions/builds/{}", champ.id),
                    champion: m.id.champ.clone(),
                    role: m.role.clone(),
                    patch: m.id.patch.clone().context("patch")?,
                    at: meta
                        .modified()?
                        .duration_since(std::time::UNIX_EPOCH)?
                        .as_secs(),
                    imported: true,
                    parser: VERSION,
                    ..Default::default()
                },
            )
            .context("layout")?,
        );
        Ok(())
    }
    pub fn refresh(&mut self, m: &Match, stop: &impl Fn() -> bool) -> Result<()> {
        let champ = catalog::champion(&m.id.champ).context("champion")?;
        let lane = lane(&m.role).context("role")?;
        let patch = m.id.patch.clone().context("patch")?;
        let client = reqwest::Client::builder()
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .user_agent("RiftClips/2.0 (public coaching references)")
            .build()?;
        for source in SOURCES {
            if stop() {
                break;
            }
            if self.find(m, source).is_some_and(|s| !s.old())
                || self.next.get(source).is_some_and(|n| *n > now())
            {
                continue;
            }
            let mut next = now() + 300;
            let result = (|| -> Result<Snapshot> {
                let url = match source {
                    "OneTricks" => {
                        format!("https://www.onetricks.gg/champions/builds/{}", champ.id)
                    }
                    "LoLalytics" => format!(
                        "https://lolalytics.com/lol/{}/build/?lane={lane}",
                        champ.id.to_lowercase()
                    ),
                    _ => {
                        let index = fetch(&client, RIOT, &mut next, stop)?;
                        notes(&index, &patch).context("archive")?
                    }
                };
                let html = fetch(&client, &url, &mut next, stop)?;
                ensure!(!stop());
                parse(
                    &html,
                    Snapshot {
                        source: source.into(),
                        url,
                        patch: patch.clone(),
                        role: m.role.clone(),
                        champion: m.id.champ.clone(),
                        at: now(),
                        parser: VERSION,
                        ..Default::default()
                    },
                )
                .context("layout")
            })();
            if let Ok(snapshot) = result {
                self.insert(snapshot);
                self.failures.remove(source);
            } else {
                let n = self.failures.entry(source.into()).or_default();
                *n = n.saturating_add(1).min(8);
                next = next.max(now() + 300 * (1 << *n));
                if let Some(old) = self.entries.iter_mut().rev().find(|s| s.matches(m, source)) {
                    old.stale = true
                }
            }
            self.next.insert(source.into(), next);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
