use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
    sync::Arc,
};

use chrono::{DateTime, Utc};
use redb::{Database, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition};
use serde::{Deserialize, Serialize};

use crate::{
    blocking::{BlockKind, BlockRule, storage_key},
    constants::{MAX_INDEX_OBJECTS, MAX_OBJECTS_PER_AUTHOR, MAX_REMOTE_INDEX_OBJECTS},
    error::{MmError, Result},
    model::{ObjectKind, ObjectPayload, VerifiedObject},
};

const OBJECTS: TableDefinition<&str, &[u8]> = TableDefinition::new("objects_v1");
const BLOCKS: TableDefinition<&str, &[u8]> = TableDefinition::new("blocks_v1");
const FOLLOWS: TableDefinition<&str, u8> = TableDefinition::new("follows_v1");
const IDEMPOTENCY: TableDefinition<&str, &str> = TableDefinition::new("idempotency_v1");
const META: TableDefinition<&str, u64> = TableDefinition::new("meta_v1");
const NEXT_CURSOR: &str = "next_cursor";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Local,
    Remote,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredObject {
    pub object: VerifiedObject,
    pub source: SourceKind,
    pub providers: BTreeSet<String>,
    pub received_at: DateTime<Utc>,
    pub cursor: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PutOutcome {
    pub id: String,
    pub cursor: u64,
    pub inserted: bool,
}

#[derive(Clone)]
pub struct Index {
    database: Arc<Database>,
}

impl Index {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let database = Database::create(path).map_err(db_error)?;
        let write = database.begin_write().map_err(db_error)?;
        {
            write.open_table(OBJECTS).map_err(db_error)?;
            write.open_table(BLOCKS).map_err(db_error)?;
            write.open_table(FOLLOWS).map_err(db_error)?;
            write.open_table(IDEMPOTENCY).map_err(db_error)?;
            write.open_table(META).map_err(db_error)?;
        }
        write.commit().map_err(db_error)?;
        Ok(Self {
            database: Arc::new(database),
        })
    }

    pub fn put_object(
        &self,
        object: VerifiedObject,
        source: SourceKind,
        provider: Option<String>,
    ) -> Result<PutOutcome> {
        if self.is_author_blocked(&object.author_id)? {
            return Err(MmError::blocked("object author is blocked"));
        }
        if let Some(endpoint) = provider.as_deref()
            && self.is_endpoint_blocked(endpoint)?
        {
            return Err(MmError::blocked("object provider endpoint is blocked"));
        }

        if let Some(mut stored) = self.get_exact(&object.id)? {
            if let Some(provider) = provider {
                stored.providers.insert(provider);
            }
            if source == SourceKind::Local {
                stored.source = SourceKind::Local;
            }
            self.write_stored(&stored)?;
            if let Some(digest) = idempotency_digest(&stored.object) {
                self.set_idempotent_object(digest, &stored.object.id)?;
            }
            return Ok(PutOutcome {
                id: stored.object.id,
                cursor: stored.cursor,
                inserted: false,
            });
        }

        self.validate_relationships(&object)?;
        if let Some(digest) = idempotency_digest(&object)
            && let Some(existing) = self.idempotent_object(digest)?
            && existing != object.id
        {
            return Err(MmError::conflict(
                "idempotency key is already assigned to another post",
            ));
        }
        let objects = self.all_objects()?;
        let remote_count = objects
            .iter()
            .filter(|stored| stored.source == SourceKind::Remote)
            .count() as u64;
        enforce_object_capacity(source, objects.len() as u64, remote_count)?;
        let author_count = objects
            .iter()
            .filter(|stored| stored.object.author_id == object.author_id)
            .count();
        if author_count >= MAX_OBJECTS_PER_AUTHOR {
            return Err(MmError::limit("per-author object limit reached"));
        }

        let write = self.database.begin_write().map_err(db_error)?;
        let cursor = {
            let mut meta = write.open_table(META).map_err(db_error)?;
            let next = meta
                .get(NEXT_CURSOR)
                .map_err(db_error)?
                .map_or(1, |value| value.value().saturating_add(1));
            meta.insert(NEXT_CURSOR, next).map_err(db_error)?;
            next
        };
        let mut providers = BTreeSet::new();
        if let Some(provider) = provider {
            providers.insert(provider);
        }
        let stored = StoredObject {
            object,
            source,
            providers,
            received_at: Utc::now(),
            cursor,
        };
        {
            let mut table = write.open_table(OBJECTS).map_err(db_error)?;
            let bytes = serde_json::to_vec(&stored)?;
            table
                .insert(stored.object.id.as_str(), bytes.as_slice())
                .map_err(db_error)?;
        }
        if let Some(digest) = idempotency_digest(&stored.object) {
            let mut table = write.open_table(IDEMPOTENCY).map_err(db_error)?;
            table
                .insert(digest, stored.object.id.as_str())
                .map_err(db_error)?;
        }
        write.commit().map_err(db_error)?;
        Ok(PutOutcome {
            id: stored.object.id,
            cursor,
            inserted: true,
        })
    }

    fn write_stored(&self, stored: &StoredObject) -> Result<()> {
        let write = self.database.begin_write().map_err(db_error)?;
        {
            let mut table = write.open_table(OBJECTS).map_err(db_error)?;
            let bytes = serde_json::to_vec(stored)?;
            table
                .insert(stored.object.id.as_str(), bytes.as_slice())
                .map_err(db_error)?;
        }
        write.commit().map_err(db_error)?;
        Ok(())
    }

    fn validate_relationships(&self, object: &VerifiedObject) -> Result<()> {
        match &object.payload {
            ObjectPayload::TopicRoot(_) => Ok(()),
            ObjectPayload::ThreadRoot(thread) => {
                let topic = self
                    .get_exact(&thread.topic_id)?
                    .ok_or_else(|| MmError::not_found("thread topic is not known"))?;
                if topic.object.kind() != ObjectKind::TopicRoot {
                    return Err(MmError::invalid("thread topic ID is not a topic"));
                }
                Ok(())
            }
            ObjectPayload::Post(post) => {
                let thread = self
                    .get_exact(&post.thread_id)?
                    .ok_or_else(|| MmError::not_found("post thread is not known"))?;
                let ObjectPayload::ThreadRoot(root) = &thread.object.payload else {
                    return Err(MmError::invalid("post thread ID is not a thread"));
                };
                if root.topic_id != post.topic_id {
                    return Err(MmError::invalid("post topic does not match its thread"));
                }
                if let Some(parent_id) = post.reply_to.as_deref()
                    && let Some(parent) = self.get_exact(parent_id)?
                {
                    let belongs = parent.object.id == post.thread_id
                        || matches!(
                            &parent.object.payload,
                            ObjectPayload::Post(parent_post)
                                if parent_post.thread_id == post.thread_id
                        );
                    if !belongs {
                        return Err(MmError::invalid(
                            "reply parent does not belong to the same thread",
                        ));
                    }
                }
                Ok(())
            }
            ObjectPayload::ThreadState(state) => {
                let thread = self
                    .get_exact(&state.thread_id)?
                    .ok_or_else(|| MmError::not_found("state thread is not known"))?;
                let ObjectPayload::ThreadRoot(root) = &thread.object.payload else {
                    return Err(MmError::invalid("state thread ID is not a thread"));
                };
                if root.topic_id != state.topic_id {
                    return Err(MmError::invalid("state topic does not match its thread"));
                }
                if thread.object.author_id != object.author_id {
                    return Err(MmError::invalid(
                        "only the thread creator may change thread state",
                    ));
                }
                Ok(())
            }
        }
    }

    pub fn get(&self, id_or_prefix: &str) -> Result<StoredObject> {
        if let Some(exact) = self.get_exact(id_or_prefix)? {
            return Ok(exact);
        }
        let mut matches = self
            .all_objects()?
            .into_iter()
            .filter(|stored| stored.object.id.starts_with(id_or_prefix));
        let first = matches
            .next()
            .ok_or_else(|| MmError::not_found("object was not found"))?;
        if matches.next().is_some() {
            return Err(MmError::conflict("object ID prefix is ambiguous"));
        }
        Ok(first)
    }

    pub fn get_exact(&self, id: &str) -> Result<Option<StoredObject>> {
        let read = self.database.begin_read().map_err(db_error)?;
        let table = read.open_table(OBJECTS).map_err(db_error)?;
        let Some(value) = table.get(id).map_err(db_error)? else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_slice(value.value())?))
    }

    pub fn all_objects(&self) -> Result<Vec<StoredObject>> {
        let read = self.database.begin_read().map_err(db_error)?;
        let table = read.open_table(OBJECTS).map_err(db_error)?;
        let mut objects = Vec::new();
        for entry in table.iter().map_err(db_error)? {
            let (_, value) = entry.map_err(db_error)?;
            objects.push(serde_json::from_slice(value.value())?);
        }
        objects.sort_by_key(|stored: &StoredObject| stored.cursor);
        Ok(objects)
    }

    pub fn object_count(&self) -> Result<u64> {
        let read = self.database.begin_read().map_err(db_error)?;
        let table = read.open_table(OBJECTS).map_err(db_error)?;
        table.len().map_err(db_error)
    }

    pub fn put_block(&self, rule: &BlockRule) -> Result<()> {
        let write = self.database.begin_write().map_err(db_error)?;
        {
            let mut table = write.open_table(BLOCKS).map_err(db_error)?;
            let bytes = serde_json::to_vec(rule)?;
            table
                .insert(rule.storage_key().as_str(), bytes.as_slice())
                .map_err(db_error)?;
        }
        write.commit().map_err(db_error)?;
        Ok(())
    }

    pub fn remove_block(&self, kind: BlockKind, subject: &str) -> Result<bool> {
        let write = self.database.begin_write().map_err(db_error)?;
        let removed = {
            let mut table = write.open_table(BLOCKS).map_err(db_error)?;
            table
                .remove(storage_key(kind, subject).as_str())
                .map_err(db_error)?
                .is_some()
        };
        write.commit().map_err(db_error)?;
        Ok(removed)
    }

    pub fn blocks(&self) -> Result<Vec<BlockRule>> {
        let read = self.database.begin_read().map_err(db_error)?;
        let table = read.open_table(BLOCKS).map_err(db_error)?;
        let mut rules = Vec::new();
        for entry in table.iter().map_err(db_error)? {
            let (_, value) = entry.map_err(db_error)?;
            rules.push(serde_json::from_slice(value.value())?);
        }
        rules.sort_by_key(|rule: &BlockRule| (rule.kind, rule.created_at));
        Ok(rules)
    }

    pub fn blocked_authors(&self) -> Result<BTreeSet<String>> {
        Ok(self
            .blocks()?
            .into_iter()
            .filter(|rule| rule.kind == BlockKind::Author)
            .map(|rule| rule.subject)
            .collect())
    }

    pub fn is_author_blocked(&self, author: &str) -> Result<bool> {
        self.has_block(BlockKind::Author, author)
    }

    pub fn is_endpoint_blocked(&self, endpoint: &str) -> Result<bool> {
        self.has_block(BlockKind::Endpoint, endpoint)
    }

    fn has_block(&self, kind: BlockKind, subject: &str) -> Result<bool> {
        let read = self.database.begin_read().map_err(db_error)?;
        let table = read.open_table(BLOCKS).map_err(db_error)?;
        Ok(table
            .get(storage_key(kind, subject).as_str())
            .map_err(db_error)?
            .is_some())
    }

    pub fn set_follow(&self, key: &str, followed: bool) -> Result<()> {
        let write = self.database.begin_write().map_err(db_error)?;
        {
            let mut table = write.open_table(FOLLOWS).map_err(db_error)?;
            if followed {
                table.insert(key, 1).map_err(db_error)?;
            } else {
                table.remove(key).map_err(db_error)?;
            }
        }
        write.commit().map_err(db_error)?;
        Ok(())
    }

    pub fn follows(&self) -> Result<Vec<String>> {
        let read = self.database.begin_read().map_err(db_error)?;
        let table = read.open_table(FOLLOWS).map_err(db_error)?;
        let mut values = Vec::new();
        for entry in table.iter().map_err(db_error)? {
            let (key, _) = entry.map_err(db_error)?;
            values.push(key.value().to_string());
        }
        Ok(values)
    }

    pub fn idempotent_object(&self, digest: &str) -> Result<Option<String>> {
        let read = self.database.begin_read().map_err(db_error)?;
        let table = read.open_table(IDEMPOTENCY).map_err(db_error)?;
        Ok(table
            .get(digest)
            .map_err(db_error)?
            .map(|value| value.value().to_string()))
    }

    pub fn set_idempotent_object(&self, digest: &str, object_id: &str) -> Result<()> {
        let write = self.database.begin_write().map_err(db_error)?;
        {
            let mut table = write.open_table(IDEMPOTENCY).map_err(db_error)?;
            table.insert(digest, object_id).map_err(db_error)?;
        }
        write.commit().map_err(db_error)?;
        Ok(())
    }

    pub fn objects_by_id(&self) -> Result<HashMap<String, StoredObject>> {
        Ok(self
            .all_objects()?
            .into_iter()
            .map(|stored| (stored.object.id.clone(), stored))
            .collect())
    }
}

