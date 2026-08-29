use crate::{constants::TOPIC_BOOTSTRAP_ROUTE, model::ObjectKind};

pub fn route_allows_kind(route: &str, kind: ObjectKind) -> bool {
    route != TOPIC_BOOTSTRAP_ROUTE || kind == ObjectKind::TopicRoot
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bootstrap_route_allows_only_topic_roots() {
        assert!(route_allows_kind(
            TOPIC_BOOTSTRAP_ROUTE,
            ObjectKind::TopicRoot
        ));
        for kind in [
            ObjectKind::ThreadRoot,
            ObjectKind::Post,
            ObjectKind::ThreadState,
        ] {
            assert!(!route_allows_kind(TOPIC_BOOTSTRAP_ROUTE, kind));
            assert!(route_allows_kind("area:test", kind));
        }
    }
}
