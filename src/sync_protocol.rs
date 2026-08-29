use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, Utc};
use iroh::{
    Endpoint, EndpointId,
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

use crate::{
    constants::{MAX_QUERY_RESULTS, MAX_SYNC_REQUEST_BYTES, MAX_SYNC_RESPONSE_BYTES, SYNC_ALPN},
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
        if query.tag.is_none() && query.topic_id.is_none() && query.thread_id.is_none() {
            return Err(MmError::invalid("sync query requires a routing filter"));
        }
        let limit = query.limit.clamp(1, MAX_QUERY_RESULTS);
        let blocked = self.index.blocked_authors()?;
        let visible = Views::new(self.index.clone()).visible_object_ids()?;
        let objects = self.index.all_objects()?;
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
        Ok(())
    }
}

pub async fn query_peer(
    endpoint: &Endpoint,
    peer: EndpointId,
    query: &SyncQuery,
) -> Result<SyncResponse> {
    let connection = endpoint
        .connect(peer, SYNC_ALPN)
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
