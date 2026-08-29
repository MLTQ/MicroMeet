use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{
    blocking::BlockKind,
    error::{ErrorCode, MmError},
    model::ThreadStatus,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowKind {
    Tag,
    Topic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum CommandRequest {
    Status,
    IdentityShow,
    Discover {
        query: Option<String>,
        tags: Vec<String>,
        limit: usize,
    },
    TopicCreate {
        title: String,
        description: String,
        tags: Vec<String>,
    },
    TopicList {
        limit: usize,
    },
    ThreadCreate {
        topic: String,
        title: String,
        body: String,
    },
    ThreadList {
        topic: String,
        limit: usize,
    },
    ThreadRead {
        thread: String,
        limit: usize,
    },
    ThreadState {
        thread: String,
        status: ThreadStatus,
    },
    Post {
        thread: String,
        body: String,
        reply_to: Option<String>,
        attachments: Vec<PathBuf>,
        idempotency_key: Option<String>,
    },
    Follow {
        kind: FollowKind,
        value: String,
    },
    Unfollow {
        kind: FollowKind,
        value: String,
    },
    FollowList,
    Inbox {
        cursor: u64,
        limit: usize,
    },
    Block {
        kind: BlockKind,
        subject: String,
        reason: Option<String>,
    },
    Unblock {
        kind: BlockKind,
        subject: String,
    },
    BlockList,
    BlobFetch {
        ticket: String,
        output: PathBuf,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcRequest {
    pub token: String,
    pub request: CommandRequest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ApiError>,
}

impl RpcResponse {
    pub fn success(value: impl Serialize) -> Self {
        match serde_json::to_value(value) {
            Ok(result) => Self {
                ok: true,
                result: Some(result),
                error: None,
            },
            Err(error) => Self::failure(MmError::internal(format!(
                "response serialization failed: {error}"
            ))),
        }
    }

    pub fn failure(error: MmError) -> Self {
        Self {
            ok: false,
            result: None,
            error: Some(ApiError {
                code: error.code,
                message: error.message,
            }),
        }
    }

    pub fn into_result(self) -> crate::error::Result<serde_json::Value> {
        if self.ok {
            return self
                .result
                .ok_or_else(|| MmError::internal("successful RPC response omitted its result"));
        }
        Err(MmError::new(
            self.error
                .as_ref()
                .map_or(ErrorCode::Internal, |error| error.code),
            self.error.map_or_else(
                || "unknown command failure".to_string(),
                |error| error.message,
            ),
        ))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PublicationView {
    pub object_id: String,
    pub stored_locally: bool,
    pub announced_to_tags: usize,
    pub remote_durability_confirmed: bool,
    pub idempotent_replay: bool,
}
