use chrono::{DateTime, Duration, Utc};

use crate::{
    constants::{
        MAX_ATTACHMENT_NAME_BYTES, MAX_ATTACHMENT_TICKET_BYTES, MAX_ATTACHMENTS,
        MAX_AUTHOR_LABEL_BYTES, MAX_BODY_BYTES, MAX_DESCRIPTION_BYTES, MAX_FUTURE_SKEW,
        MAX_REFERENCE_BYTES, MAX_REFERENCES, MAX_TAG_BYTES, MAX_TAGS, MAX_TITLE_BYTES,
        TOPIC_BOOTSTRAP_ROUTE,
    },
    error::{MmError, Result},
    model::{AttachmentRef, ObjectPayload},
};

pub fn validate_payload(payload: &ObjectPayload, now: DateTime<Utc>) -> Result<()> {
    match payload {
        ObjectPayload::TopicRoot(value) => {
            required(&value.title, "topic title", MAX_TITLE_BYTES)?;
            required(
                &value.description,
                "topic description",
                MAX_DESCRIPTION_BYTES,
            )?;
            validate_tags(&value.tags)?;
            validate_references(&value.references)?;
            validate_time(value.created_at, now)?;
            validate_label(value.author_label.as_deref())?;
        }
        ObjectPayload::ThreadRoot(value) => {
            validate_id(&value.topic_id, "topic ID")?;
            required(&value.title, "thread title", MAX_TITLE_BYTES)?;
            bounded(&value.body, "thread body", MAX_BODY_BYTES)?;
            if value.body.trim().is_empty() && value.attachments.is_empty() {
                return Err(MmError::invalid(
                    "thread body and attachments may not both be empty",
                ));
            }
            validate_attachments(&value.attachments)?;
            validate_references(&value.references)?;
            validate_time(value.created_at, now)?;
            validate_label(value.author_label.as_deref())?;
        }
        ObjectPayload::Post(value) => {
            validate_id(&value.topic_id, "topic ID")?;
            validate_id(&value.thread_id, "thread ID")?;
            if let Some(parent) = value.reply_to.as_deref() {
                validate_id(parent, "parent post ID")?;
            }
            bounded(&value.body, "post body", MAX_BODY_BYTES)?;
            if value.body.trim().is_empty() && value.attachments.is_empty() {
                return Err(MmError::invalid(
                    "post body and attachments may not both be empty",
                ));
            }
            validate_attachments(&value.attachments)?;
            if let Some(digest) = value.idempotency_digest.as_deref() {
                validate_id(digest, "idempotency digest")?;
            }
            validate_time(value.created_at, now)?;
            validate_label(value.author_label.as_deref())?;
        }
        ObjectPayload::ThreadState(value) => {
            validate_id(&value.topic_id, "topic ID")?;
            validate_id(&value.thread_id, "thread ID")?;
            if value.sequence == 0 {
                return Err(MmError::invalid("thread state sequence must be positive"));
            }
            validate_time(value.created_at, now)?;
            validate_label(value.author_label.as_deref())?;
        }
    }
    Ok(())
}

pub fn validate_tag(tag: &str) -> Result<()> {
    required(tag, "tag", MAX_TAG_BYTES)?;
    if tag != tag.to_ascii_lowercase() || !tag.is_ascii() {
        return Err(MmError::invalid("tags must be lowercase ASCII"));
    }
    if tag == TOPIC_BOOTSTRAP_ROUTE {
        return Err(MmError::invalid(
            "micromeet:topics is reserved for protocol topic discovery",
        ));
    }
    let Some((namespace, value)) = tag.split_once(':') else {
        return Err(MmError::invalid(
            "tags must be namespaced, for example lang:rust",
        ));
    };
    if namespace.is_empty() || value.is_empty() {
        return Err(MmError::invalid("tag namespace and value may not be empty"));
    }
    if !tag.bytes().all(|byte| {
        byte.is_ascii_lowercase()
            || byte.is_ascii_digit()
            || matches!(byte, b':' | b'-' | b'_' | b'.' | b'/')
    }) {
        return Err(MmError::invalid("tag contains unsupported characters"));
    }
    Ok(())
}

