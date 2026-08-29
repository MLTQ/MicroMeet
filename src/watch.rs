use std::{collections::BTreeSet, time::Duration};

use serde_json::Value;

use crate::{
    api::{CommandRequest, RpcResponse},
    error::{MmError, Result},
    ipc,
    paths::AppPaths,
};

const MIN_POLL_MS: u64 = 100;
const MAX_POLL_MS: u64 = 60_000;

#[derive(Debug, Clone)]
pub struct WatchOptions {
    pub cursor: u64,
    pub limit: usize,
    pub poll_ms: u64,
    pub authors: BTreeSet<String>,
    pub topics: BTreeSet<String>,
    pub threads: BTreeSet<String>,
}

impl WatchOptions {
    fn validate(&self) -> Result<()> {
        if !(MIN_POLL_MS..=MAX_POLL_MS).contains(&self.poll_ms) {
            return Err(MmError::invalid(format!(
                "watch poll interval must be between {MIN_POLL_MS} and {MAX_POLL_MS} milliseconds"
            )));
        }
        for author in &self.authors {
            let Some(key) = author.strip_prefix("ed25519:") else {
                return Err(MmError::invalid(
                    "watch author must use ed25519:<64-character-hex-public-key>",
                ));
            };
            if !is_hex_id(key) {
                return Err(MmError::invalid(
                    "watch author must use ed25519:<64-character-hex-public-key>",
                ));
            }
        }
        for topic in &self.topics {
            if !is_hex_id(topic) {
                return Err(MmError::invalid(
                    "watch topic must be a complete 64-character hexadecimal object ID",
                ));
            }
        }
        for thread in &self.threads {
            if !is_hex_id(thread) {
                return Err(MmError::invalid(
                    "watch thread must be a complete 64-character hexadecimal object ID",
                ));
            }
        }
        Ok(())
    }
}

pub async fn run(paths: &AppPaths, mut options: WatchOptions, json: bool) -> Result<()> {
    if !json {
        return Err(MmError::invalid(
            "inbox watch requires --json because it emits newline-delimited JSON",
        ));
    }
    if let Err(error) = options.validate() {
        return emit_failure(RpcResponse::failure(error));
    }
    let interval = Duration::from_millis(options.poll_ms);
    loop {
        let response = match ipc::call(
            paths,
            CommandRequest::Inbox {
                cursor: options.cursor,
                limit: options.limit,
            },
        )
        .await
        {
            Ok(response) => response,
            Err(error) => RpcResponse::failure(error),
        };
        if !response.ok {
            return emit_failure(response);
        }
        let result = response.into_result()?;
        let (next_cursor, notices) = select_notices(&result, &options)?;
        options.cursor = next_cursor;
        for notice in notices {
            println!("{}", serde_json::to_string(&RpcResponse::success(notice))?);
        }

        if page_is_full(&result, options.limit) {
            continue;
        }
        tokio::select! {
            _ = tokio::signal::ctrl_c() => return Ok(()),
            _ = tokio::time::sleep(interval) => {}
        }
    }
}

fn emit_failure(response: RpcResponse) -> Result<()> {
    println!("{}", serde_json::to_string(&response)?);
    response.into_result().map(|_| ())
}

fn select_notices<'a>(page: &'a Value, options: &WatchOptions) -> Result<(u64, Vec<&'a Value>)> {
    let items = page
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| MmError::internal("inbox response omitted its items array"))?;
    let mut cursor = options.cursor;
    let mut selected = Vec::new();
    for notice in items {
        let notice_cursor = notice
            .get("cursor")
            .and_then(Value::as_u64)
            .ok_or_else(|| MmError::internal("inbox notice omitted its cursor"))?;
        cursor = cursor.max(notice_cursor);
        if matches_filters(notice, options) {
            selected.push(notice);
        }
    }
    if let Some(next) = page.get("next_cursor").and_then(Value::as_u64) {
        cursor = cursor.max(next);
    }
    Ok((cursor, selected))
}

fn matches_filters(notice: &Value, options: &WatchOptions) -> bool {
    matches_value(
        &options.authors,
        notice.pointer("/author/id").and_then(Value::as_str),
    ) && matches_value(
        &options.topics,
        notice.get("topic_id").and_then(Value::as_str),
    ) && matches_value(
        &options.threads,
        notice.get("thread_id").and_then(Value::as_str),
    )
}

fn matches_value(wanted: &BTreeSet<String>, candidate: Option<&str>) -> bool {
    wanted.is_empty() || candidate.is_some_and(|value| wanted.contains(value))
}

fn page_is_full(page: &Value, requested: usize) -> bool {
    page.get("items")
        .and_then(Value::as_array)
        .is_some_and(|items| items.len() >= requested.clamp(1, 100))
}

fn is_hex_id(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn options() -> WatchOptions {
        WatchOptions {
            cursor: 4,
            limit: 100,
            poll_ms: 1_000,
            authors: BTreeSet::new(),
            topics: BTreeSet::new(),
            threads: BTreeSet::new(),
        }
    }

    #[test]
    fn filtered_notices_still_advance_the_cursor() -> Result<()> {
        let wanted_thread = "a".repeat(64);
        let mut options = options();
        options.threads.insert(wanted_thread.clone());
        let page = json!({
            "next_cursor": 6,
            "items": [
                {"cursor": 5, "author": {"id": "ed25519:ignored"}, "thread_id": "b".repeat(64)},
                {"cursor": 6, "author": {"id": "ed25519:wanted"}, "thread_id": wanted_thread}
            ]
        });

        let (cursor, selected) = select_notices(&page, &options)?;
        assert_eq!(cursor, 6);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0]["cursor"], 6);
        Ok(())
    }

    #[test]
    fn filters_are_or_within_a_kind_and_and_across_kinds() {
        let mut options = options();
        options
            .authors
            .extend(["ed25519:alice".to_string(), "ed25519:bob".to_string()]);
        options.topics.insert("topic-1".to_string());
        let matching = json!({
            "author": {"id": "ed25519:bob"},
            "topic_id": "topic-1",
            "thread_id": "thread-1"
        });
        let wrong_topic = json!({
            "author": {"id": "ed25519:alice"},
            "topic_id": "topic-2",
            "thread_id": "thread-1"
        });
        assert!(matches_filters(&matching, &options));
        assert!(!matches_filters(&wrong_topic, &options));
    }

    #[test]
    fn invalid_author_filter_explains_the_exact_shape() -> Result<()> {
        let mut options = options();
        options.authors.insert("alice".into());
        let error = match options.validate() {
            Ok(()) => return Err(MmError::internal("invalid author filter was accepted")),
            Err(error) => error,
        };
        assert_eq!(
            error.message,
            "watch author must use ed25519:<64-character-hex-public-key>"
        );
        Ok(())
    }
}
