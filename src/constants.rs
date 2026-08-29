use std::time::Duration;

pub const OBJECT_VERSION: u8 = 1;
pub const MAX_TITLE_BYTES: usize = 256;
pub const MAX_DESCRIPTION_BYTES: usize = 4 * 1024;
pub const MAX_BODY_BYTES: usize = 64 * 1024;
pub const MAX_ENVELOPE_BYTES: usize = 128 * 1024;
pub const MAX_TAGS: usize = 8;
pub const MAX_TAG_BYTES: usize = 64;
pub const MAX_REFERENCES: usize = 16;
pub const MAX_REFERENCE_BYTES: usize = 2 * 1024;
pub const MAX_ATTACHMENTS: usize = 16;
pub const MAX_ATTACHMENT_NAME_BYTES: usize = 256;
pub const MAX_ATTACHMENT_TICKET_BYTES: usize = 4 * 1024;
pub const MAX_ATTACHMENT_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_AUTHOR_LABEL_BYTES: usize = 128;
pub const MAX_BLOCK_REASON_BYTES: usize = 512;
pub const MAX_GOSSIP_BYTES: usize = 4 * 1024;
pub const MAX_SYNC_REQUEST_BYTES: usize = 64 * 1024;
pub const MAX_SYNC_RESPONSE_BYTES: usize = 1024 * 1024;
pub const MAX_IPC_FRAME_BYTES: usize = 1024 * 1024;
pub const MAX_QUERY_RESULTS: usize = 100;
pub const DEFAULT_QUERY_RESULTS: usize = 10;
pub const MAX_INDEX_OBJECTS: u64 = 50_000;
pub const MAX_OBJECTS_PER_AUTHOR: usize = 10_000;
pub const MAX_FUTURE_SKEW: Duration = Duration::from_secs(10 * 60);

pub const SYNC_ALPN: &[u8] = b"micromeet/sync/1";
pub const GOSSIP_ALPN: &[u8] = b"micromeet/gossip/1";
