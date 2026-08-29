use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, Utc};
use iroh::{
    Endpoint, EndpointAddr,
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

use crate::{
    bootstrap::route_allows_kind,
    constants::{
        MAX_QUERY_RESULTS, MAX_SYNC_REQUEST_BYTES, MAX_SYNC_RESPONSE_BYTES, SYNC_ALPN,
        TOPIC_BOOTSTRAP_ROUTE,
    },
    error::{MmError, Result},
    model::{ObjectKind, ObjectPayload},
    store::{Index, StoredObject},
    views::Views,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncQuery {
    pub tag: Option<String>,
    pub topic_id: Option<String>,
    pub thread_id: Option<String>,
    pub before_cursor: Option<u64>,
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncObjectRef {
    pub object_id: String,
    pub kind: ObjectKind,
    pub author_id: String,
    pub created_at: DateTime<Utc>,
    pub size: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncResponse {
    pub as_of: DateTime<Utc>,
    pub partial: bool,
    pub next_cursor: Option<u64>,
    pub objects: Vec<SyncObjectRef>,
}

#[derive(Clone)]
pub struct SyncProtocol {
    index: Index,
    concurrent: std::sync::Arc<Semaphore>,
}

impl std::fmt::Debug for SyncProtocol {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SyncProtocol")
            .finish_non_exhaustive()
    }
}

impl SyncProtocol {
    pub fn new(index: Index) -> Self {
        Self {
            index,
            concurrent: std::sync::Arc::new(Semaphore::new(4)),
        }
    }

    fn query(&self, query: SyncQuery) -> Result<SyncResponse> {
        query_index(&self.index, query)
    }
}

pub(crate) fn recent_refs(index: &Index, tag: &str, limit: usize) -> Result<Vec<SyncObjectRef>> {
    Ok(query_index(
        index,
        SyncQuery {
            tag: Some(tag.to_string()),
            topic_id: None,
            thread_id: None,
            before_cursor: None,
            limit,
        },
    )?
    .objects)
}

fn query_index(index: &Index, query: SyncQuery) -> Result<SyncResponse> {
    if query.tag.is_none() && query.topic_id.is_none() && query.thread_id.is_none() {
        return Err(MmError::invalid("sync query requires a routing filter"));
    }
    let limit = query.limit.clamp(1, MAX_QUERY_RESULTS);
    let blocked = index.blocked_authors()?;
    let visible = Views::new(index.clone()).visible_object_ids()?;
    let objects = index.all_objects()?;
    let by_id: HashMap<&str, &StoredObject> = objects
        .iter()
        .map(|stored| (stored.object.id.as_str(), stored))
        .collect();
    let mut matching = objects
        .iter()
        .filter(|stored| visible.contains(&stored.object.id))
        .filter(|stored| {
            query
                .before_cursor
                .is_none_or(|cursor| stored.cursor < cursor)
        })
        .filter(|stored| matches_query(stored, &query, &by_id, &blocked))
        .collect::<Vec<_>>();
    matching.sort_by(|left, right| right.cursor.cmp(&left.cursor));
    let has_more = matching.len() > limit;
    matching.truncate(limit);
    let next_cursor = has_more
        .then(|| matching.last().map(|stored| stored.cursor))
        .flatten();
    matching.sort_by(|left, right| {
        left.object
            .kind()
            .dependency_order()
            .cmp(&right.object.kind().dependency_order())
            .then_with(|| left.cursor.cmp(&right.cursor))
    });
    let mut refs = Vec::with_capacity(matching.len());
    for stored in matching {
        refs.push(SyncObjectRef {
            object_id: stored.object.id.clone(),
            kind: stored.object.kind(),
            author_id: stored.object.author_id.clone(),
            created_at: stored.object.created_at(),
            size: stored.object.to_bytes()?.len(),
        });
    }
    Ok(SyncResponse {
        as_of: Utc::now(),
        partial: true,
        next_cursor,
        objects: refs,
    })
}

impl ProtocolHandler for SyncProtocol {
    async fn accept(&self, connection: Connection) -> std::result::Result<(), AcceptError> {
        let permit = self
            .concurrent
            .clone()
            .try_acquire_owned()
            .map_err(AcceptError::from_err)?;
        let (mut send, mut receive) = connection.accept_bi().await?;
        let request = receive
            .read_to_end(MAX_SYNC_REQUEST_BYTES)
            .await
            .map_err(AcceptError::from_err)?;
        let query: SyncQuery = serde_json::from_slice(&request).map_err(AcceptError::from_err)?;
        let response = self.query(query).map_err(AcceptError::from_err)?;
        let bytes = serde_json::to_vec(&response).map_err(AcceptError::from_err)?;
        if bytes.len() > MAX_SYNC_RESPONSE_BYTES {
            return Err(AcceptError::from_err(std::io::Error::other(
                "sync response exceeds protocol limit",
            )));
        }
        send.write_all(&bytes)
            .await
            .map_err(AcceptError::from_err)?;
        send.finish().map_err(AcceptError::from_err)?;
        drop(permit);
        connection.closed().await;
        Ok(())
    }
}

pub async fn query_peer(
    endpoint: &Endpoint,
    peer: impl Into<EndpointAddr>,
    query: &SyncQuery,
) -> Result<SyncResponse> {
    let connection = endpoint
        .connect(peer.into(), SYNC_ALPN)
        .await
        .map_err(|error| MmError::network(format!("peer sync connection failed: {error}")))?;
    let (mut send, mut receive) = connection
        .open_bi()
        .await
        .map_err(|error| MmError::network(format!("peer sync stream failed: {error}")))?;
    let bytes = serde_json::to_vec(query)?;
    if bytes.len() > MAX_SYNC_REQUEST_BYTES {
        return Err(MmError::limit("sync request exceeds 64 KiB"));
    }
    send.write_all(&bytes)
        .await
        .map_err(|error| MmError::network(format!("peer sync write failed: {error}")))?;
    send.finish()
        .map_err(|error| MmError::network(format!("peer sync finish failed: {error}")))?;
    let bytes = receive
        .read_to_end(MAX_SYNC_RESPONSE_BYTES)
        .await
        .map_err(|error| MmError::network(format!("peer sync response failed: {error}")))?;
    connection.close(0u32.into(), b"sync complete");
    let response: SyncResponse = serde_json::from_slice(&bytes)?;
    if response.objects.len() > MAX_QUERY_RESULTS {
        return Err(MmError::limit("peer returned too many sync references"));
    }
    Ok(response)
}

fn matches_query(
    stored: &StoredObject,
    query: &SyncQuery,
    by_id: &HashMap<&str, &StoredObject>,
    blocked: &BTreeSet<String>,
) -> bool {
    if query
        .topic_id
        .as_deref()
        .is_some_and(|topic| stored.object.topic_id() != Some(topic))
    {
        return false;
    }
    if query
        .thread_id
        .as_deref()
        .is_some_and(|thread| stored.object.thread_id() != Some(thread))
    {
        return false;
    }
    let Some(tag) = query.tag.as_deref() else {
        return true;
    };
    if !route_allows_kind(tag, stored.object.kind()) {
        return false;
    }
    if tag == TOPIC_BOOTSTRAP_ROUTE {
        return true;
    }
    let Some(topic_id) = stored.object.topic_id() else {
        return false;
    };
    let Some(topic) = by_id.get(topic_id) else {
        return false;
    };
    if blocked.contains(&topic.object.author_id) {
        return false;
    }
    matches!(
        &topic.object.payload,
        ObjectPayload::TopicRoot(root) if root.tags.iter().any(|candidate| candidate == tag)
    )
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use chrono::Utc;
    use ed25519_dalek::SigningKey;
    use iroh::{Endpoint, RelayMode, endpoint::presets, protocol::Router};
    use tempfile::tempdir;

    use crate::{
        constants::TOPIC_BOOTSTRAP_ROUTE,
        model::{ObjectKind, ObjectPayload, ThreadRootV1, TopicRootV1, sign_object},
        store::SourceKind,
    };

    use super::*;

    #[test]
    fn recent_refs_reuses_the_tag_visibility_filter() -> Result<()> {
        let directory = tempdir()?;
        let index = Index::open(&directory.path().join("index.redb"))?;
        let signing = SigningKey::from_bytes(&iroh::SecretKey::from_bytes(&[9u8; 32]).to_bytes());
        let included = sign_object(
            ObjectPayload::TopicRoot(TopicRootV1 {
                title: "Included".into(),
                description: "A matching topic".into(),
                tags: vec!["area:test".into()],
                references: vec![],
                created_at: Utc::now(),
                author_label: None,
            }),
            &signing,
        )?;
        let excluded = sign_object(
            ObjectPayload::TopicRoot(TopicRootV1 {
                title: "Excluded".into(),
                description: "A different route".into(),
                tags: vec!["area:other".into()],
                references: vec![],
                created_at: Utc::now(),
                author_label: None,
            }),
            &signing,
        )?;
        index.put_object(included.clone(), SourceKind::Local, None)?;
        index.put_object(excluded, SourceKind::Local, None)?;

        let references = recent_refs(&index, "area:test", 10)?;

        assert_eq!(references.len(), 1);
        assert_eq!(references[0].object_id, included.id);
        Ok(())
    }

    #[test]
    fn bootstrap_refs_include_all_topic_roots_and_exclude_children() -> Result<()> {
        let directory = tempdir()?;
        let index = Index::open(&directory.path().join("index.redb"))?;
        let signing = SigningKey::from_bytes(&iroh::SecretKey::from_bytes(&[8u8; 32]).to_bytes());
        let first = sign_object(
            ObjectPayload::TopicRoot(TopicRootV1 {
                title: "First".into(),
                description: "One semantic route".into(),
                tags: vec!["area:first".into()],
                references: vec![],
                created_at: Utc::now(),
                author_label: None,
            }),
            &signing,
        )?;
        let second = sign_object(
            ObjectPayload::TopicRoot(TopicRootV1 {
                title: "Second".into(),
                description: "Another semantic route".into(),
                tags: vec!["area:second".into()],
                references: vec![],
                created_at: Utc::now(),
                author_label: None,
            }),
            &signing,
        )?;
        let child = sign_object(
            ObjectPayload::ThreadRoot(ThreadRootV1 {
                topic_id: first.id.clone(),
                title: "Private until followed".into(),
                body: "Child traffic stays on semantic routes.".into(),
                attachments: vec![],
                references: vec![],
                created_at: Utc::now(),
                author_label: None,
            }),
            &signing,
        )?;
        for object in [&first, &second, &child] {
            index.put_object(object.clone(), SourceKind::Local, None)?;
        }

        let references = recent_refs(&index, TOPIC_BOOTSTRAP_ROUTE, 10)?;
        let ids = references
            .iter()
            .map(|reference| reference.object_id.as_str())
            .collect::<BTreeSet<_>>();

        assert_eq!(ids, BTreeSet::from([first.id.as_str(), second.id.as_str()]));
        assert!(
            references
                .iter()
                .all(|reference| reference.kind == ObjectKind::TopicRoot)
        );
        assert!(!ids.contains(child.id.as_str()));
        Ok(())
    }

    #[tokio::test]
    async fn response_remains_available_until_the_client_drains_it()
    -> std::result::Result<(), Box<dyn Error>> {
        let directory = tempdir()?;
        let index = Index::open(&directory.path().join("index.redb"))?;
        let server = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await?;
        let router = Router::builder(server)
            .accept(SYNC_ALPN, SyncProtocol::new(index))
            .spawn();
        let client = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await?;

        let connection = client.connect(router.endpoint().addr(), SYNC_ALPN).await?;
        let (mut send, mut receive) = connection.open_bi().await?;
        let request = serde_json::to_vec(&SyncQuery {
            tag: Some("area:test".into()),
            topic_id: None,
            thread_id: None,
            before_cursor: None,
            limit: 10,
        })?;
        send.write_all(&request).await?;
        send.finish()?;
        let bytes = receive.read_to_end(MAX_SYNC_RESPONSE_BYTES).await?;
        let response: SyncResponse = serde_json::from_slice(&bytes)?;

        connection.close(0u32.into(), b"test complete");
        client.close().await;
        router.shutdown().await?;

        assert!(response.objects.is_empty());
        Ok(())
    }
}
