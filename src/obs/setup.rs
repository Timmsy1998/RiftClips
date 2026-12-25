//! Explicit OBS setup commands. Never replace an existing profile, scene or input.
use super::Obs;
use crate::overlay::URL;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

const NAME: &str = "RiftClips";
const GAME: &str = "RiftClips League";
const RANK: &str = "RiftClips Rank";

fn names(list: &Value, field: &str, key: &str, name: &str) -> Result<bool> {
    Ok(list[field]
        .as_array()
        .context("Missing OBS list")?
        .iter()
        .any(|v| v[key] == name))
}

impl Obs {
    fn require_idle(&mut self) -> Result<()> {
        for request in [
            "GetStreamStatus",
            "GetRecordStatus",
            "GetVirtualCamStatus",
            "GetReplayBufferStatus",
        ] {
            ensure!(
                self.request(request)?["outputActive"] == false,
                "Stop streaming, recording, virtual camera and Replay Buffer before OBS setup."
            );
        }
        Ok(())
    }

    fn check_rank_input(&mut self, inputs: &Value) -> Result<bool> {
        if !names(inputs, "inputs", "inputName", RANK)? {
            return Ok(false);
        }
        let input = self.request_data("GetInputSettings", json!({"inputName":RANK}))?;
        let settings = &input["inputSettings"];
        ensure!(
            input["inputKind"] == "browser_source"
                && settings["url"] == URL
                && settings["is_local_file"] != true,
            "Rename the conflicting RiftClips Rank source in OBS first."
        );
        Ok(true)
    }

    fn insert_rank(&mut self, scene: &str, exists: bool) -> Result<()> {
        if exists {
            self.request_data(
                "CreateSceneItem",
                json!({"sceneName":scene,"sourceName":RANK,"sceneItemEnabled":true}),
            )?;
        } else {
            self.request_data(
                "CreateInput",
                json!({
                    "sceneName":scene, "inputName":RANK, "inputKind":"browser_source",
                    "sceneItemEnabled":true,
                    "inputSettings":{
                        "url":URL, "width":460, "height":128,
                        "is_local_file":false, "restart_when_active":true
                    }
                }),
            )?;
        }
        Ok(())
    }

