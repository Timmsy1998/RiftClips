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
pub fn game_stats(http: &Client) -> Result<Value> {
    json(
        http.get("https://127.0.0.1:2999/liveclientdata/gamestats")
            .timeout(Duration::from_millis(400)),
    )
}

pub fn game_events(http: &Client, start: u64) -> Result<Value> {
    json(
        http.get("https://127.0.0.1:2999/liveclientdata/eventdata")
            .query(&[("eventID", start)])
            .timeout(Duration::from_millis(400)),
    )
}

pub fn live(http: &Client) -> Result<Value> {
    json(http.get("https://127.0.0.1:2999/liveclientdata/allgamedata"))
}

pub fn rank_data(http: &Client, s: &Settings, path: &str) -> Result<Value> {
    match path {
        "/liveclientdata/playerlist" => {
            json(http.get("https://127.0.0.1:2999/liveclientdata/playerlist"))
        }
        _ => lcu(http, s, path),
    }
}

pub(crate) fn lcu(http: &Client, s: &Settings, path: &str) -> Result<Value> {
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
