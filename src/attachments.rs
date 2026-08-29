use std::path::{Path, PathBuf};

use iroh::Endpoint;
use iroh_blobs::{BlobFormat, HashAndFormat, store::fs::FsStore, ticket::BlobTicket};

use crate::{
    constants::{MAX_ATTACHMENT_BYTES, MAX_ATTACHMENT_NAME_BYTES},
    error::{MmError, Result},
    model::AttachmentRef,
};

#[derive(Clone)]
pub struct Attachments {
    blobs: FsStore,
    endpoint: Endpoint,
}

impl Attachments {
    pub fn new(blobs: FsStore, endpoint: Endpoint) -> Self {
        Self { blobs, endpoint }
    }

    pub async fn import(&self, paths: &[PathBuf]) -> Result<Vec<AttachmentRef>> {
        let mut attachments = Vec::with_capacity(paths.len());
        for path in paths {
            attachments.push(self.import_one(path).await?);
        }
        Ok(attachments)
    }

    async fn import_one(&self, path: &Path) -> Result<AttachmentRef> {
        let metadata = tokio::fs::metadata(path).await?;
        if !metadata.is_file() {
            return Err(MmError::invalid(format!(
                "attachment is not a regular file: {}",
                path.display()
            )));
        }
        if metadata.len() > MAX_ATTACHMENT_BYTES {
            return Err(MmError::limit(format!(
                "attachment exceeds the {MAX_ATTACHMENT_BYTES}-byte local policy"
            )));
        }
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or_else(|| MmError::invalid("attachment filename is not valid UTF-8"))?
            .to_string();
        if name.len() > MAX_ATTACHMENT_NAME_BYTES {
            return Err(MmError::limit("attachment filename is too long"));
        }

        let mut temporary = self
            .blobs
            .blobs()
            .add_path(path)
            .temp_tag()
            .await
            .map_err(|error| MmError::internal(format!("failed to import attachment: {error}")))?;
        let hash = temporary.hash();
        self.blobs
            .tags()
            .set(
                format!("micromeet/attachment/{hash}"),
                HashAndFormat::raw(hash),
            )
            .await
            .map_err(|error| MmError::internal(format!("failed to pin attachment: {error}")))?;
        temporary.leak();
        let ticket = BlobTicket::new(self.endpoint.addr(), hash, BlobFormat::Raw);
        Ok(AttachmentRef {
            hash: hash.to_hex().to_string(),
            name,
            size: metadata.len(),
            ticket: ticket.to_string(),
        })
    }

    pub async fn fetch(&self, ticket: &str, output: &Path) -> Result<AttachmentRef> {
        if output.exists() {
            return Err(MmError::conflict(format!(
                "output path already exists: {}",
                output.display()
            )));
        }
        let ticket: BlobTicket = ticket
            .parse()
            .map_err(|_| MmError::invalid("invalid Iroh blob ticket"))?;
        let present = self
            .blobs
            .blobs()
            .has(ticket.hash())
            .await
            .map_err(|error| MmError::internal(format!("blob lookup failed: {error}")))?;
        if !present {
            let connection = self
                .endpoint
                .connect(ticket.addr().clone(), iroh_blobs::ALPN)
                .await
                .map_err(|error| {
                    MmError::network(format!("attachment provider unavailable: {error}"))
                })?;
            self.blobs
                .remote()
                .fetch(connection, ticket.hash())
                .await
                .map_err(|error| {
                    MmError::network(format!("attachment download failed: {error}"))
                })?;
        }
        if let Some(parent) = output.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        self.blobs
            .blobs()
            .export(ticket.hash(), output)
            .await
            .map_err(|error| MmError::internal(format!("attachment export failed: {error}")))?;
        let metadata = tokio::fs::metadata(output).await?;
        self.blobs
            .tags()
            .set(
                format!("micromeet/attachment/{}", ticket.hash()),
                HashAndFormat::raw(ticket.hash()),
            )
            .await
            .map_err(|error| MmError::internal(format!("failed to pin attachment: {error}")))?;
        let name = output
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("attachment")
            .to_string();
        Ok(AttachmentRef {
            hash: ticket.hash().to_hex().to_string(),
            name,
            size: metadata.len(),
            ticket: ticket.to_string(),
        })
    }
}
