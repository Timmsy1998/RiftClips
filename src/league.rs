use crate::config::Settings;
use anyhow::{Context, Result, ensure};
use reqwest::{
    Certificate,
    blocking::{Client, RequestBuilder},
    redirect::Policy,
};
use serde_json::Value;
use std::{io::Read, time::Duration};

pub fn client() -> Result<Client> {
    Ok(Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_millis(1500))
        .tls_built_in_root_certs(false)
        .add_root_certificate(Certificate::from_pem(include_bytes!(
            "../assets/riotgames.pem"
        ))?)
        .build()?)
}
fn json(req: RequestBuilder) -> Result<Value> {
    let response = req.send()?;
    ensure!(response.status().is_success(), "League unavailable");
    let mut buf = Vec::new();
    response.take(4 * 1024 * 1024).read_to_end(&mut buf)?;
    Ok(serde_json::from_slice(&buf)?)
}
pub fn live(http: &Client) -> Result<Value> {
    json(http.get("https://127.0.0.1:2999/liveclientdata/allgamedata"))
}

fn lcu(http: &Client, s: &Settings, path: &str) -> Result<Value> {
    let lock = std::fs::read_to_string(s.league.join("lockfile"))?;
    let parts = lock.trim().split(':').collect::<Vec<_>>();
    ensure!(
        parts.len() == 5 && parts[0] == "LeagueClient" && parts[4] == "https",
        "Invalid League lockfile"
    );
    let port = parts[2].parse::<u16>()?;
    json(
        http.get(format!("https://127.0.0.1:{port}{path}"))
            .basic_auth("riot", Some(parts[3])),
    )
}
pub fn queue(http: &Client, s: &Settings) -> Result<u64> {
    let session = lcu(http, s, "/lol-gameflow/v1/session")?;
    crate::catalog::queue_id(&session["gameData"]).context("No queue")
}
// OBS reads this plain text directly. No listener or session token in the overlay.
pub fn rank(http: &Client, s: &Settings) -> Result<String> {
    let flex = queue(http, s)? == 440;
    let (key, label) = if flex {
        ("RANKED_FLEX_SR", "Flex")
    } else {
        ("RANKED_SOLO_5x5", "Solo/Duo")
    };
    let stats = lcu(http, s, "/lol-ranked/v1/current-ranked-stats")?;
    let q = stats["queueMap"]
        .get(key)
        .or_else(|| {
            stats["queues"]
                .as_array()?
                .iter()
                .find(|q| q["queueType"] == key)
        })
        .context("No rank")?;
    let tier = q["tier"].as_str().context("No tier")?;
    ensure!(
        matches!(
            tier,
            "IRON"
                | "BRONZE"
                | "SILVER"
                | "GOLD"
                | "PLATINUM"
                | "EMERALD"
                | "DIAMOND"
                | "MASTER"
                | "GRANDMASTER"
                | "CHALLENGER"
                | "UNRANKED"
        ),
        "Unknown rank"
    );
    if tier == "UNRANKED" {
        return Ok(format!("{label}   Unranked"));
    }
    let div = q["division"]
        .as_str()
        .filter(|d| matches!(*d, "I" | "II" | "III" | "IV"))
        .unwrap_or_default();
    let lp = q["leaguePoints"].as_u64().context("Unknown LP")?;
    Ok(format!("{label}   {tier} {div}   {lp} LP"))
}