fn idempotency_digest(object: &VerifiedObject) -> Option<&str> {
    match &object.payload {
        ObjectPayload::Post(post) => post.idempotency_digest.as_deref(),
        _ => None,
    }
}

fn enforce_object_capacity(source: SourceKind, total: u64, remote: u64) -> Result<()> {
    if total >= MAX_INDEX_OBJECTS {
        return Err(MmError::limit("local object index is full"));
    }
    if source == SourceKind::Remote && remote >= MAX_REMOTE_INDEX_OBJECTS {
        return Err(MmError::limit(
            "remote object index is full; local capacity remains reserved",
        ));
    }
    Ok(())
}

fn db_error(error: impl std::fmt::Display) -> MmError {
    MmError::internal(format!("local index error: {error}"))
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use ed25519_dalek::SigningKey;
    use iroh::SecretKey;
    use tempfile::tempdir;

    use crate::model::{ObjectPayload, PostV1, ThreadRootV1, TopicRootV1, sign_object};

    use super::*;

    fn key() -> SigningKey {
        SigningKey::from_bytes(&SecretKey::generate().to_bytes())
    }

    #[test]
    fn relationships_and_duplicates_are_enforced() -> Result<()> {
        let directory = tempdir()?;
        let index = Index::open(&directory.path().join("index.redb"))?;
        let signing = key();
        let topic = sign_object(
            ObjectPayload::TopicRoot(TopicRootV1 {
                title: "Test topic".into(),
                description: "A useful description".into(),
                tags: vec!["area:test".into()],
                references: vec![],
                created_at: Utc::now(),
                author_label: None,
            }),
            &signing,
        )?;
        assert!(
            index
                .put_object(topic.clone(), SourceKind::Local, None)?
                .inserted
        );
        assert!(
            !index
                .put_object(topic.clone(), SourceKind::Local, None)?
                .inserted
        );

        let thread = sign_object(
            ObjectPayload::ThreadRoot(ThreadRootV1 {
                topic_id: topic.id.clone(),
                title: "Thread".into(),
                body: "Opening".into(),
                attachments: vec![],
                references: vec![],
                created_at: Utc::now(),
                author_label: None,
            }),
            &signing,
        )?;
        index.put_object(thread.clone(), SourceKind::Local, None)?;
        let post = sign_object(
            ObjectPayload::Post(PostV1 {
                topic_id: topic.id,
                thread_id: thread.id,
                reply_to: None,
                body: "Reply".into(),
                attachments: vec![],
                created_at: Utc::now(),
                idempotency_digest: None,
                author_label: None,
            }),
            &signing,
        )?;
        index.put_object(post, SourceKind::Local, None)?;
        assert_eq!(index.object_count()?, 3);
        Ok(())
    }

    #[test]
    fn remote_capacity_reserves_headroom_for_local_objects() -> Result<()> {
        let error = enforce_object_capacity(
            SourceKind::Remote,
            MAX_REMOTE_INDEX_OBJECTS,
            MAX_REMOTE_INDEX_OBJECTS,
        )
        .err()
        .ok_or_else(|| std::io::Error::other("remote limit was not enforced"))?;
        assert_eq!(error.code, crate::error::ErrorCode::LimitExceeded);
        assert!(
            enforce_object_capacity(
                SourceKind::Local,
                MAX_REMOTE_INDEX_OBJECTS,
                MAX_REMOTE_INDEX_OBJECTS,
            )
            .is_ok()
        );
        assert!(
            enforce_object_capacity(
                SourceKind::Local,
                MAX_INDEX_OBJECTS,
                MAX_REMOTE_INDEX_OBJECTS,
            )
            .is_err()
        );
        Ok(())
    }
}
