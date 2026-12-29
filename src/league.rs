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
    const LIMIT: u64 = 4 * 1024 * 1024;
    response.take(LIMIT + 1).read_to_end(&mut buf)?;
    ensure!(buf.len() <= LIMIT as usize, "League response too large");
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
    let data = json(http.get("https://127.0.0.1:2999/liveclientdata/allgamedata"))?;
    normalize(data)
}

// Accept casing changes only for known fields. Reject ambiguous identities and
// invalid clocks before they can reset a running tracker.
fn normalize(mut data: Value) -> Result<Value> {
    ensure!(
        data["gameData"]["gameTime"]
            .as_f64()
            .is_some_and(|t| (0.0..86400.).contains(&t))
            && data["activePlayer"].is_object()
            && data["allPlayers"]
                .as_array()
                .is_some_and(|p| (1..=64).contains(&p.len())),
        "Unsupported League snapshot"
    );
    fn alias(value: &mut Value, key: &str, alt: &str) {
        if let Some(map) = value.as_object_mut()
            && !map.contains_key(key)
            && let Some(v) = map.remove(alt)
        {
            map.insert(key.into(), v);
        }
    }
    alias(&mut data["activePlayer"], "riotId", "riotID");
    for player in data["allPlayers"]
        .as_array_mut()
        .context("Missing roster")?
    {
        alias(player, "riotId", "riotID");
    }
    let container = data.get_mut("events").context("Missing League events")?;
    alias(container, "Events", "events");
    let events = container
        .get_mut("Events")
        .and_then(Value::as_array_mut)
        .context("Unsupported League events")?;
    ensure!(events.len() <= 16384, "Too many League events");
    for event in events.iter_mut() {
        alias(event, "EventID", "eventId");
        alias(event, "EventName", "eventName");
        alias(event, "EventTime", "eventTime");
        ensure!(
            event["EventID"].is_u64() && event["EventName"].is_string(),
            "Unsupported League event"
        );
    }
    events.sort_by_key(|e| e["EventID"].as_u64());
    Ok(data)
}

#[test]
fn patch_variations_and_invalid_snapshots() {
    use serde_json::json;
    let mut data = json!({"activePlayer":{"riotID":"test"},"allPlayers":[{"riotID":"test"}],"gameData":{"gameTime":23},"events":{"events":[{"EventID":3,"EventName":"Ace"},{"eventId":1,"eventName":"GameStart","eventTime":0}]}});
    let v = normalize(data.clone()).unwrap();
    assert_eq!(v["events"]["Events"][0]["EventName"], "GameStart");
    assert_eq!(v["allPlayers"][0]["riotId"], "test");
    for invalid in [
        json!(null),
        json!([]),
        json!("offline"),
        json!(false),
        json!({"Events":{}}),
    ] {
        data["events"] = invalid;
        assert!(normalize(data.clone()).is_err());
    }
    data.as_object_mut().unwrap().remove("events");
    assert!(normalize(data).is_err());
    assert!(normalize(Value::Null).is_err());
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
    json(local_request(http, s, path)?)
}

fn local_request(http: &Client, s: &Settings, path: &str) -> Result<RequestBuilder> {
    let lock = std::fs::read_to_string(s.league.join("lockfile"))?;
    let parts = lock.trim().split(':').collect::<Vec<_>>();
    ensure!(
        parts.len() == 5 && parts[0] == "LeagueClient" && parts[4] == "https",
        "Invalid League lockfile"
    );
    let port = parts[2].parse::<u16>()?;
    Ok(http
        .get(format!("https://127.0.0.1:{port}{path}"))
        .basic_auth("riot", Some(parts[3])))
}
pub fn queue(http: &Client, s: &Settings) -> Result<u64> {
    let session = lcu(http, s, "/lol-gameflow/v1/session")?;
    crate::catalog::queue_id(&session["gameData"]).context("No queue")
}

pub fn profile_icon(http: &Client, s: &Settings, id: u32) -> Result<Vec<u8>> {
    let path = format!("/lol-game-data/assets/v1/profile-icons/{id}.png");
    let response = local_request(http, s, &path)?.send()?;
    ensure!(response.status().is_success(), "Icon unavailable");
    let mut bytes = Vec::new();
    const LIMIT: u64 = 1024 * 1024;
    response.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= LIMIT as usize, "Icon too large");
    thumbnail(&bytes)
}

fn thumbnail(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(16 * 1024 * 1024);
    reader.limits(limits);
    let side = crate::rank::accounts::SIDE as u32;
    Ok(reader
        .decode()?
        .thumbnail_exact(side, side)
        .into_rgba8()
        .into_raw())
}

#[test]
fn account_icons_are_bounded_png_thumbnails() {
    assert!(thumbnail(b"invalid").is_err());
    for side in [64, 1025] {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(side, side)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let icon = thumbnail(png.get_ref());
        if side == 64 {
            assert_eq!(icon.unwrap().len(), crate::rank::accounts::SIDE.pow(2) * 4)
        } else {
            assert!(icon.is_err())
        }
    }
}