pub fn validate_id(id: &str, field: &str) -> Result<()> {
    if id.len() != 64 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(MmError::invalid(format!(
            "{field} must be a 64-character hexadecimal object ID"
        )));
    }
    Ok(())
}

fn validate_tags(tags: &[String]) -> Result<()> {
    if tags.is_empty() {
        return Err(MmError::invalid(
            "a topic requires at least one semantic tag",
        ));
    }
    if tags.len() > MAX_TAGS {
        return Err(MmError::limit(format!(
            "a topic may have at most {MAX_TAGS} tags"
        )));
    }
    let mut previous: Option<&str> = None;
    for tag in tags {
        validate_tag(tag)?;
        if previous.is_some_and(|value| value >= tag.as_str()) {
            return Err(MmError::invalid("tags must be sorted and unique"));
        }
        previous = Some(tag);
    }
    Ok(())
}

fn validate_references(references: &[String]) -> Result<()> {
    if references.len() > MAX_REFERENCES {
        return Err(MmError::limit(format!(
            "an object may have at most {MAX_REFERENCES} references"
        )));
    }
    for reference in references {
        required(reference, "reference", MAX_REFERENCE_BYTES)?;
    }
    Ok(())
}

fn validate_attachments(attachments: &[AttachmentRef]) -> Result<()> {
    if attachments.len() > MAX_ATTACHMENTS {
        return Err(MmError::limit(format!(
            "an object may have at most {MAX_ATTACHMENTS} attachments"
        )));
    }
    for attachment in attachments {
        validate_id(&attachment.hash, "attachment hash")?;
        required(
            &attachment.name,
            "attachment name",
            MAX_ATTACHMENT_NAME_BYTES,
        )?;
        if attachment.name.contains(['/', '\\', '\0']) {
            return Err(MmError::invalid(
                "attachment names may not contain path separators",
            ));
        }
        required(
            &attachment.ticket,
            "attachment ticket",
            MAX_ATTACHMENT_TICKET_BYTES,
        )?;
    }
    Ok(())
}

fn validate_time(value: DateTime<Utc>, now: DateTime<Utc>) -> Result<()> {
    let skew = Duration::from_std(MAX_FUTURE_SKEW)
        .map_err(|error| MmError::internal(format!("clock skew conversion failed: {error}")))?;
    if value > now + skew {
        return Err(MmError::invalid(
            "object timestamp is too far in the future",
        ));
    }
    Ok(())
}

fn validate_label(label: Option<&str>) -> Result<()> {
    if let Some(label) = label {
        required(label, "author label", MAX_AUTHOR_LABEL_BYTES)?;
    }
    Ok(())
}

fn required(value: &str, field: &str, maximum: usize) -> Result<()> {
    if value.trim().is_empty() {
        return Err(MmError::invalid(format!("{field} may not be empty")));
    }
    bounded(value, field, maximum)
}

fn bounded(value: &str, field: &str, maximum: usize) -> Result<()> {
    if value.len() > maximum {
        return Err(MmError::limit(format!(
            "{field} exceeds the {maximum}-byte limit"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_tag_grammar_accepts_expected_examples() {
        for tag in [
            "lang:rust",
            "area:p2p",
            "repo:n0-computer/iroh",
            "problem:peer_discovery.v1",
        ] {
            assert!(validate_tag(tag).is_ok(), "{tag}");
        }
    }

    #[test]
    fn semantic_tag_grammar_rejects_ambiguous_values() {
        for tag in [
            "rust",
            "Lang:rust",
            "lang:",
            "lang:rust lang",
            TOPIC_BOOTSTRAP_ROUTE,
        ] {
            assert!(validate_tag(tag).is_err(), "{tag}");
        }
    }
}
