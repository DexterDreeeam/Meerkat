use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcRequest {
    pub id:  u64,
    pub cmd: IpcCommand,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcCommand {
    Ping,
    Stop,
    Enlist  { path: String },
    Status,
    Search  { query: String, limit: usize },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcResponse {
    pub id:     u64,
    pub result: Result<serde_json::Value, String>,
}

impl IpcResponse {
    pub fn ok(id: u64, value: serde_json::Value) -> Self {
        Self { id, result: Ok(value) }
    }
    pub fn err(id: u64, msg: impl Into<String>) -> Self {
        Self { id, result: Err(msg.into()) }
    }
}