    pub fn add_rank(&mut self) -> Result<&'static str> {
        self.require_idle()?;
        let current = self.request("GetCurrentProgramScene")?;
        let scene = current["currentProgramSceneName"]
            .as_str()
            .context("Select an OBS scene first")?;
        let inputs = self.request("GetInputList")?;
        let exists = self.check_rank_input(&inputs)?;
        let items = self.request_data("GetSceneItemList", json!({"sceneName":scene}))?;
        if names(&items, "sceneItems", "sourceName", RANK)? {
            ensure!(exists, "Rename the conflicting scene item first.");
            return Ok("RiftClips Rank is already in the current scene.");
        }
        self.insert_rank(scene, exists)?;
        Ok("Rank added to the current OBS scene.")
    }

    pub fn setup(&mut self, rank: bool) -> Result<&'static str> {
        self.require_idle()?;
        let profiles = self.request("GetProfileList")?;
        let scenes = self.request("GetSceneList")?;
        let inputs = self.request("GetInputList")?;
        ensure!(
            !profiles["profiles"]
                .as_array()
                .context("Missing OBS profiles")?
                .iter()
                .any(|v| v == NAME)
                && !names(&scenes, "scenes", "sceneName", NAME)?
                && !names(&scenes, "scenes", "sceneName", GAME)?
                && !names(&inputs, "inputs", "inputName", NAME)?
                && !names(&inputs, "inputs", "inputName", GAME)?,
            "RiftClips profile, scene or League source already exists. Check OBS before trying again."
        );
        let existing = rank && self.check_rank_input(&inputs)?;
        let kinds = self.request("GetInputKindList")?;
        let kinds = kinds["inputKinds"]
            .as_array()
            .context("Missing OBS input types")?;
        ensure!(
            kinds.iter().any(|v| v == "window_capture")
                && (!rank || kinds.iter().any(|v| v == "browser_source")),
            "Install OBS window and browser capture support."
        );
        self.request_data("CreateProfile", json!({"profileName":NAME}))?;
        // SetProfileParameter is scoped to the active profile, not a named one.
        for (category, key, value) in [
            ("Output", "Mode", "Simple"),
            ("SimpleOutput", "RecQuality", "Small"),
            ("SimpleOutput", "RecRBTime", "90"),
            ("SimpleOutput", "RecRBSize", "512"),
            ("SimpleOutput", "RecRB", "true"),
        ] {
            ensure!(
                self.request("GetProfileList")?["currentProfileName"] == NAME,
                "Profile changed. Setup stopped. Inspect OBS."
            );
            self.request_data(
                "SetProfileParameter",
                json!({"parameterCategory":category,"parameterName":key,"parameterValue":value}),
            )?;
        }
        let video = self.request("GetVideoSettings")?;
        let width = video["baseWidth"]
            .as_u64()
            .context("Missing OBS canvas width")?;
        let height = video["baseHeight"]
            .as_u64()
            .context("Missing OBS canvas height")?;
        self.request_data("CreateScene", json!({"sceneName":NAME}))?;
        // Windows Graphics Capture, match executable if the title changes.
        let game = self.request_data(
            "CreateInput",
            json!({
                "sceneName":NAME, "inputName":GAME, "inputKind":"window_capture",
                "sceneItemEnabled":true,
                "inputSettings":{
                    "window":"League of Legends (TM) Client:RiotWindowClass:League of Legends.exe",
                    "method":2, "priority":2, "capture_audio":true, "client_area":true
                }
            }),
        )?;
        let id = game["sceneItemId"]
            .as_i64()
            .context("OBS did not create the game source")?;
        self.request_data(
            "SetSceneItemTransform",
            json!({
                "sceneName":NAME, "sceneItemId":id,
                "sceneItemTransform":{
                    "boundsType":"OBS_BOUNDS_SCALE_INNER", "boundsWidth":width,
                    "boundsHeight":height, "positionX":0, "positionY":0, "alignment":5
                }
            }),
        )?;
        if rank {
            self.insert_rank(NAME, existing)?;
        }
        self.request_data("SetCurrentProgramScene", json!({"sceneName":NAME}))?;
        Ok(
            "Restart OBS to apply Replay Buffer settings. Check the League preview and audio mixer before recording.",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::obs::{read, send};
    use std::{
        net::{TcpListener, TcpStream},
        time::{Duration, Instant},
    };

    fn simulate(
        mut respond: impl FnMut(&str, &Value) -> Value + Send + 'static,
        action: impl FnOnce(&mut Obs) -> Result<&'static str>,
    ) -> Result<&'static str> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let server = std::thread::spawn(move || {
            let mut ws = tungstenite::accept(listener.accept().unwrap().0).unwrap();
            while let Ok(request) = read(&mut ws, Instant::now() + Duration::from_secs(3)) {
                let d = &request["d"];
                let kind = d["requestType"].as_str().unwrap();
                let data = respond(kind, &d["requestData"]);
                let status = if kind == "GetReplayBufferStatus" && data.is_null() {
                    json!({"result":false,"code":604,"comment":"Replay buffer is not available."})
                } else {
                    json!({"result":true})
                };
                send(&mut ws,json!({"op":7,"d":{"requestId":d["requestId"],"requestStatus":status,"responseData":data}})).unwrap();
            }
        });
        let stream = TcpStream::connect(addr)?;
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        let (ws, _) = tungstenite::client(format!("ws://{addr}"), stream).unwrap();
        let result = action(&mut Obs {
            ws,
            seq: 0,
            interrupted: false,
        });
        server.join().unwrap();
        result
    }

    #[test]
    fn avoid_live_changes_and_unrelated_sources() {
        assert!(
            simulate(
                |kind, _| {
                    assert_eq!(kind, "GetStreamStatus");
                    json!({"outputActive":true})
                },
                |obs| obs.setup(false)
            )
            .is_err()
        );
        assert!(
            simulate(
                |kind, _| match kind {
                    "GetCurrentProgramScene" => json!({"currentProgramSceneName":"Current"}),
                    "GetInputList" => json!({"inputs":[{"inputName":RANK}]}),
                    "GetInputSettings" =>
                        json!({"inputKind":"browser_source","inputSettings":{"url":"about:blank"}}),
                    k if k.ends_with("Status") => json!({"outputActive":false}),
                    _ => panic!("unexpected {kind}"),
                },
                Obs::add_rank
            )
            .is_err()
        );
    }

    #[test]
    fn setup_fresh_profile_and_scene() {
        let mut created = false;
        let mut enabled = false;
        let mut game = false;
        let mut rank = false;
        simulate(
            move |kind, data| {
                match kind {
                    "GetReplayBufferStatus" => return Value::Null,
                    k if k.ends_with("Status") => return json!({"outputActive": false}),
                    "GetProfileList" => {
                        let current = if created { NAME } else { "Other" };
                        return json!({"profiles": [], "currentProfileName": current});
                    }
                    "GetSceneList" => return json!({"scenes": []}),
                    "GetInputList" => return json!({"inputs": []}),
                    "GetInputKindList" => {
                        return json!({"inputKinds": ["browser_source", "window_capture"]});
                    }
                    "CreateProfile" => {
                        assert_eq!(data["profileName"], NAME);
                        created = true;
                    }
                    "SetProfileParameter" => {
                        assert!(created);
                        if data["parameterName"] == "RecRB" {
                            enabled = data["parameterValue"] == "true";
                        }
                    }
                    "GetVideoSettings" => return json!({"baseWidth": 1920, "baseHeight": 1080}),
                    "CreateScene" => assert!(enabled),
                    "CreateInput" if data["inputName"] == GAME => {
                        assert_eq!(data["inputSettings"]["capture_audio"], true);
                        game = true;
                        return json!({"sceneItemId": 7});
                    }
                    "SetSceneItemTransform" => assert_eq!(data["sceneItemId"], 7),
                    "CreateInput" => {
                        assert!(game);
                        assert_eq!(data["inputSettings"]["url"], URL);
                        rank = true;
                    }
                    "SetCurrentProgramScene" => assert!(rank),
                    _ => panic!("unexpected {kind}"),
                }
                json!({})
            },
            |obs| obs.setup(true),
        )
        .unwrap();
    }
}
