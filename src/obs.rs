use crate::config::{credential, local};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    net::{Ipv4Addr, TcpStream},
    path::PathBuf,
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket, protocol::WebSocketConfig};

mod setup;

type Socket = WebSocket<TcpStream>;
fn digest(s: String) -> String {
    STANDARD.encode(Sha256::digest(s))
}
fn read(ws: &mut Socket, end: Instant) -> Result<Value> {
    while Instant::now() < end {
        match ws.read()? {
            Message::Text(t) => return Ok(serde_json::from_str(&t)?),
            Message::Close(_) => bail!("OBS disconnected. Check WebSocket password."),
            _ => {}
        }
    }
    bail!("OBS timed out")
}
fn send(ws: &mut Socket, v: Value) -> Result<()> {
    Ok(ws.send(Message::text(v.to_string()))?)
}

pub struct Obs {
    ws: Socket,
    seq: u32,
    interrupted: bool,
}
impl Obs {
    pub fn connect(port: u16) -> Result<Self> {
        let timeout = Duration::from_secs(3);
        let stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), timeout)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(1024 * 1024))
            .max_frame_size(Some(1024 * 1024));
        let (mut ws, _) = tungstenite::client::client_with_config(
            format!("ws://127.0.0.1:{port}"),
            stream,
            Some(config),
        )
        .map_err(|_| anyhow::anyhow!("WebSocket handshake failed"))?;
        let hello = read(&mut ws, Instant::now() + timeout)?;
        ensure!(hello["op"] == 0, "Unexpected OBS greeting");
        let auth = &hello["d"]["authentication"];
        let salt = auth["salt"].as_str().context("Enable OBS authentication")?;
        let challenge = auth["challenge"]
            .as_str()
            .context("Missing OBS challenge")?;
        let password = credential()?
            .get_password()
            .context("Save OBS password first")?;
        let response = digest(digest(password + salt) + challenge);
        send(
            &mut ws,
            json!({"op":1,"d":{"rpcVersion":1,"eventSubscriptions":64,"authentication":response}}),
        )?;
        ensure!(
            read(&mut ws, Instant::now() + timeout)?["op"] == 2,
            "OBS authentication failed"
        );
        Ok(Self {
            ws,
            seq: 0,
            interrupted: false,
        })
    }
    fn request(&mut self, kind: &str) -> Result<Value> {
        self.request_data(kind, json!({}))
    }
    fn request_data(&mut self, kind: &str, data: Value) -> Result<Value> {
        self.seq += 1;
        let id = self.seq.to_string();
        let saving = kind == "SaveReplayBuffer";
        send(
            &mut self.ws,
            json!({"op":6,"d":{"requestType":kind,"requestId":id,"requestData":data}}),
        )?;
        let end = Instant::now() + Duration::from_secs(20);
        let mut saved = None;
        let mut accepted = false;
        self.ws
            .get_mut()
            .set_read_timeout(Some(Duration::from_secs(if saving { 20 } else { 4 })))?;
        loop {
            let m = read(&mut self.ws, end)?;
            let d = &m["d"];
            if m["op"] == 5
                && d["eventType"] == "ReplayBufferStateChanged"
                && d["eventData"]["outputState"] == "OBS_WEBSOCKET_OUTPUT_STOPPED"
            {
                self.interrupted = true;
            }
            if saving && m["op"] == 5 && d["eventType"] == "ReplayBufferSaved" {
                saved = Some(d["eventData"]["savedReplayPath"].clone());
            }
            if m["op"] == 7 && d["requestId"] == id {
                // OBS returns 604 before a profile enables the replay buffer.
                if kind == "GetReplayBufferStatus"
                    && d["requestStatus"]["code"] == 604
                    && d["requestStatus"]["comment"] == "Replay buffer is not available."
                {
                    return Ok(json!({"outputActive":false,"unavailable":true}));
                }
                ensure!(
                    d["requestStatus"]["result"] == true,
                    "OBS rejected {kind}. Check OBS settings."
                );
                if !saving {
                    return Ok(d["responseData"].clone());
                }
                accepted = true;
            }
            if accepted && let Some(path) = saved {
                return Ok(path);
            }
        }
    }
    pub fn active(&mut self) -> Result<bool> {
        let status = self.request("GetReplayBufferStatus")?;
        ensure!(
            status["unavailable"] != true,
            "Enable Replay Buffer in OBS or create a RiftClips profile."
        );
        status["outputActive"]
            .as_bool()
            .context("Invalid buffer state")
    }
    pub fn start(&mut self) -> Result<()> {
        self.request("StartReplayBuffer")?;
        Ok(())
    }
    pub fn stop(&mut self) -> Result<()> {
        // Drain queued state events before stopping a buffer we started.
        if self.active()? && !self.interrupted {
            self.request("StopReplayBuffer")?;
        }
        Ok(())
    }
    pub fn save(&mut self) -> Result<PathBuf> {
        let path = PathBuf::from(
            self.request("SaveReplayBuffer")?
                .as_str()
                .context("Missing replay path")?,
        );
        ensure!(local(&path)&&path.is_file()&&path.extension().is_some_and(|e|e.eq_ignore_ascii_case("mkv")||e.eq_ignore_ascii_case("mp4")),"Use local MKV or MP4 recording in OBS");
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leave_manually_restarted_buffer_running() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut ws = tungstenite::accept(listener.accept().unwrap().0).unwrap();
            let req = read(&mut ws, Instant::now() + Duration::from_secs(5)).unwrap();
            assert_eq!(req["d"]["requestType"], "GetReplayBufferStatus");
            send(
                &mut ws,
                json!({"op":5,"d":{"eventType":"ReplayBufferStateChanged",
                "eventData":{"outputState":"OBS_WEBSOCKET_OUTPUT_STOPPED"}}}),
            )
            .unwrap();
            send(
                &mut ws,
                json!({"op":7,"d":{"requestId":"1","requestStatus":{"result":true},
                "responseData":{"outputActive":true}}}),
            )
            .unwrap();
            assert!(ws.read().is_err());
        });
        let (ws, _) =
            tungstenite::client(format!("ws://{addr}"), TcpStream::connect(addr).unwrap()).unwrap();
        let mut obs = Obs {
            ws,
            seq: 0,
            interrupted: false,
        };
        obs.stop().unwrap();
        drop(obs);
        server.join().unwrap();
    }
    #[test]
    fn save_needs_both_messages_in_either_order() {
        for reverse in [true, false] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let server = std::thread::spawn(move || {
                let mut ws = tungstenite::accept(listener.accept().unwrap().0).unwrap();
                let request = read(&mut ws, Instant::now() + Duration::from_secs(5)).unwrap();
                let mut messages = [
                    json!({"op":5,"d":{"eventType":"ReplayBufferSaved","eventData":{"savedReplayPath":"clip.mkv"}}}),
                    json!({"op":7,"d":{"requestId":request["d"]["requestId"],"requestStatus":{"result":true}}}),
                ];
                if reverse {
                    messages.reverse();
                }
                for m in messages {
                    send(&mut ws, m).unwrap();
                }
            });
            let (ws, _) =
                tungstenite::client(format!("ws://{addr}"), TcpStream::connect(addr).unwrap())
                    .unwrap();
            let mut obs = Obs {
                ws,
                seq: 0,
                interrupted: false,
            };
            assert_eq!(obs.request("SaveReplayBuffer").unwrap(), "clip.mkv");
            server.join().unwrap();
        }
    }
}
