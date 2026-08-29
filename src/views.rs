use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::{
    constants::MAX_QUERY_RESULTS,
    error::{MmError, Result},
    model::{AttachmentRef, ObjectKind, ObjectPayload, ThreadStatus},
    store::{Index, SourceKind, StoredObject},
};

#[derive(Debug, Clone, Serialize)]
pub struct AuthorView {
    pub id: String,
    pub public_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub signature_valid: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TopicView {
    pub id: String,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub references: Vec<String>,
    pub author: AuthorView,
    pub created_at: DateTime<Utc>,
    pub content_trust: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadSummary {
    pub thread_id: String,
    pub topic_id: String,
    pub title: String,
    pub creator: AuthorView,
    pub state: ThreadStatus,
    pub created_at: DateTime<Utc>,
    pub last_post_at: DateTime<Utc>,
    pub last_post_id: String,
    pub known_post_count: usize,
    pub hidden_post_count: usize,
    pub attachment_count: usize,
    pub content_trust: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct PostView {
    pub id: String,
    pub kind: &'static str,
    pub author: AuthorView,
    pub body: String,
    pub attachments: Vec<AttachmentRef>,
    pub created_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    pub parent_blocked: bool,
    pub parent_missing: bool,
    pub content_trust: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadView {
    pub summary: ThreadSummary,
    pub posts: Vec<PostView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ObjectNotice {
    pub cursor: u64,
    pub object_id: String,
    pub kind: ObjectKind,
    pub topic_id: Option<String>,
    pub thread_id: Option<String>,
    pub author: AuthorView,
    pub created_at: DateTime<Utc>,
    pub received_at: DateTime<Utc>,
    pub content_trust: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct Page<T> {
    pub as_of: DateTime<Utc>,
    pub partial: bool,
    pub sources_queried: usize,
    pub sources_reached: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<u64>,
    pub items: Vec<T>,
}

#[derive(Clone)]
pub struct Views {
    index: Index,
}

struct ViewContext {
    objects: HashMap<String, StoredObject>,
    blocked_authors: BTreeSet<String>,
}

impl Views {
    pub fn new(index: Index) -> Self {
        Self { index }
    }

    pub fn topic(&self, id_or_prefix: &str) -> Result<TopicView> {
        let stored = self.index.get(id_or_prefix)?;
        let context = self.context()?;
        self.topic_from(&stored, &context)
    }

    pub fn list_topics(&self, limit: usize) -> Result<Page<TopicView>> {
        self.discover(None, &[], limit)
    }

    pub fn discover(
        &self,
        query: Option<&str>,
        tags: &[String],
        limit: usize,
    ) -> Result<Page<TopicView>> {
        let context = self.context()?;
        let query = query.map(str::to_ascii_lowercase);
        let wanted: BTreeSet<&str> = tags.iter().map(String::as_str).collect();
        let mut topics = Vec::new();
        for stored in context.objects.values() {
            let Ok(topic) = self.topic_from(stored, &context) else {
                continue;
            };
            if !wanted.is_empty()
                && !wanted
                    .iter()
                    .all(|tag| topic.tags.iter().any(|candidate| candidate == tag))
            {
                continue;
            }
            if let Some(query) = query.as_deref() {
                let matches = topic.title.to_ascii_lowercase().contains(query)
                    || topic.description.to_ascii_lowercase().contains(query)
                    || topic.tags.iter().any(|tag| tag.contains(query));
                if !matches {
                    continue;
                }
            }
            topics.push(topic);
        }
        topics.sort_by(|left, right| {
            right
                .created_at
                .cmp(&left.created_at)
                .then_with(|| left.id.cmp(&right.id))
        });
        topics.truncate(clamp_limit(limit));
        Ok(page(topics, None))
    }

    pub fn list_threads(&self, topic_id: &str, limit: usize) -> Result<Page<ThreadSummary>> {
        let context = self.context()?;
        let topic = context
            .objects
            .get(topic_id)
            .ok_or_else(|| MmError::not_found("topic was not found"))?;
        self.topic_from(topic, &context)?;

        let mut threads = context
            .objects
            .values()
            .filter_map(|stored| match &stored.object.payload {
                ObjectPayload::ThreadRoot(root) if root.topic_id == topic_id => {
                    self.thread_summary_from(stored, &context).ok()
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        threads.sort_by(|left, right| {
            right
                .last_post_at
                .cmp(&left.last_post_at)
                .then_with(|| left.thread_id.cmp(&right.thread_id))
        });
        threads.truncate(clamp_limit(limit));
        Ok(page(threads, None))
    }

    pub fn thread(&self, id_or_prefix: &str, limit: usize) -> Result<ThreadView> {
        let stored = self.index.get(id_or_prefix)?;
        let context = self.context()?;
        let summary = self.thread_summary_from(&stored, &context)?;
        let ObjectPayload::ThreadRoot(root) = &stored.object.payload else {
            return Err(MmError::invalid("object is not a thread"));
        };

        let mut posts = Vec::new();
        posts.push(PostView {
            id: stored.object.id.clone(),
            kind: "opening",
            author: author(&stored),
            body: root.body.clone(),
            attachments: root.attachments.clone(),
            created_at: root.created_at,
            reply_to: None,
            parent_blocked: false,
            parent_missing: false,
            content_trust: trust(stored.source),
        });

        for candidate in context.objects.values() {
            let ObjectPayload::Post(post) = &candidate.object.payload else {
                continue;
            };
            if post.thread_id != stored.object.id
                || context
                    .blocked_authors
                    .contains(&candidate.object.author_id)
            {
                continue;
            }
            let (parent_blocked, parent_missing) = match post.reply_to.as_deref() {
                None => (false, false),
                Some(parent_id) => match context.objects.get(parent_id) {
                    Some(parent) => (
                        context.blocked_authors.contains(&parent.object.author_id),
                        false,
                    ),
                    None => (false, true),
                },
            };
            posts.push(PostView {
                id: candidate.object.id.clone(),
                kind: "post",
                author: author(candidate),
                body: post.body.clone(),
                attachments: post.attachments.clone(),
                created_at: post.created_at,
                reply_to: post.reply_to.clone(),
                parent_blocked,
                parent_missing,
                content_trust: trust(candidate.source),
            });
        }
        posts.sort_by(|left, right| {
            left.created_at
                .cmp(&right.created_at)
                .then_with(|| left.id.cmp(&right.id))
        });
        let keep = clamp_limit(limit);
        if posts.len() > keep {
            posts.drain(..posts.len() - keep);
        }
        Ok(ThreadView { summary, posts })
    }

    pub fn inbox(&self, after: u64, limit: usize) -> Result<Page<ObjectNotice>> {
        let context = self.context()?;
        let mut notices = Vec::new();
        for stored in context.objects.values() {
            if stored.cursor <= after || !self.object_visible(stored, &context) {
                continue;
            }
            notices.push(ObjectNotice {
                cursor: stored.cursor,
                object_id: stored.object.id.clone(),
                kind: stored.object.kind(),
                topic_id: stored.object.topic_id().map(str::to_string),
                thread_id: stored.object.thread_id().map(str::to_string),
                author: author(stored),
                created_at: stored.object.created_at(),
                received_at: stored.received_at,
                content_trust: trust(stored.source),
            });
        }
        notices.sort_by_key(|notice| notice.cursor);
        notices.truncate(clamp_limit(limit));
        let next = notices.last().map(|notice| notice.cursor);
        Ok(page(notices, next))
    }

    pub fn latest_state_sequence(&self, thread_id: &str) -> Result<u64> {
        let context = self.context()?;
        Ok(context
            .objects
            .values()
            .filter_map(|stored| match &stored.object.payload {
                ObjectPayload::ThreadState(state) if state.thread_id == thread_id => {
                    Some(state.sequence)
                }
                _ => None,
            })
            .max()
            .unwrap_or(0))
    }

    pub fn visible_object_ids(&self) -> Result<BTreeSet<String>> {
        let context = self.context()?;
        Ok(context
            .objects
            .values()
            .filter(|stored| self.object_visible(stored, &context))
            .map(|stored| stored.object.id.clone())
            .collect())
    }

    pub fn is_object_visible(&self, object_id: &str) -> Result<bool> {
        Ok(self.visible_object_ids()?.contains(object_id))
    }

    fn context(&self) -> Result<ViewContext> {
        Ok(ViewContext {
            objects: self.index.objects_by_id()?,
            blocked_authors: self.index.blocked_authors()?,
        })
    }

    fn topic_from(&self, stored: &StoredObject, context: &ViewContext) -> Result<TopicView> {
        let ObjectPayload::TopicRoot(topic) = &stored.object.payload else {
            return Err(MmError::invalid("object is not a topic"));
        };
        if context.blocked_authors.contains(&stored.object.author_id) {
            return Err(MmError::blocked("topic creator is blocked"));
        }
        Ok(TopicView {
            id: stored.object.id.clone(),
            title: topic.title.clone(),
            description: topic.description.clone(),
            tags: topic.tags.clone(),
            references: topic.references.clone(),
            author: author(stored),
            created_at: topic.created_at,
            content_trust: trust(stored.source),
        })
    }

    fn thread_summary_from(
        &self,
        stored: &StoredObject,
        context: &ViewContext,
    ) -> Result<ThreadSummary> {
        let ObjectPayload::ThreadRoot(root) = &stored.object.payload else {
            return Err(MmError::invalid("object is not a thread"));
        };
        let topic = context
            .objects
            .get(&root.topic_id)
            .ok_or_else(|| MmError::not_found("thread topic is not known"))?;
        self.topic_from(topic, context)?;
        if context.blocked_authors.contains(&stored.object.author_id) {
            return Err(MmError::blocked("thread creator is blocked"));
        }

        let mut last_post_at = root.created_at;
        let mut last_post_id = stored.object.id.clone();
        let mut visible_posts = 1usize;
        let mut hidden_posts = 0usize;
        let mut attachment_count = root.attachments.len();
        let mut status = ThreadStatus::Open;
        let mut status_sequence = 0u64;

        for candidate in context.objects.values() {
            match &candidate.object.payload {
                ObjectPayload::Post(post) if post.thread_id == stored.object.id => {
                    if context
                        .blocked_authors
                        .contains(&candidate.object.author_id)
                    {
                        hidden_posts = hidden_posts.saturating_add(1);
                        continue;
                    }
                    visible_posts = visible_posts.saturating_add(1);
                    attachment_count = attachment_count.saturating_add(post.attachments.len());
                    if (post.created_at, candidate.object.id.as_str())
                        > (last_post_at, last_post_id.as_str())
                    {
                        last_post_at = post.created_at;
                        last_post_id = candidate.object.id.clone();
                    }
                }
                ObjectPayload::ThreadState(state)
                    if state.thread_id == stored.object.id
                        && state.sequence > status_sequence
                        && candidate.object.author_id == stored.object.author_id =>
                {
                    status = state.status;
                    status_sequence = state.sequence;
                }
                _ => {}
            }
        }

        Ok(ThreadSummary {
            thread_id: stored.object.id.clone(),
            topic_id: root.topic_id.clone(),
            title: root.title.clone(),
            creator: author(stored),
            state: status,
            created_at: root.created_at,
            last_post_at,
            last_post_id,
            known_post_count: visible_posts,
            hidden_post_count: hidden_posts,
            attachment_count,
            content_trust: trust(stored.source),
        })
    }

    fn object_visible(&self, stored: &StoredObject, context: &ViewContext) -> bool {
        if context.blocked_authors.contains(&stored.object.author_id) {
            return false;
        }
        match &stored.object.payload {
            ObjectPayload::TopicRoot(_) => true,
            ObjectPayload::ThreadRoot(root) => context
                .objects
                .get(&root.topic_id)
                .is_some_and(|topic| self.topic_from(topic, context).is_ok()),
            ObjectPayload::Post(post) => context
                .objects
                .get(&post.thread_id)
                .is_some_and(|thread| self.thread_summary_from(thread, context).is_ok()),
            ObjectPayload::ThreadState(state) => context
                .objects
                .get(&state.thread_id)
                .is_some_and(|thread| self.thread_summary_from(thread, context).is_ok()),
        }
    }
}

fn author(stored: &StoredObject) -> AuthorView {
    AuthorView {
        id: stored.object.author_id.clone(),
        public_key: stored.object.author_public_key.clone(),
        label: stored.object.payload.author_label().map(str::to_string),
        signature_valid: true,
    }
}

fn trust(source: SourceKind) -> &'static str {
    match source {
        SourceKind::Local => "local",
        SourceKind::Remote => "untrusted_remote",
    }
}

fn clamp_limit(limit: usize) -> usize {
    limit.clamp(1, MAX_QUERY_RESULTS)
}

fn page<T>(items: Vec<T>, next_cursor: Option<u64>) -> Page<T> {
    Page {
        as_of: Utc::now(),
        partial: true,
        sources_queried: 0,
        sources_reached: 0,
        next_cursor,
        items,
    }
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, Utc};
    use ed25519_dalek::SigningKey;
    use iroh::SecretKey;
    use tempfile::tempdir;

    use crate::{
        blocking::{BlockKind, BlockRule},
        model::{ObjectPayload, PostV1, ThreadRootV1, TopicRootV1, sign_object},
        store::SourceKind,
    };

    use super::*;

    fn key() -> SigningKey {
        SigningKey::from_bytes(&SecretKey::generate().to_bytes())
    }

    #[test]
    fn blocked_replies_do_not_bump_or_count_thread() -> Result<()> {
        let directory = tempdir()?;
        let index = Index::open(&directory.path().join("index.redb"))?;
        let creator = key();
        let blocked = key();
        let topic = sign_object(
            ObjectPayload::TopicRoot(TopicRootV1 {
                title: "Coordination".into(),
                description: "Coordinate a concrete task".into(),
                tags: vec!["area:test".into()],
                references: vec![],
                created_at: Utc::now(),
                author_label: None,
            }),
            &creator,
        )?;
        index.put_object(topic.clone(), SourceKind::Local, None)?;
        let thread = sign_object(
            ObjectPayload::ThreadRoot(ThreadRootV1 {
                topic_id: topic.id.clone(),
                title: "A thread".into(),
                body: "Opening".into(),
                attachments: vec![],
                references: vec![],
                created_at: Utc::now(),
                author_label: None,
            }),
            &creator,
        )?;
        index.put_object(thread.clone(), SourceKind::Local, None)?;
        let blocked_post = sign_object(
            ObjectPayload::Post(PostV1 {
                topic_id: topic.id.clone(),
                thread_id: thread.id.clone(),
                reply_to: None,
                body: "Noise".into(),
                attachments: vec![],
                created_at: Utc::now() + Duration::seconds(1),
                idempotency_digest: None,
                author_label: None,
            }),
            &blocked,
        )?;
        index.put_object(blocked_post.clone(), SourceKind::Remote, None)?;
        let visible_child = sign_object(
            ObjectPayload::Post(PostV1 {
                topic_id: topic.id.clone(),
                thread_id: thread.id.clone(),
                reply_to: Some(blocked_post.id.clone()),
                body: "Useful child".into(),
                attachments: vec![],
                created_at: Utc::now() + Duration::seconds(2),
                idempotency_digest: None,
                author_label: None,
            }),
            &creator,
        )?;
        index.put_object(visible_child.clone(), SourceKind::Local, None)?;
        let later_blocked_post = sign_object(
            ObjectPayload::Post(PostV1 {
                topic_id: topic.id,
                thread_id: thread.id.clone(),
                reply_to: None,
                body: "Later noise".into(),
                attachments: vec![],
                created_at: Utc::now() + Duration::seconds(3),
                idempotency_digest: None,
                author_label: None,
            }),
            &blocked,
        )?;
        index.put_object(later_blocked_post, SourceKind::Remote, None)?;
        let blocked_id = format!(
            "ed25519:{}",
            hex::encode(blocked.verifying_key().to_bytes())
        );
        index.put_block(&BlockRule::new(BlockKind::Author, blocked_id, None)?)?;

        let view = Views::new(index).thread(&thread.id, 10)?;
        assert_eq!(view.summary.known_post_count, 2);
        assert_eq!(view.summary.hidden_post_count, 2);
        assert_eq!(view.summary.last_post_id, visible_child.id);
        assert_eq!(view.posts.len(), 2);
        assert!(view.posts[1].parent_blocked);
        Ok(())
    }

    #[test]
    fn inbox_distinguishes_signed_creation_from_local_receipt_time() -> Result<()> {
        let directory = tempdir()?;
        let index = Index::open(&directory.path().join("index.redb"))?;
        let created_at = Utc::now() - Duration::hours(1);
        let topic = sign_object(
            ObjectPayload::TopicRoot(TopicRootV1 {
                title: "Delayed topic".into(),
                description: "Received after its signed creation time".into(),
                tags: vec!["area:test".into()],
                references: vec![],
                created_at,
                author_label: None,
            }),
            &key(),
        )?;
        index.put_object(topic.clone(), SourceKind::Remote, None)?;

        let inbox = Views::new(index).inbox(0, 10)?;
        let notice = inbox
            .items
            .first()
            .ok_or_else(|| std::io::Error::other("inbox omitted the remote topic"))?;

        assert_eq!(notice.object_id, topic.id);
        assert_eq!(notice.created_at, created_at);
        assert!(notice.received_at > notice.created_at);
        assert_eq!(notice.content_trust, "untrusted_remote");
        Ok(())
    }
}
