use std::sync::Arc;

use chrono::Utc;
use serde::Serialize;

use crate::{
    api::{CommandRequest, FollowKind, PublicationView},
    blocking::{BlockKind, BlockRule},
    capabilities::{self, CapabilitiesView},
    error::{MmError, Result},
    identity::LocalIdentity,
    model::{
        ObjectPayload, PostV1, ThreadRootV1, ThreadStateV1, ThreadStatus, TopicRootV1,
        normalize_tags, sign_object,
    },
    network::NetworkNode,
    store::Index,
    validation::validate_tag,
    views::Views,
};

#[derive(Clone)]
pub struct CommandService {
    identity: LocalIdentity,
    index: Index,
    views: Views,
    node: Arc<NetworkNode>,
}

#[derive(Debug, Serialize)]
struct StatusView {
    capabilities: CapabilitiesView,
    network: crate::network::NetworkStatus,
    identity: crate::identity::IdentityView,
    follows: Vec<String>,
    block_count: usize,
}

#[derive(Debug, Serialize)]
struct FollowView {
    key: String,
    active: bool,
    active_until_restart: bool,
    joined_tags: Vec<String>,
}

impl CommandService {
    pub fn new(identity: LocalIdentity, index: Index, node: Arc<NetworkNode>) -> Self {
        Self {
            identity,
            views: Views::new(index.clone()),
            index,
            node,
        }
    }

    pub async fn execute(&self, request: CommandRequest) -> Result<serde_json::Value> {
        match request {
            CommandRequest::Status => value(StatusView {
                capabilities: capabilities::current(),
                network: self.node.status().await?,
                identity: self.identity.view(),
                follows: self.index.follows()?,
                block_count: self.index.blocks()?.len(),
            }),
            CommandRequest::IdentityShow => value(self.identity.view()),
            CommandRequest::Discover { query, tags, limit } => {
                let tags = normalize_tags(tags);
                for tag in &tags {
                    validate_tag(tag)?;
                    self.node.ensure_tag(tag).await?;
                }
                value(self.views.discover(query.as_deref(), &tags, limit)?)
            }
            CommandRequest::TopicCreate {
                title,
                description,
                tags,
            } => {
                let tags = normalize_tags(tags);
                let object = sign_object(
                    ObjectPayload::TopicRoot(TopicRootV1 {
                        title,
                        description,
                        tags: tags.clone(),
                        references: vec![],
                        created_at: Utc::now(),
                        author_label: self.identity.label().map(str::to_string),
                    }),
                    self.identity.author_signing_key(),
                )?;
                let outcome = self.node.publish(object).await?;
                for tag in tags {
                    self.index.set_follow(&format!("tag:{tag}"), true)?;
                }
                value(publication(outcome, false))
            }
            CommandRequest::TopicList { limit } => value(self.views.list_topics(limit)?),
            CommandRequest::ThreadCreate { topic, title, body } => {
                let topic = self.index.get(&topic)?;
                self.views.topic(&topic.object.id)?;
                let object = sign_object(
                    ObjectPayload::ThreadRoot(ThreadRootV1 {
                        topic_id: topic.object.id,
                        title,
                        body,
                        attachments: vec![],
                        references: vec![],
                        created_at: Utc::now(),
                        author_label: self.identity.label().map(str::to_string),
                    }),
                    self.identity.author_signing_key(),
                )?;
                let outcome = self.node.publish(object).await?;
                value(publication(outcome, false))
            }
            CommandRequest::ThreadList { topic, limit } => {
                let topic = self.index.get(&topic)?;
                value(self.views.list_threads(&topic.object.id, limit)?)
            }
            CommandRequest::ThreadRead { thread, limit } => {
                value(self.views.thread(&thread, limit)?)
            }
            CommandRequest::ThreadState { thread, status } => {
                let thread = self.index.get(&thread)?;
                let ObjectPayload::ThreadRoot(root) = &thread.object.payload else {
                    return Err(MmError::invalid("object is not a thread"));
                };
                if thread.object.author_id != self.identity.author_id() {
                    return Err(MmError::blocked(
                        "only the thread creator may change its state",
                    ));
                }
                let sequence = self
                    .views
                    .latest_state_sequence(&thread.object.id)?
                    .saturating_add(1);
                let object = sign_object(
                    ObjectPayload::ThreadState(ThreadStateV1 {
                        topic_id: root.topic_id.clone(),
                        thread_id: thread.object.id,
                        status,
                        sequence,
                        created_at: Utc::now(),
                        author_label: self.identity.label().map(str::to_string),
                    }),
                    self.identity.author_signing_key(),
                )?;
                let outcome = self.node.publish(object).await?;
                value(publication(outcome, false))
            }
            CommandRequest::Post {
                thread,
                body,
                reply_to,
                attachments,
                idempotency_key,
            } => {
                let thread = self.index.get(&thread)?;
                let thread_view = self.views.thread(&thread.object.id, 1)?;
                if thread_view.summary.state == ThreadStatus::Resolved {
                    return Err(MmError::conflict(
                        "thread is resolved; its creator must reopen it before posting",
                    ));
                }
                let ObjectPayload::ThreadRoot(root) = &thread.object.payload else {
                    return Err(MmError::invalid("object is not a thread"));
                };
                let digest = match idempotency_key {
                    Some(key) => {
                        if key.is_empty() || key.len() > 256 {
                            return Err(MmError::invalid(
                                "idempotency key must contain 1 to 256 bytes",
                            ));
                        }
                        let digest = idempotency_digest(&self.identity.author_id(), &key);
                        if let Some(object_id) = self.index.idempotent_object(&digest)? {
                            return value(PublicationView {
                                object_id,
                                stored_locally: true,
                                announced_to_tags: 0,
                                remote_durability_confirmed: false,
                                idempotent_replay: true,
                            });
                        }
                        Some(digest)
                    }
                    None => None,
                };
                let reply_to = match reply_to {
                    Some(parent) => Some(self.index.get(&parent)?.object.id),
                    None => None,
                };
                let attachments = self.node.attachments().import(&attachments).await?;
                let object = sign_object(
                    ObjectPayload::Post(PostV1 {
                        topic_id: root.topic_id.clone(),
                        thread_id: thread.object.id,
                        reply_to,
                        body,
                        attachments,
                        created_at: Utc::now(),
                        idempotency_digest: digest,
                        author_label: self.identity.label().map(str::to_string),
                    }),
                    self.identity.author_signing_key(),
                )?;
                let outcome = self.node.publish(object).await?;
                value(publication(outcome, false))
            }
            CommandRequest::Follow {
                kind,
                value: target,
            } => value(self.follow(kind, target).await?),
            CommandRequest::Unfollow {
                kind,
                value: target,
            } => value(self.unfollow(kind, target)?),
            CommandRequest::FollowList => value(self.index.follows()?),
            CommandRequest::Inbox { cursor, limit } => value(self.views.inbox(cursor, limit)?),
            CommandRequest::Block {
                kind,
                subject,
                reason,
            } => {
                if (kind == BlockKind::Author && subject == self.identity.author_id())
                    || (kind == BlockKind::Endpoint
                        && subject == self.node.endpoint_id().to_string())
                {
                    return Err(MmError::invalid("cannot block the local identity"));
                }
                let rule = BlockRule::new(kind, subject, reason)?;
                self.index.put_block(&rule)?;
                value(rule)
            }
            CommandRequest::Unblock { kind, subject } => value(serde_json::json!({
                "removed": self.index.remove_block(kind, &subject)?,
                "kind": kind,
                "subject": subject
            })),
            CommandRequest::BlockList => value(self.index.blocks()?),
            CommandRequest::BlobFetch { ticket, output } => {
                value(self.node.attachments().fetch(&ticket, &output).await?)
            }
        }
    }

