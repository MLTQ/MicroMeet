use std::{fs, path::Path};

use ed25519_dalek::SigningKey;
use iroh::SecretKey;
use serde::{Deserialize, Serialize};

use crate::error::{MmError, Result};

const IDENTITY_VERSION: u8 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct IdentityFile {
    version: u8,
    author_secret: String,
    iroh_secret: String,
    label: Option<String>,
}

#[derive(Clone)]
pub struct LocalIdentity {
    author: SigningKey,
    iroh: SecretKey,
    label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IdentityView {
    pub author_id: String,
    pub author_public_key: String,
    pub endpoint_id: String,
    pub label: Option<String>,
}

impl LocalIdentity {
    pub fn load_or_create(path: &Path) -> Result<Self> {
        if path.exists() {
            return Self::load(path);
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let author_seed = SecretKey::generate().to_bytes();
        let identity = Self {
            author: SigningKey::from_bytes(&author_seed),
            iroh: SecretKey::generate(),
            label: None,
        };
        identity.persist(path)?;
        Ok(identity)
    }

    fn load(path: &Path) -> Result<Self> {
        let bytes = fs::read(path)?;
        let file: IdentityFile = serde_json::from_slice(&bytes)?;
        if file.version != IDENTITY_VERSION {
            return Err(MmError::invalid(format!(
                "unsupported identity version {}",
                file.version
            )));
        }
        let author_seed = decode_32(&file.author_secret, "author secret")?;
        let iroh_seed = decode_32(&file.iroh_secret, "Iroh secret")?;
        Ok(Self {
            author: SigningKey::from_bytes(&author_seed),
            iroh: SecretKey::from_bytes(&iroh_seed),
            label: file.label,
        })
    }

    fn persist(&self, path: &Path) -> Result<()> {
        let file = IdentityFile {
            version: IDENTITY_VERSION,
            author_secret: hex::encode(self.author.to_bytes()),
            iroh_secret: hex::encode(self.iroh.to_bytes()),
            label: self.label.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&file)?;
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, bytes)?;
        restrict_permissions(&temporary)?;
        fs::rename(&temporary, path)?;
        restrict_permissions(path)?;
        Ok(())
    }

    pub fn author_signing_key(&self) -> &SigningKey {
        &self.author
    }

    pub fn iroh_secret_key(&self) -> SecretKey {
        self.iroh.clone()
    }

    pub fn author_public_key(&self) -> String {
        hex::encode(self.author.verifying_key().to_bytes())
    }

    pub fn author_id(&self) -> String {
        format!("ed25519:{}", self.author_public_key())
    }

    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    pub fn view(&self) -> IdentityView {
        IdentityView {
            author_id: self.author_id(),
            author_public_key: self.author_public_key(),
            endpoint_id: self.iroh.public().to_string(),
            label: self.label.clone(),
        }
    }
}

fn decode_32(value: &str, field: &str) -> Result<[u8; 32]> {
    let decoded = hex::decode(value).map_err(|_| MmError::invalid(format!("invalid {field}")))?;
    decoded
        .try_into()
        .map_err(|_| MmError::invalid(format!("invalid {field} length")))
}

#[cfg(unix)]
fn restrict_permissions(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn identity_survives_reload() -> Result<()> {
        let directory = tempdir()?;
        let path = directory.path().join("identity.json");
        let first = LocalIdentity::load_or_create(&path)?;
        let second = LocalIdentity::load_or_create(&path)?;
        assert_eq!(first.author_id(), second.author_id());
        assert_eq!(
            first.iroh_secret_key().public(),
            second.iroh_secret_key().public()
        );
        Ok(())
    }
}
