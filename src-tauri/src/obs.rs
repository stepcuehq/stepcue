//! A minimal obs-websocket v5 client: connect, authenticate, send requests.
//!
//! Protocol: https://github.com/obsproject/obs-websocket/blob/master/docs/generated/protocol.md

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::{connect_async, tungstenite::Message, MaybeTlsStream, WebSocketStream};

const TIMEOUT: Duration = Duration::from_secs(4);

pub struct Obs {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
    next_id: u64,
}

/// The `authentication` string obs-websocket expects for a password, salt and challenge.
pub fn auth_string(password: &str, salt: &str, challenge: &str) -> String {
    let secret = B64.encode(Sha256::digest(format!("{password}{salt}").as_bytes()));
    B64.encode(Sha256::digest(format!("{secret}{challenge}").as_bytes()))
}

impl Obs {
    pub async fn connect(host: &str, port: u16, password: &str) -> Result<Obs, String> {
        let url = format!("ws://{host}:{port}");
        let (ws, _) = timeout(TIMEOUT, connect_async(url.as_str()))
            .await
            .map_err(|_| format!("OBS did not answer at {url}"))?
            .map_err(|e| {
                format!("Could not reach OBS at {url} ({e}). In OBS, open Tools > WebSocket Server Settings and enable the server.")
            })?;
        let mut obs = Obs { ws, next_id: 1 };

        let hello = obs.recv_op(0).await?;
        let mut identify = json!({ "rpcVersion": 1, "eventSubscriptions": 0 });
        if let Some(auth) = hello["d"].get("authentication") {
            if password.is_empty() {
                return Err("OBS asks for a WebSocket password: add it in StepCue's settings".into());
            }
            let salt = auth["salt"].as_str().unwrap_or_default();
            let challenge = auth["challenge"].as_str().unwrap_or_default();
            identify["authentication"] = json!(auth_string(password, salt, challenge));
        }
        obs.send(json!({ "op": 1, "d": identify })).await?;
        obs.recv_op(2)
            .await
            .map_err(|e| if e.contains("closed") { "OBS rejected the WebSocket password".to_string() } else { e })?;
        Ok(obs)
    }

    /// Sends a request and returns its `responseData` (or `{}`), or OBS's error comment.
    pub async fn request(&mut self, request_type: &str, data: Value) -> Result<Value, String> {
        let id = self.next_id.to_string();
        self.next_id += 1;
        self.send(json!({ "op": 6, "d": { "requestType": request_type, "requestId": id, "requestData": data } }))
            .await?;
        loop {
            let msg = self.recv_op(7).await?;
            let d = &msg["d"];
            if d["requestId"].as_str() != Some(id.as_str()) {
                continue;
            }
            let status = &d["requestStatus"];
            if status["result"].as_bool() == Some(true) {
                return Ok(d.get("responseData").cloned().unwrap_or_else(|| json!({})));
            }
            let comment = status["comment"].as_str().unwrap_or("no details");
            return Err(format!("OBS refused {request_type}: {comment} (code {})", status["code"]));
        }
    }

    async fn send(&mut self, v: Value) -> Result<(), String> {
        self.ws.send(Message::Text(v.to_string().into())).await.map_err(|e| format!("OBS connection lost: {e}"))
    }

    /// Waits for the next message with the given opcode, skipping events and other messages.
    async fn recv_op(&mut self, op: u64) -> Result<Value, String> {
        loop {
            let msg = timeout(TIMEOUT, self.ws.next())
                .await
                .map_err(|_| "OBS took too long to answer".to_string())?
                .ok_or_else(|| "OBS closed the connection".to_string())?
                .map_err(|e| format!("OBS connection lost: {e}"))?;
            let text = match msg {
                Message::Text(t) => t.to_string(),
                Message::Close(_) => return Err("OBS closed the connection".into()),
                _ => continue,
            };
            let v: Value = serde_json::from_str(&text).map_err(|e| format!("Unreadable message from OBS: {e}"))?;
            if v["op"].as_u64() == Some(op) {
                return Ok(v);
            }
        }
    }
}

/// Reads the program scene name from a GetCurrentProgramScene response (old and new field names).
pub fn scene_name(v: &Value) -> Option<String> {
    v.get("sceneName").or_else(|| v.get("currentProgramSceneName")).and_then(Value::as_str).map(str::to_string)
}

/// Parses an OBS timecode like `00:01:05.250` into whole seconds.
pub fn timecode_secs(tc: &str) -> Option<u64> {
    let main = tc.split('.').next()?;
    let mut total = 0u64;
    for part in main.split(':') {
        total = total * 60 + part.parse::<u64>().ok()?;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_matches_the_protocol_example() {
        // Values from the obs-websocket protocol documentation's authentication example.
        let auth = auth_string(
            "supersecretpassword",
            "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=",
            "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=",
        );
        assert_eq!(auth, "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4=");
    }

    #[test]
    fn timecodes() {
        assert_eq!(timecode_secs("00:01:05.250"), Some(65));
        assert_eq!(timecode_secs("01:00:00.000"), Some(3600));
        assert_eq!(timecode_secs("bad"), None);
    }

    #[test]
    fn scene_names_old_and_new() {
        assert_eq!(scene_name(&json!({"sceneName": "Code"})).as_deref(), Some("Code"));
        assert_eq!(scene_name(&json!({"currentProgramSceneName": "Face"})).as_deref(), Some("Face"));
    }
}
