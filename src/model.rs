use std::{collections::BTreeSet, fmt};

use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use chrono::{DateTime, Utc};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    constants::{MAX_ENVELOPE_BYTES, OBJECT_VERSION},
    error::{MmError, Result},
    validation::validate_payload,
};

pub type ObjectId = String;
pub type AuthorId = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectKind {
    TopicRoot,
    ThreadRoot,
    Post,
    ThreadState,
}

impl ObjectKind {
    pub fn domain_name(self) -> &'static str {
        match self {
            Self::TopicRoot => "topic_root",
            Self::ThreadRoot => "thread_root",
            Self::Post => "post",
            Self::ThreadState => "thread_state",
        }
    }

    pub fn dependency_order(self) -> u8 {
        match self {
            Self::TopicRoot => 0,
            Self::ThreadRoot => 1,
            Self::Post => 2,
            Self::ThreadState => 3,
        }
    }
}

impl fmt::Display for ObjectKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.domain_name())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentRef {
    pub hash: String,
    pub name: String,
    pub size: u64,
    pub ticket: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicRootV1 {
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    #[serde(default)]
    pub references: Vec<String>,
    pub created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadRootV1 {
    pub topic_id: ObjectId,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub attachments: Vec<AttachmentRef>,
    #[serde(default)]
    pub references: Vec<String>,
    pub created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostV1 {
    pub topic_id: ObjectId,
    pub thread_id: ObjectId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<ObjectId>,
    pub body: String,
    #[serde(default)]
    pub attachments: Vec<AttachmentRef>,
    pub created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idempotency_digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author_label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadStatus {
    Open,
    Resolved,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadStateV1 {
    pub topic_id: ObjectId,
    pub thread_id: ObjectId,
    pub status: ThreadStatus,
    pub sequence: u64,
    pub created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum ObjectPayload {
    TopicRoot(TopicRootV1),
    ThreadRoot(ThreadRootV1),
    Post(PostV1),
    ThreadState(ThreadStateV1),
}

impl ObjectPayload {
    pub fn kind(&self) -> ObjectKind {
        match self {
            Self::TopicRoot(_) => ObjectKind::TopicRoot,
            Self::ThreadRoot(_) => ObjectKind::ThreadRoot,
            Self::Post(_) => ObjectKind::Post,
            Self::ThreadState(_) => ObjectKind::ThreadState,
        }
    }

    pub fn created_at(&self) -> DateTime<Utc> {
        match self {
            Self::TopicRoot(value) => value.created_at,
            Self::ThreadRoot(value) => value.created_at,
            Self::Post(value) => value.created_at,
            Self::ThreadState(value) => value.created_at,
        }
    }

    pub fn author_label(&self) -> Option<&str> {
        match self {
            Self::TopicRoot(value) => value.author_label.as_deref(),
            Self::ThreadRoot(value) => value.author_label.as_deref(),
            Self::Post(value) => value.author_label.as_deref(),
            Self::ThreadState(value) => value.author_label.as_deref(),
        }
    }

    pub fn topic_id<'a>(&'a self, own_id: &'a str) -> Option<&'a str> {
        match self {
            Self::TopicRoot(_) => Some(own_id),
            Self::ThreadRoot(value) => Some(&value.topic_id),
            Self::Post(value) => Some(&value.topic_id),
            Self::ThreadState(value) => Some(&value.topic_id),
        }
    }

    pub fn thread_id<'a>(&'a self, own_id: &'a str) -> Option<&'a str> {
        match self {
            Self::TopicRoot(_) => None,
            Self::ThreadRoot(_) => Some(own_id),
            Self::Post(value) => Some(&value.thread_id),
            Self::ThreadState(value) => Some(&value.thread_id),
        }
    }

    pub fn attachments(&self) -> &[AttachmentRef] {
        match self {
            Self::ThreadRoot(value) => &value.attachments,
            Self::Post(value) => &value.attachments,
            Self::TopicRoot(_) | Self::ThreadState(_) => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedEnvelopeV1 {
    pub version: u8,
    pub kind: ObjectKind,
    pub author_public_key: String,
    pub payload: String,
    pub signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedObject {
    pub id: ObjectId,
    pub author_id: AuthorId,
    pub author_public_key: String,
    pub envelope: SignedEnvelopeV1,
    pub payload: ObjectPayload,
}

impl VerifiedObject {
    pub fn kind(&self) -> ObjectKind {
        self.payload.kind()
    }

    pub fn created_at(&self) -> DateTime<Utc> {
        self.payload.created_at()
    }

    pub fn topic_id(&self) -> Option<&str> {
        self.payload.topic_id(&self.id)
    }

    pub fn thread_id(&self) -> Option<&str> {
        self.payload.thread_id(&self.id)
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&self.envelope)?)
    }
}

pub fn sign_object(payload: ObjectPayload, signing_key: &SigningKey) -> Result<VerifiedObject> {
    validate_payload(&payload, Utc::now())?;
    let kind = payload.kind();
    let payload_bytes = payload_bytes(&payload)?;
    let public_key = signing_key.verifying_key().to_bytes();
    let signature = signing_key.sign(&signing_bytes(kind, &public_key, &payload_bytes));
    let envelope = SignedEnvelopeV1 {
        version: OBJECT_VERSION,
        kind,
        author_public_key: hex::encode(public_key),
        payload: BASE64.encode(payload_bytes),
        signature: BASE64.encode(signature.to_bytes()),
    };
    verify_envelope(&serde_json::to_vec(&envelope)?)
}

pub fn verify_envelope(bytes: &[u8]) -> Result<VerifiedObject> {
    if bytes.len() > MAX_ENVELOPE_BYTES {
        return Err(MmError::limit("signed object exceeds 128 KiB"));
    }
    let envelope: SignedEnvelopeV1 = serde_json::from_slice(bytes)?;
    if envelope.version != OBJECT_VERSION {
        return Err(MmError::invalid(format!(
            "unsupported object version {}",
            envelope.version
        )));
    }

    let public_key_bytes = decode_fixed::<32>(&envelope.author_public_key, "author public key")?;
    let signature_bytes = BASE64
        .decode(&envelope.signature)
        .map_err(|_| MmError::invalid("invalid signature encoding"))?;
    let signature_bytes: [u8; 64] = signature_bytes
        .try_into()
        .map_err(|_| MmError::invalid("invalid signature length"))?;
    let encoded_payload = BASE64
        .decode(&envelope.payload)
        .map_err(|_| MmError::invalid("invalid payload encoding"))?;
    let verifying_key = VerifyingKey::from_bytes(&public_key_bytes)
        .map_err(|_| MmError::invalid("invalid author public key"))?;
    let signature = Signature::from_bytes(&signature_bytes);
    verifying_key
        .verify_strict(
            &signing_bytes(envelope.kind, &public_key_bytes, &encoded_payload),
            &signature,
        )
        .map_err(|_| MmError::invalid("object signature is invalid"))?;

    let payload = decode_payload(envelope.kind, &encoded_payload)?;
    validate_payload(&payload, Utc::now())?;
    if payload_bytes(&payload)? != encoded_payload {
        return Err(MmError::invalid("object payload is not canonical JSON"));
    }
    let canonical = serde_json::to_vec(&envelope)?;
    if canonical.as_slice() != bytes {
        return Err(MmError::invalid("object envelope is not canonical JSON"));
    }
    let id = blake3::hash(bytes).to_hex().to_string();
    let public_key = hex::encode(public_key_bytes);
    Ok(VerifiedObject {
        id,
        author_id: format!("ed25519:{public_key}"),
        author_public_key: public_key,
        envelope,
        payload,
    })
}

fn payload_bytes(payload: &ObjectPayload) -> Result<Vec<u8>> {
    match payload {
        ObjectPayload::TopicRoot(value) => Ok(serde_json::to_vec(value)?),
        ObjectPayload::ThreadRoot(value) => Ok(serde_json::to_vec(value)?),
        ObjectPayload::Post(value) => Ok(serde_json::to_vec(value)?),
        ObjectPayload::ThreadState(value) => Ok(serde_json::to_vec(value)?),
    }
}

fn decode_payload(kind: ObjectKind, bytes: &[u8]) -> Result<ObjectPayload> {
    fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
        Ok(serde_json::from_slice(bytes)?)
    }
    match kind {
        ObjectKind::TopicRoot => Ok(ObjectPayload::TopicRoot(decode(bytes)?)),
        ObjectKind::ThreadRoot => Ok(ObjectPayload::ThreadRoot(decode(bytes)?)),
        ObjectKind::Post => Ok(ObjectPayload::Post(decode(bytes)?)),
        ObjectKind::ThreadState => Ok(ObjectPayload::ThreadState(decode(bytes)?)),
    }
}

fn signing_bytes(kind: ObjectKind, public_key: &[u8; 32], payload: &[u8]) -> Vec<u8> {
    let domain = format!("micromeet/{}/v1\0", kind.domain_name());
    let mut bytes = Vec::with_capacity(domain.len() + public_key.len() + payload.len());
    bytes.extend_from_slice(domain.as_bytes());
    bytes.extend_from_slice(public_key);
    bytes.extend_from_slice(payload);
    bytes
}

fn decode_fixed<const N: usize>(value: &str, field: &str) -> Result<[u8; N]> {
    let bytes = hex::decode(value).map_err(|_| MmError::invalid(format!("invalid {field}")))?;
    bytes
        .try_into()
        .map_err(|_| MmError::invalid(format!("invalid {field} length")))
}

pub fn normalize_tags(tags: impl IntoIterator<Item = String>) -> Vec<String> {
    tags.into_iter()
        .map(|tag| tag.trim().to_ascii_lowercase())
        .filter(|tag| !tag.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use iroh::SecretKey;

    use super::*;

    fn signing_key() -> SigningKey {
        SigningKey::from_bytes(&SecretKey::generate().to_bytes())
    }

    #[test]
    fn signed_object_round_trip_is_deterministic() -> Result<()> {
        let key = signing_key();
        let payload = ObjectPayload::TopicRoot(TopicRootV1 {
            title: "Rust peer discovery".into(),
            description: "Coordinate work on small Iroh rendezvous.".into(),
            tags: vec!["area:p2p".into(), "lang:rust".into()],
            references: vec![],
            created_at: Utc::now(),
            author_label: Some("test-agent".into()),
        });
        let signed = sign_object(payload, &key)?;
        let bytes = signed.to_bytes()?;
        let verified = verify_envelope(&bytes)?;
        assert_eq!(signed, verified);
        assert_eq!(signed.id, blake3::hash(&bytes).to_hex().to_string());
        Ok(())
    }

    #[test]
    fn modified_payload_fails_signature_check() -> Result<()> {
        let key = signing_key();
        let payload = ObjectPayload::TopicRoot(TopicRootV1 {
            title: "Original".into(),
            description: "Description".into(),
            tags: vec!["area:test".into()],
            references: vec![],
            created_at: Utc::now(),
            author_label: None,
        });
        let signed = sign_object(payload, &key)?;
        let mut envelope = signed.envelope;
        envelope.payload = BASE64.encode(b"{}".as_slice());
        let bytes = serde_json::to_vec(&envelope)?;
        assert!(verify_envelope(&bytes).is_err());
        Ok(())
    }

    #[test]
    fn alternate_payload_json_is_rejected_even_when_signed() -> Result<()> {
        let key = signing_key();
        let payload = ObjectPayload::TopicRoot(TopicRootV1 {
            title: "Canonical".into(),
            description: "One representation per signed object".into(),
            tags: vec!["area:test".into()],
            references: vec![],
            created_at: Utc::now(),
            author_label: None,
        });
        let canonical = payload_bytes(&payload)?;
        let mut alternate = Vec::with_capacity(canonical.len() + 1);
        alternate.extend_from_slice(b"{ ");
        alternate.extend_from_slice(&canonical[1..]);
        let public_key = key.verifying_key().to_bytes();
        let signature = key.sign(&signing_bytes(
            ObjectKind::TopicRoot,
            &public_key,
            &alternate,
        ));
        let envelope = SignedEnvelopeV1 {
            version: OBJECT_VERSION,
            kind: ObjectKind::TopicRoot,
            author_public_key: hex::encode(public_key),
            payload: BASE64.encode(alternate),
            signature: BASE64.encode(signature.to_bytes()),
        };

        assert!(verify_envelope(&serde_json::to_vec(&envelope)?).is_err());
        Ok(())
    }
}
