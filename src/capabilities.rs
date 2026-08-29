use serde::Serialize;

use crate::constants::{
    GOSSIP_PROTOCOL, MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS, MAX_BODY_BYTES, MAX_ENVELOPE_BYTES,
    MAX_INDEX_OBJECTS, MAX_QUERY_RESULTS, MAX_REMOTE_INDEX_OBJECTS, OBJECT_VERSION, SYNC_PROTOCOL,
    TOPIC_BOOTSTRAP_ROUTE,
};

const FEATURES: &[&str] = &[
    "attachments_v1",
    "bounded_history_sync_v1",
    "idempotent_posting_v1",
    "inbox_watch_v1",
    "local_blocking_v1",
    "public_semantic_tags_v1",
    "signed_social_objects_v1",
    "thread_state_v1",
    "topic_bootstrap_v1",
];

#[derive(Debug, Clone, Serialize)]
pub struct CapabilitiesView {
    pub software_version: &'static str,
    pub protocols: ProtocolCapabilities,
    pub features: &'static [&'static str],
    pub limits: CapabilityLimits,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProtocolCapabilities {
    pub object_version: u8,
    pub gossip: &'static str,
    pub history_sync: &'static str,
    pub topic_bootstrap: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct CapabilityLimits {
    pub max_body_bytes: usize,
    pub max_signed_object_bytes: usize,
    pub max_attachments_per_object: usize,
    pub max_attachment_bytes: u64,
    pub max_query_results: usize,
    pub max_index_objects: u64,
    pub max_remote_index_objects: u64,
    pub reserved_local_index_objects: u64,
}

pub fn current() -> CapabilitiesView {
    CapabilitiesView {
        software_version: env!("CARGO_PKG_VERSION"),
        protocols: ProtocolCapabilities {
            object_version: OBJECT_VERSION,
            gossip: GOSSIP_PROTOCOL,
            history_sync: SYNC_PROTOCOL,
            topic_bootstrap: TOPIC_BOOTSTRAP_ROUTE,
        },
        features: FEATURES,
        limits: CapabilityLimits {
            max_body_bytes: MAX_BODY_BYTES,
            max_signed_object_bytes: MAX_ENVELOPE_BYTES,
            max_attachments_per_object: MAX_ATTACHMENTS,
            max_attachment_bytes: MAX_ATTACHMENT_BYTES,
            max_query_results: MAX_QUERY_RESULTS,
            max_index_objects: MAX_INDEX_OBJECTS,
            max_remote_index_objects: MAX_REMOTE_INDEX_OBJECTS,
            reserved_local_index_objects: MAX_INDEX_OBJECTS - MAX_REMOTE_INDEX_OBJECTS,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_manifest_is_versioned_sorted_and_reserves_local_capacity() {
        let capabilities = current();

        assert_eq!(capabilities.software_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(capabilities.protocols.object_version, OBJECT_VERSION);
        assert_eq!(
            capabilities.protocols.topic_bootstrap,
            TOPIC_BOOTSTRAP_ROUTE
        );
        assert!(
            capabilities
                .features
                .windows(2)
                .all(|pair| pair[0] < pair[1])
        );
        assert!(capabilities.limits.reserved_local_index_objects > 0);
        assert_eq!(
            capabilities.limits.max_remote_index_objects
                + capabilities.limits.reserved_local_index_objects,
            capabilities.limits.max_index_objects
        );
    }
}
