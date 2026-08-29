use chrono::{DateTime, Utc};
use iroh::{
    endpoint::{Accepting, Connection},
    protocol::{AcceptError, ProtocolHandler},
};
use n0_error::e;
use serde::{Deserialize, Serialize};

use crate::{
    constants::MAX_BLOCK_REASON_BYTES,
    error::{MmError, Result},
    store::Index,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    Author,
    Endpoint,
}

#[derive(Clone)]
pub struct BlockedProtocol<P> {
    inner: P,
    index: Index,
}

impl<P> std::fmt::Debug for BlockedProtocol<P>
where
    P: std::fmt::Debug,
{
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BlockedProtocol")
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

impl<P> BlockedProtocol<P> {
    pub fn new(inner: P, index: Index) -> Self {
        Self { inner, index }
    }
}

impl<P> ProtocolHandler for BlockedProtocol<P>
where
    P: ProtocolHandler,
{
    async fn on_accepting(
        &self,
        accepting: Accepting,
    ) -> std::result::Result<Connection, AcceptError> {
        let connection = self.inner.on_accepting(accepting).await?;
        let endpoint = connection.remote_id().to_string();
        match self.index.is_endpoint_blocked(&endpoint) {
            Ok(false) => Ok(connection),
            Ok(true) | Err(_) => Err(e!(AcceptError::NotAllowed)),
        }
    }

    async fn accept(&self, connection: Connection) -> std::result::Result<(), AcceptError> {
        self.inner.accept(connection).await
    }

    async fn shutdown(&self) {
        self.inner.shutdown().await;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockRule {
    pub kind: BlockKind,
    pub subject: String,
    pub created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl BlockRule {
    pub fn new(kind: BlockKind, subject: String, reason: Option<String>) -> Result<Self> {
        validate_subject(kind, &subject)?;
        if reason
            .as_ref()
            .is_some_and(|value| value.len() > MAX_BLOCK_REASON_BYTES)
        {
            return Err(MmError::limit(format!(
                "block reason exceeds the {MAX_BLOCK_REASON_BYTES}-byte limit"
            )));
        }
        Ok(Self {
            kind,
            subject,
            created_at: Utc::now(),
            reason,
        })
    }

    pub fn storage_key(&self) -> String {
        storage_key(self.kind, &self.subject)
    }
}

pub fn storage_key(kind: BlockKind, subject: &str) -> String {
    let prefix = match kind {
        BlockKind::Author => "author",
        BlockKind::Endpoint => "endpoint",
    };
    format!("{prefix}:{subject}")
}

pub fn validate_subject(kind: BlockKind, subject: &str) -> Result<()> {
    match kind {
        BlockKind::Author => {
            let Some(public_key) = subject.strip_prefix("ed25519:") else {
                return Err(MmError::invalid("author ID must start with ed25519:"));
            };
            if public_key.len() != 64 || !public_key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(MmError::invalid("author ID contains an invalid public key"));
            }
        }
        BlockKind::Endpoint => {
            subject
                .parse::<iroh::EndpointId>()
                .map_err(|_| MmError::invalid("invalid Iroh endpoint ID"))?;
        }
    }
    Ok(())
}
