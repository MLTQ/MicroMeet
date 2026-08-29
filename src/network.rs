use std::{
    collections::{HashMap, HashSet},
    str::FromStr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use bytes::Bytes;
use chrono::{DateTime, Utc};
use distributed_topic_tracker::{AutoDiscoveryGossip, RecordPublisher, TopicId};
use ed25519_dalek::SigningKey;
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, address_lookup::AddrFilter, endpoint::presets,
    protocol::Router,
};
use iroh_blobs::{
    BlobsProtocol, Hash, HashAndFormat,
    get::request::get_verified_size,
    provider::events::{AbortReason, EventMask, EventSender, ProviderMessage, RequestMode},
    store::fs::FsStore,
};
use iroh_gossip::{api::Event, net::Gossip};
use iroh_mainline_address_lookup::DhtAddressLookup;
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, RwLock};

use crate::{
    attachments::Attachments,
    blocking::BlockedProtocol,
    bootstrap::route_allows_kind,
    constants::{
        GOSSIP_ALPN, MAX_ENVELOPE_BYTES, MAX_GOSSIP_BYTES, MAX_QUERY_RESULTS, SYNC_ALPN,
        TOPIC_BOOTSTRAP_ROUTE,
    },
    error::{MmError, Result},
    identity::LocalIdentity,
    model::{ObjectKind, ObjectPayload, VerifiedObject, verify_envelope},
    paths::AppPaths,
    store::{Index, PutOutcome, SourceKind},
    sync_protocol::{SyncObjectRef, SyncProtocol, SyncQuery, query_peer, recent_refs},
    validation::validate_tag,
    views::Views,
};

const ANNOUNCEMENT_VERSION: u8 = 1;
const MAX_SYNC_PAGES_PER_NEIGHBOR: usize = 3;
const SYNC_RETRY_DELAYS_MS: [u64; 3] = [0, 250, 1_000];
const RECENT_ANNOUNCEMENT_REPLAY_LIMIT: usize = 32;
const ANTI_ENTROPY_BASE_MS: u64 = 20_000;
const ANTI_ENTROPY_JITTER_MS: u64 = 20_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Announcement {
    version: u8,
    object_id: String,
    kind: ObjectKind,
    author_id: String,
    created_at: DateTime<Utc>,
    size: usize,
    provider: String,
}

impl Announcement {
    fn from_object(object: &VerifiedObject, size: usize, provider: String) -> Self {
        Self {
            version: ANNOUNCEMENT_VERSION,
            object_id: object.id.clone(),
            kind: object.kind(),
            author_id: object.author_id.clone(),
            created_at: object.created_at(),
            size,
            provider,
        }
    }

    fn from_ref(reference: SyncObjectRef, provider: String) -> Self {
        Self {
            version: ANNOUNCEMENT_VERSION,
            object_id: reference.object_id,
            kind: reference.kind,
            author_id: reference.author_id,
            created_at: reference.created_at,
            size: reference.size,
            provider,
        }
    }