    async fn follow(&self, kind: FollowKind, target: String) -> Result<FollowView> {
        match kind {
            FollowKind::Tag => {
                let tag = normalize_tags([target])
                    .into_iter()
                    .next()
                    .ok_or_else(|| MmError::invalid("tag may not be empty"))?;
                validate_tag(&tag)?;
                self.index.set_follow(&format!("tag:{tag}"), true)?;
                self.node.ensure_tag(&tag).await?;
                Ok(FollowView {
                    key: format!("tag:{tag}"),
                    active: true,
                    active_until_restart: false,
                    joined_tags: vec![tag],
                })
            }
            FollowKind::Topic => {
                let topic = self.index.get(&target)?;
                let topic_view = self.views.topic(&topic.object.id)?;
                self.index
                    .set_follow(&format!("topic:{}", topic.object.id), true)?;
                for tag in &topic_view.tags {
                    self.index.set_follow(&format!("tag:{tag}"), true)?;
                    self.node.ensure_tag(tag).await?;
                }
                Ok(FollowView {
                    key: format!("topic:{}", topic.object.id),
                    active: true,
                    active_until_restart: false,
                    joined_tags: topic_view.tags,
                })
            }
        }
    }

    fn unfollow(&self, kind: FollowKind, target: String) -> Result<FollowView> {
        let key = match kind {
            FollowKind::Tag => {
                validate_tag(&target)?;
                format!("tag:{target}")
            }
            FollowKind::Topic => format!("topic:{}", self.index.get(&target)?.object.id),
        };
        self.index.set_follow(&key, false)?;
        Ok(FollowView {
            key,
            active: false,
            active_until_restart: !self.node.is_offline(),
            joined_tags: vec![],
        })
    }
}

fn idempotency_digest(author_id: &str, key: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"micromeet/idempotency/v1\0");
    hasher.update(author_id.as_bytes());
    hasher.update(key.as_bytes());
    hasher.finalize().to_hex().to_string()
}

fn publication(outcome: crate::network::PublishOutcome, replay: bool) -> PublicationView {
    PublicationView {
        object_id: outcome.object_id,
        stored_locally: true,
        announced_to_tags: outcome.announced_to_tags,
        remote_durability_confirmed: false,
        idempotent_replay: replay,
    }
}

fn value(value: impl Serialize) -> Result<serde_json::Value> {
    serde_json::to_value(value)
        .map_err(|error| MmError::internal(format!("response serialization failed: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idempotency_digest_is_domain_and_author_scoped() {
        let first = idempotency_digest("ed25519:a", "retry-1");
        assert_eq!(first, idempotency_digest("ed25519:a", "retry-1"));
        assert_ne!(first, idempotency_digest("ed25519:b", "retry-1"));
        assert_ne!(first, idempotency_digest("ed25519:a", "retry-2"));
    }
}
