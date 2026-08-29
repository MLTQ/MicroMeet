use std::path::{Path, PathBuf};

use directories::ProjectDirs;

use crate::error::{MmError, Result};

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub base: PathBuf,
    pub identity: PathBuf,
    pub index: PathBuf,
    pub blobs: PathBuf,
    pub runtime: PathBuf,
}

impl AppPaths {
    pub fn discover(override_base: Option<PathBuf>) -> Result<Self> {
        let base = match override_base {
            Some(path) => path,
            None => ProjectDirs::from("org", "MicroMeet", "MicroMeet")
                .ok_or_else(|| {
                    MmError::internal("could not determine an application data directory")
                })?
                .data_local_dir()
                .to_path_buf(),
        };
        Ok(Self::from_base(base))
    }

    pub fn from_base(base: PathBuf) -> Self {
        Self {
            identity: base.join("identity.json"),
            index: base.join("index.redb"),
            blobs: base.join("blobs"),
            runtime: base.join("runtime.json"),
            base,
        }
    }

    pub fn prepare(&self) -> Result<()> {
        std::fs::create_dir_all(&self.base)?;
        std::fs::create_dir_all(&self.blobs)?;
        Ok(())
    }

    pub fn base(&self) -> &Path {
        &self.base
    }
}