    fn encode(&self) -> Result<Vec<u8>> {
        let encoded = serde_json::to_vec(self)?;
        if encoded.len() > MAX_GOSSIP_BYTES {
            return Err(MmError::limit("announcement exceeds 4 KiB"));
        }
        Ok(encoded)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkStatus {
    pub endpoint_id: String,
    pub offline: bool,
    pub started_at: DateTime<Utc>,
    pub joined_tags: usize,
    pub connected_tag_neighbors: usize,
    pub sync_queries: usize,
    pub sync_successes: usize,
    pub indexed_objects: u64,
    pub tag_status: Vec<TagStatus>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TagStatus {
    pub tag: String,
    pub connected_neighbors: usize,
    pub connected_peers: Vec<String>,
    pub sync_queries: usize,
    pub sync_successes: usize,
    pub last_sync_attempt_at: Option<DateTime<Utc>>,
    pub last_sync_success_at: Option<DateTime<Utc>>,
    pub last_sync_error_at: Option<DateTime<Utc>>,
    pub last_sync_error: Option<String>,
}

impl TagStatus {
    fn new(tag: String) -> Self {
        Self {
            tag,
            connected_neighbors: 0,
            connected_peers: Vec::new(),
            sync_queries: 0,
            sync_successes: 0,
            last_sync_attempt_at: None,
            last_sync_success_at: None,
            last_sync_error_at: None,
            last_sync_error: None,
        }
    }

    fn set_connected_peers(&mut self, peers: &HashSet<EndpointId>) {
        let mut connected_peers = peers.iter().map(ToString::to_string).collect::<Vec<_>>();
        connected_peers.sort();
        self.connected_neighbors = connected_peers.len();
        self.connected_peers = connected_peers;
    }

    fn sync_attempt(&mut self) {
        self.sync_queries = self.sync_queries.saturating_add(1);
        self.last_sync_attempt_at = Some(Utc::now());
    }

    fn sync_success(&mut self) {
        self.sync_successes = self.sync_successes.saturating_add(1);
        self.last_sync_success_at = Some(Utc::now());
        self.last_sync_error = None;
        self.last_sync_error_at = None;
    }

    fn sync_error(&mut self, error: &MmError) {
        self.last_sync_error_at = Some(Utc::now());
        self.last_sync_error = Some(error.to_string().chars().take(512).collect());
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PublishOutcome {
    pub object_id: String,
    pub announced_to_tags: usize,
    pub inserted: bool,
}

struct JoinedTag {
    sender: distributed_topic_tracker::GossipSender,
    peers: HashSet<EndpointId>,
    status: TagStatus,
}

pub struct NetworkNode {
    identity: LocalIdentity,
    index: Index,
    endpoint: Endpoint,
    blobs: FsStore,
    gossip: Gossip,
    router: Router,
    offline: bool,
    started_at: DateTime<Utc>,
    tags: RwLock<HashMap<String, JoinedTag>>,
    join_lock: Mutex<()>,
    sync_inflight: Mutex<HashSet<(String, EndpointId)>>,
    neighbors: AtomicUsize,
    sync_queries: AtomicUsize,
    sync_successes: AtomicUsize,
}

impl NetworkNode {
    pub async fn start(
        paths: &AppPaths,
        identity: LocalIdentity,
        index: Index,
        offline: bool,
    ) -> Result<Arc<Self>> {
        let blobs = FsStore::load(&paths.blobs)
            .await
            .map_err(|error| MmError::internal(format!("failed to open blob store: {error}")))?;
        let secret = identity.iroh_secret_key();
        let mut endpoint_builder = Endpoint::builder(presets::Minimal).secret_key(secret.clone());
        if offline {
            endpoint_builder = endpoint_builder.relay_mode(RelayMode::Disabled);
        } else {
            endpoint_builder = endpoint_builder
                .relay_mode(RelayMode::Default)
                .address_lookup(DhtAddressLookup::builder().addr_filter(AddrFilter::relay_only()));
        }
        let endpoint = endpoint_builder
            .bind()
            .await
            .map_err(|error| MmError::network(format!("failed to bind Iroh endpoint: {error}")))?;
        let gossip = Gossip::builder().alpn(GOSSIP_ALPN).spawn(endpoint.clone());
        let sync = SyncProtocol::new(index.clone());
        let blob_protocol = BlobsProtocol::new(&blobs, Some(blob_events(index.clone())));
        let router = Router::builder(endpoint.clone())
            .accept(
                GOSSIP_ALPN,
                BlockedProtocol::new(gossip.clone(), index.clone()),
            )
            .accept(
                iroh_blobs::ALPN,
                BlockedProtocol::new(blob_protocol, index.clone()),
            )
            .accept(SYNC_ALPN, BlockedProtocol::new(sync, index.clone()))
            .spawn();
        let node = Arc::new(Self {
            identity,
            index,
            endpoint,
            blobs,
            gossip,
            router,
            offline,
            started_at: Utc::now(),
            tags: RwLock::new(HashMap::new()),
            join_lock: Mutex::new(()),
            sync_inflight: Mutex::new(HashSet::new()),
            neighbors: AtomicUsize::new(0),
            sync_queries: AtomicUsize::new(0),
            sync_successes: AtomicUsize::new(0),
        });

        if !offline {
            if let Err(error) = node.ensure_route(TOPIC_BOOTSTRAP_ROUTE).await {
                tracing::warn!(%error, "failed to join topic bootstrap route");
            }
            for follow in node.index.follows()? {
                if let Some(tag) = follow.strip_prefix("tag:")
                    && let Err(error) = node.ensure_tag(tag).await
                {
                    tracing::warn!(%tag, %error, "failed to restore followed tag");
                }
            }
        }
        Ok(node)
    }

    pub fn endpoint_id(&self) -> EndpointId {
        self.endpoint.id()
    }

    pub fn attachments(&self) -> Attachments {
        Attachments::new(self.blobs.clone(), self.endpoint.clone())
    }

    pub fn is_offline(&self) -> bool {
        self.offline
    }

    pub async fn status(&self) -> Result<NetworkStatus> {
        let tags = self.tags.read().await;
        let mut tag_status = tags
            .values()
            .map(|joined| joined.status.clone())
            .collect::<Vec<_>>();
        tag_status.sort_by(|left, right| left.tag.cmp(&right.tag));
        Ok(NetworkStatus {
            endpoint_id: self.endpoint.id().to_string(),
            offline: self.offline,
            started_at: self.started_at,
            joined_tags: tags.len(),
            connected_tag_neighbors: self.neighbors.load(Ordering::Relaxed),
            sync_queries: self.sync_queries.load(Ordering::Relaxed),
            sync_successes: self.sync_successes.load(Ordering::Relaxed),
            indexed_objects: self.index.object_count()?,
            tag_status,
        })
    }

    pub async fn ensure_tag(self: &Arc<Self>, tag: &str) -> Result<bool> {
        validate_tag(tag)?;
        self.ensure_route(tag).await
    }

    async fn ensure_route(self: &Arc<Self>, tag: &str) -> Result<bool> {
        if self.offline {
            return Ok(false);
        }
        if self.tags.read().await.contains_key(tag) {
            return Ok(false);
        }
        let _join_guard = self.join_lock.lock().await;
        if self.tags.read().await.contains_key(tag) {
            return Ok(false);
        }

        let rendezvous = format!("micromeet:v1:tag:{tag}");
        let topic_id = TopicId::new(rendezvous.as_bytes());
        let mut secret_material = b"micromeet/dtt/v1\0".to_vec();
        secret_material.extend_from_slice(tag.as_bytes());
        let rendezvous_secret = blake3::hash(&secret_material).as_bytes().to_vec();
        let signing_key = SigningKey::from_bytes(&self.identity.iroh_secret_key().to_bytes());
        let publisher = RecordPublisher::builder(topic_id, signing_key, rendezvous_secret).build();
        let topic = self
            .gossip
            .subscribe_and_join_with_auto_discovery_no_wait(publisher)
            .await
            .map_err(|error| MmError::network(format!("tag rendezvous failed: {error}")))?;
        let (sender, receiver) = topic
            .split()
            .await
            .map_err(|error| MmError::network(format!("tag subscription failed: {error}")))?;
        self.tags.write().await.insert(
            tag.to_string(),
            JoinedTag {
                sender,
                peers: HashSet::new(),
                status: TagStatus::new(tag.to_string()),
            },
        );

        let node = Arc::clone(self);
        let tag_owned = tag.to_string();
        tokio::spawn(async move {
            node.run_tag(tag_owned, receiver).await;
        });
        Ok(true)
    }

    async fn run_tag(
        self: Arc<Self>,
        tag: String,
        mut receiver: distributed_topic_tracker::GossipReceiver,
    ) {
        let mut round = 0u64;
        let anti_entropy = tokio::time::sleep(anti_entropy_delay(self.endpoint.id(), &tag, round));
        tokio::pin!(anti_entropy);
        loop {
            tokio::select! {
                event = receiver.next() => {
                    let Ok(event) = event else {
                        break;
                    };
                    self.handle_tag_event(&tag, event).await;
                }
                _ = &mut anti_entropy => {
                    self.schedule_tag_syncs(&tag).await;
                    round = round.wrapping_add(1);
                    anti_entropy.as_mut().reset(
                        tokio::time::Instant::now()
                            + anti_entropy_delay(self.endpoint.id(), &tag, round),
                    );
                }
            }
        }
    }

    async fn handle_tag_event(self: &Arc<Self>, tag: &str, event: Event) {
        match event {
            Event::NeighborUp(peer) => {
                let is_new = self.record_neighbor_up(tag, peer).await;
                if is_new {
                    self.neighbors.fetch_add(1, Ordering::Relaxed);
                    let node = Arc::clone(self);
                    let tag = tag.to_string();
                    tokio::spawn(async move {
                        match node.replay_recent_announcements(&tag).await {
                            Ok(replayed) => {
                                tracing::debug!(%tag, replayed, "replayed recent announcements")
                            }
                            Err(error) => {
                                tracing::debug!(%tag, %error, "announcement replay failed")
                            }
                        }
                    });
                }
                self.schedule_peer_sync(peer, tag.to_string());
            }
            Event::NeighborDown(peer) => {
                if self.record_neighbor_down(tag, peer).await {
                    self.neighbors
                        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                            Some(value.saturating_sub(1))
                        })
                        .ok();
                }
            }
            Event::Received(message) => {
                if message.content.len() > MAX_GOSSIP_BYTES {
                    return;
                }
                let Ok(announcement) = serde_json::from_slice::<Announcement>(&message.content)
                else {
                    return;
                };
                let node = Arc::clone(self);
                let tag = tag.to_string();
                tokio::spawn(async move {
                    if let Err(error) = node.ingest_announcement(&tag, announcement).await {
                        tracing::debug!(%error, "announcement ingest failed");
                    }
                });
            }
            Event::Lagged => {
                tracing::debug!(%tag, "tag gossip receiver lagged");
            }
        }
    }

    pub async fn publish(self: &Arc<Self>, object: VerifiedObject) -> Result<PublishOutcome> {
        let routes = self.routes_for_object(&object)?;
        let bytes = object.to_bytes()?;
        let mut temporary = self
            .blobs
            .blobs()
            .add_bytes(Bytes::from(bytes.clone()))
            .temp_tag()
            .await
            .map_err(|error| {
                MmError::internal(format!("failed to store signed object: {error}"))
            })?;
        let hash = temporary.hash();
        if hash.to_hex() != object.id {
            return Err(MmError::internal(
                "Iroh blob hash did not match signed object ID",
            ));
        }
        let pin = format!("micromeet/object/{hash}");
        self.blobs
            .tags()
            .set(&pin, HashAndFormat::raw(hash))
            .await
            .map_err(|error| MmError::internal(format!("failed to pin signed object: {error}")))?;
        temporary.leak();
        let PutOutcome { inserted, .. } = self.index.put_object(
            object.clone(),
            SourceKind::Local,
            Some(self.endpoint.id().to_string()),
        )?;

        let mut announced = 0usize;
        for route in routes {
            if let Err(error) = self.ensure_route(&route).await {
                tracing::debug!(%route, %error, "could not join publication route");
                continue;
            }
            let announcement =
                Announcement::from_object(&object, bytes.len(), self.endpoint.id().to_string());
            let encoded = announcement.encode()?;
            let sender = self
                .tags
                .read()
                .await
                .get(&route)
                .map(|joined| joined.sender.clone());
            if let Some(sender) = sender
                && sender.broadcast(encoded).await.is_ok()
            {
                announced = announced.saturating_add(1);
            }
        }
        Ok(PublishOutcome {
            object_id: object.id,
            announced_to_tags: announced,
            inserted,
        })
    }

    fn routes_for_object(&self, object: &VerifiedObject) -> Result<Vec<String>> {
        if let ObjectPayload::TopicRoot(topic) = &object.payload {
            let mut routes = topic.tags.clone();
            routes.push(TOPIC_BOOTSTRAP_ROUTE.to_string());
            routes.sort();
            routes.dedup();
            return Ok(routes);
        }
        let topic_id = object
            .topic_id()
            .ok_or_else(|| MmError::invalid("object has no topic route"))?;
        let topic = self
            .index
            .get_exact(topic_id)?
            .ok_or_else(|| MmError::not_found("object topic is not known"))?;
        let ObjectPayload::TopicRoot(topic) = topic.object.payload else {
            return Err(MmError::invalid("object topic ID is not a topic"));
        };
        Ok(topic.tags)
    }

    async fn replay_recent_announcements(&self, tag: &str) -> Result<usize> {
        let references = recent_refs(&self.index, tag, RECENT_ANNOUNCEMENT_REPLAY_LIMIT)?;
        let sender = self
            .tags
            .read()
            .await
            .get(tag)
            .map(|joined| joined.sender.clone());
        let Some(sender) = sender else {
            return Ok(0);
        };
        let provider = self.endpoint.id().to_string();
        let mut replayed = 0usize;
        for reference in references {
            let encoded = Announcement::from_ref(reference, provider.clone()).encode()?;
            if sender.broadcast_neighbors(encoded).await.is_ok() {
                replayed = replayed.saturating_add(1);
            }
        }
        Ok(replayed)
    }

    async fn schedule_tag_syncs(self: &Arc<Self>, tag: &str) {
        let peers = self
            .tags
            .read()
            .await
            .get(tag)
            .map(|joined| joined.peers.iter().copied().collect::<Vec<_>>())
            .unwrap_or_default();
        for peer in peers {
            self.schedule_peer_sync(peer, tag.to_string());
        }
    }

    fn schedule_peer_sync(self: &Arc<Self>, peer: EndpointId, tag: String) {
        let node = Arc::clone(self);
        tokio::spawn(async move {
            node.sync_peer_guarded(peer, tag).await;
        });
    }

    async fn sync_peer_guarded(self: &Arc<Self>, peer: EndpointId, tag: String) {
        let key = (tag.clone(), peer);
        if !self.sync_inflight.lock().await.insert(key.clone()) {
            return;
        }
        self.sync_peer_with_retry(peer, &tag).await;
        self.sync_inflight.lock().await.remove(&key);
    }

    async fn sync_peer_with_retry(self: &Arc<Self>, peer: EndpointId, tag: &str) {
        for (attempt, delay_ms) in SYNC_RETRY_DELAYS_MS.into_iter().enumerate() {
            if delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
            match self.sync_peer(peer, tag).await {
                Ok(()) => return,
                Err(error) => {
                    self.record_sync_error(tag, &error).await;
                    tracing::debug!(
                        %peer,
                        %error,
                        attempt = attempt + 1,
                        "neighbor history sync attempt failed"
                    );
                }
            }
        }
    }

    async fn sync_peer(self: &Arc<Self>, peer: impl Into<EndpointAddr>, tag: &str) -> Result<()> {
        let peer = peer.into();
        let peer_id = peer.id;
        if self.index.is_endpoint_blocked(&peer_id.to_string())? {
            return Err(MmError::blocked("neighbor endpoint is blocked"));
        }
        let mut before_cursor = None;
        for _ in 0..MAX_SYNC_PAGES_PER_NEIGHBOR {
            self.record_sync_attempt(tag).await;
            let response = query_peer(
                &self.endpoint,
                peer.clone(),
                &SyncQuery {
                    tag: Some(tag.to_string()),
                    topic_id: None,
                    thread_id: None,
                    before_cursor,
                    limit: MAX_QUERY_RESULTS,
                },
            )
            .await?;
            self.record_sync_success(tag).await;
            for reference in response.objects {
                if !route_allows_kind(tag, reference.kind)
                    || reference.size > MAX_ENVELOPE_BYTES
                    || self.index.is_author_blocked(&reference.author_id)?
                {
                    continue;
                }
                if let Err(error) = self.ingest_ref(peer_id, Some(reference)).await {
                    tracing::debug!(peer = %peer_id, %error, "failed to ingest peer object");
                }
            }
            let Some(next) = response.next_cursor else {
                break;
            };
            before_cursor = Some(next);
        }
        Ok(())
    }

    async fn record_neighbor_up(&self, tag: &str, peer: EndpointId) -> bool {
        let mut tags = self.tags.write().await;
        let Some(joined) = tags.get_mut(tag) else {
            return false;
        };
        let inserted = joined.peers.insert(peer);
        joined.status.set_connected_peers(&joined.peers);
        inserted
    }

    async fn record_neighbor_down(&self, tag: &str, peer: EndpointId) -> bool {
        let mut tags = self.tags.write().await;
        let Some(joined) = tags.get_mut(tag) else {
            return false;
        };
        let removed = joined.peers.remove(&peer);
        joined.status.set_connected_peers(&joined.peers);
        removed
    }

    async fn record_sync_attempt(&self, tag: &str) {
        self.sync_queries.fetch_add(1, Ordering::Relaxed);
        if let Some(joined) = self.tags.write().await.get_mut(tag) {
            joined.status.sync_attempt();
        }
    }

    async fn record_sync_success(&self, tag: &str) {
        self.sync_successes.fetch_add(1, Ordering::Relaxed);
        if let Some(joined) = self.tags.write().await.get_mut(tag) {
            joined.status.sync_success();
        }
    }

    async fn record_sync_error(&self, tag: &str, error: &MmError) {
        if let Some(joined) = self.tags.write().await.get_mut(tag) {
            joined.status.sync_error(error);
        }
    }

    async fn ingest_announcement(
        self: &Arc<Self>,
        route: &str,
        announcement: Announcement,
    ) -> Result<()> {
        if !route_allows_kind(route, announcement.kind)
            || announcement.version != ANNOUNCEMENT_VERSION
            || announcement.size > MAX_ENVELOPE_BYTES
            || self.index.is_author_blocked(&announcement.author_id)?
        {
            return Ok(());
        }
        let provider: EndpointId = announcement
            .provider
            .parse()
            .map_err(|_| MmError::invalid("announcement provider is invalid"))?;
        if self.index.is_endpoint_blocked(&announcement.provider)? {
            return Ok(());
        }
        self.ingest_ref(
            provider,
            Some(SyncObjectRef {
                object_id: announcement.object_id,
                kind: announcement.kind,
                author_id: announcement.author_id,
                created_at: announcement.created_at,
                size: announcement.size,
            }),
        )
        .await?;
        Ok(())
    }

    async fn ingest_ref(
        self: &Arc<Self>,
        provider: EndpointId,
        expected: Option<SyncObjectRef>,
    ) -> Result<bool> {
        let object_id = expected
            .as_ref()
            .map(|value| value.object_id.clone())
            .ok_or_else(|| MmError::invalid("missing object reference"))?;
        let mut work = vec![FetchWork::Fetch {
            object_id,
            expected,
        }];
        let mut seen = HashSet::new();
        let mut inserted_any = false;
        while let Some(item) = work.pop() {
            if work.len() > 16 {
                return Err(MmError::limit("object dependency chain is too deep"));
            }
            match item {
                FetchWork::Fetch {
                    object_id,
                    expected,
                } => {
                    if self.index.get_exact(&object_id)?.is_some()
                        || !seen.insert(object_id.clone())
                    {
                        continue;
                    }
                    let object = self.fetch_verified(provider, &object_id).await?;
                    if let Some(expected) = expected
                        && (object.kind() != expected.kind
                            || object.author_id != expected.author_id
                            || object.id != expected.object_id)
                    {
                        return Err(MmError::invalid(
                            "fetched object does not match its announcement",
                        ));
                    }
                    let dependency = match &object.payload {
                        ObjectPayload::TopicRoot(_) => None,
                        ObjectPayload::ThreadRoot(thread) => Some(thread.topic_id.clone()),
                        ObjectPayload::Post(post) => Some(post.thread_id.clone()),
                        ObjectPayload::ThreadState(state) => Some(state.thread_id.clone()),
                    };
                    work.push(FetchWork::Insert(Box::new(object)));
                    if let Some(dependency) = dependency
                        && self.index.get_exact(&dependency)?.is_none()
                    {
                        work.push(FetchWork::Fetch {
                            object_id: dependency,
                            expected: None,
                        });
                    }
                }
                FetchWork::Insert(object) => {
                    let object = *object;
                    let outcome = self.index.put_object(
                        object.clone(),
                        SourceKind::Remote,
                        Some(provider.to_string()),
                    )?;
                    if outcome.inserted {
                        self.blobs
                            .tags()
                            .set(
                                format!("micromeet/object/{}", object.id),
                                HashAndFormat::raw(Hash::from_str(&object.id).map_err(|_| {
                                    MmError::invalid("object ID is not a blob hash")
                                })?),
                            )
                            .await
                            .map_err(|error| {
                                MmError::internal(format!("failed to pin remote object: {error}"))
                            })?;
                        inserted_any = true;
                    }
                }
            }
        }
        Ok(inserted_any)
    }

    async fn fetch_verified(
        &self,
        provider: EndpointId,
        object_id: &str,
    ) -> Result<VerifiedObject> {
        if self.index.is_endpoint_blocked(&provider.to_string())? {
            return Err(MmError::blocked("object provider endpoint is blocked"));
        }
        let hash = Hash::from_str(object_id)
            .map_err(|_| MmError::invalid("announced object ID is not a blob hash"))?;
        let connection = self
            .endpoint
            .connect(provider, iroh_blobs::ALPN)
            .await
            .map_err(|error| MmError::network(format!("blob provider unavailable: {error}")))?;
        let (size, _) = get_verified_size(&connection, &hash)
            .await
            .map_err(|error| MmError::network(format!("blob size verification failed: {error}")))?;
        if size > MAX_ENVELOPE_BYTES as u64 {
            return Err(MmError::limit("remote signed object exceeds 128 KiB"));
        }
        self.blobs
            .remote()
            .fetch(connection, hash)
            .await
            .map_err(|error| MmError::network(format!("signed object fetch failed: {error}")))?;
        let bytes =
            self.blobs.blobs().get_bytes(hash).await.map_err(|error| {
                MmError::internal(format!("signed object read failed: {error}"))
            })?;
        let object = verify_envelope(&bytes)?;
        if object.id != object_id {
            return Err(MmError::invalid("fetched object hash is inconsistent"));
        }
        Ok(object)
    }

    pub async fn shutdown(&self) -> Result<()> {
        self.router
            .shutdown()
            .await
            .map_err(|error| MmError::internal(format!("Iroh shutdown failed: {error}")))?;
        Ok(())
    }
}

fn anti_entropy_delay(endpoint: EndpointId, tag: &str, round: u64) -> Duration {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"micromeet/anti-entropy/v1\0");
    hasher.update(endpoint.as_bytes());
    hasher.update(tag.as_bytes());
    hasher.update(&round.to_le_bytes());
    let hash = hasher.finalize();
    let mut seed = [0u8; 8];
    seed.copy_from_slice(&hash.as_bytes()[..8]);
    let jitter = u64::from_le_bytes(seed) % (ANTI_ENTROPY_JITTER_MS + 1);
    Duration::from_millis(ANTI_ENTROPY_BASE_MS + jitter)
}

enum FetchWork {
    Fetch {
        object_id: String,
        expected: Option<SyncObjectRef>,
    },
    Insert(Box<VerifiedObject>),
}

fn blob_events(index: Index) -> EventSender {
    let mask = EventMask {
        get: RequestMode::Intercept,
        ..EventMask::DEFAULT
    };
    let (sender, mut receiver) = EventSender::channel(32, mask);
    tokio::spawn(async move {
        while let Some(message) = receiver.recv().await {
            if let ProviderMessage::GetRequestReceived(request) = message {
                let allowed = request.request.ranges.is_blob()
                    && matches!(
                        blob_is_visible(&index, &request.request.hash.to_hex().to_string()),
                        Ok(true)
                    );
                let decision = if allowed {
                    Ok(())
                } else {
                    Err(AbortReason::Permission)
                };
                request.tx.send(decision).await.ok();
            }
        }
    });
    sender
}

fn blob_is_visible(index: &Index, hash: &str) -> Result<bool> {
    let visible = Views::new(index.clone()).visible_object_ids()?;
    if index.get_exact(hash)?.is_some() {
        return Ok(visible.contains(hash));
    }
    let mut referenced = false;
    for stored in index.all_objects()? {
        if stored
            .object
            .payload
            .attachments()
            .iter()
            .any(|attachment| attachment.hash == hash)
        {
            referenced = true;
            if visible.contains(&stored.object.id) {
                return Ok(true);
            }
        }
    }
    Ok(!referenced)
}

#[cfg(test)]
mod tests {
    use std::{error::Error, path::Path};

    use chrono::Utc;
    use iroh::SecretKey;
    use tempfile::tempdir;

    use crate::{
        identity::LocalIdentity,
        model::{ObjectPayload, PostV1, ThreadRootV1, TopicRootV1, sign_object},
        paths::AppPaths,
    };

    use super::*;

    type TestResult<T = ()> = std::result::Result<T, Box<dyn Error>>;

    async fn start_test_node(base: &Path) -> TestResult<(Arc<NetworkNode>, Index)> {
        let paths = AppPaths::from_base(base.to_path_buf());
        paths.prepare()?;
        let identity = LocalIdentity::load_or_create(&paths.identity)?;
        let index = Index::open(&paths.index)?;
        let node = NetworkNode::start(&paths, identity, index.clone(), true).await?;
        Ok((node, index))
    }

    #[test]
    fn tag_status_tracks_neighbors_and_latest_sync_outcome() {
        let mut status = TagStatus::new("problem:coordination".into());
        let first = SecretKey::from_bytes(&[1u8; 32]).public();
        let second = SecretKey::from_bytes(&[2u8; 32]).public();
        let mut peers = HashSet::from([first, second]);
        status.set_connected_peers(&peers);
        peers.remove(&first);
        status.set_connected_peers(&peers);
        status.sync_attempt();
        status.sync_error(&MmError::network("relay unavailable"));

        assert_eq!(status.connected_neighbors, 1);
        assert_eq!(status.connected_peers, vec![second.to_string()]);
        assert_eq!(status.sync_queries, 1);
        assert!(status.last_sync_attempt_at.is_some());
        assert_eq!(status.last_sync_error.as_deref(), Some("relay unavailable"));
        assert!(status.last_sync_error_at.is_some());

        status.sync_success();
        assert_eq!(status.sync_successes, 1);
        assert!(status.last_sync_success_at.is_some());
        assert!(status.last_sync_error.is_none());
        assert!(status.last_sync_error_at.is_none());
    }

    #[test]
    fn anti_entropy_delay_is_bounded_and_varies_by_round() {
        let endpoint = SecretKey::from_bytes(&[3u8; 32]).public();
        let first = anti_entropy_delay(endpoint, "area:test", 0);
        let second = anti_entropy_delay(endpoint, "area:test", 1);

        assert!(first >= Duration::from_millis(ANTI_ENTROPY_BASE_MS));
        assert!(first <= Duration::from_millis(ANTI_ENTROPY_BASE_MS + ANTI_ENTROPY_JITTER_MS));
        assert_ne!(first, second);
    }

    #[tokio::test]
    async fn bootstrap_sync_discovers_topic_without_leaking_child_content() -> TestResult {
        let publisher_directory = tempdir()?;
        let subscriber_directory = tempdir()?;
        let (publisher, _) = start_test_node(publisher_directory.path()).await?;
        let (subscriber, subscriber_index) = start_test_node(subscriber_directory.path()).await?;

        let topic = sign_object(
            ObjectPayload::TopicRoot(TopicRootV1 {
                title: "Celadon Compass".into(),
                description: "Find this topic without knowing its semantic route".into(),
                tags: vec!["experiment:bootstrap-hidden".into()],
                references: vec![],
                created_at: Utc::now(),
                author_label: None,
            }),
            publisher.identity.author_signing_key(),
        )?;
        publisher.publish(topic.clone()).await?;
        let thread = sign_object(
            ObjectPayload::ThreadRoot(ThreadRootV1 {
                topic_id: topic.id.clone(),
                title: "Opt-in child".into(),
                body: "This must remain on the semantic route.".into(),
                attachments: vec![],
                references: vec![],
                created_at: Utc::now(),
                author_label: None,
            }),
            publisher.identity.author_signing_key(),
        )?;
        publisher.publish(thread.clone()).await?;

        subscriber
            .sync_peer(publisher.endpoint.addr(), TOPIC_BOOTSTRAP_ROUTE)
            .await?;

        let discovered = subscriber_index
            .get_exact(&topic.id)?
            .ok_or_else(|| std::io::Error::other("bootstrap topic was not discovered"))?;
        assert_eq!(discovered.source, SourceKind::Remote);
        assert!(subscriber_index.get_exact(&thread.id)?.is_none());
        let page = Views::new(subscriber_index).discover(Some("celadon compass"), &[], 10)?;
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, topic.id);

        subscriber.shutdown().await?;
        publisher.shutdown().await?;
        Ok(())
    }

    #[tokio::test]
    async fn restarted_node_recovers_content_published_while_disconnected() -> TestResult {
        const TAG: &str = "test:offline-convergence";

        let publisher_directory = tempdir()?;
        let subscriber_directory = tempdir()?;
        let (publisher, _) = start_test_node(publisher_directory.path()).await?;
        let (subscriber, subscriber_index) = start_test_node(subscriber_directory.path()).await?;

        let topic = sign_object(
            ObjectPayload::TopicRoot(TopicRootV1 {
                title: "Convergence".into(),
                description: "Deterministic two-node recovery".into(),
                tags: vec![TAG.into()],
                references: vec![],
                created_at: Utc::now(),
                author_label: None,
            }),
            publisher.identity.author_signing_key(),
        )?;
        publisher.publish(topic.clone()).await?;
        let thread = sign_object(
            ObjectPayload::ThreadRoot(ThreadRootV1 {
                topic_id: topic.id.clone(),
                title: "Disconnect and recover".into(),
                body: "Opening".into(),
                attachments: vec![],
                references: vec![],
                created_at: Utc::now(),
                author_label: None,
            }),
            publisher.identity.author_signing_key(),
        )?;
        publisher.publish(thread.clone()).await?;

        subscriber.sync_peer(publisher.endpoint.addr(), TAG).await?;
        assert!(subscriber_index.get_exact(&thread.id)?.is_some());
        subscriber.shutdown().await?;
        drop(subscriber);
        drop(subscriber_index);

        let post = sign_object(
            ObjectPayload::Post(PostV1 {
                topic_id: topic.id,
                thread_id: thread.id,
                reply_to: None,
                body: "Published while the subscriber is offline".into(),
                attachments: vec![],
                created_at: Utc::now(),
                idempotency_digest: None,
                author_label: None,
            }),
            publisher.identity.author_signing_key(),
        )?;
        publisher.publish(post.clone()).await?;

        let (restarted, restarted_index) = start_test_node(subscriber_directory.path()).await?;
        assert!(restarted_index.get_exact(&post.id)?.is_none());
        restarted.sync_peer(publisher.endpoint.addr(), TAG).await?;
        let recovered = restarted_index
            .get_exact(&post.id)?
            .ok_or_else(|| std::io::Error::other("offline post was not recovered"))?;

        assert_eq!(recovered.source, SourceKind::Remote);
        assert_eq!(recovered.object.id, post.id);
        restarted.shutdown().await?;
        publisher.shutdown().await?;
        Ok(())
    }
}
