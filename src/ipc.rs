use std::{
    fs,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    time::Duration,
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

use crate::{
    api::{CommandRequest, RpcRequest, RpcResponse},
    constants::MAX_IPC_FRAME_BYTES,
    error::{ErrorCode, MmError, Result},
    paths::AppPaths,
};

const RUNTIME_VERSION: u8 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeInfo {
    pub version: u8,
    pub port: u16,
    pub token: String,
    pub endpoint_id: String,
    pub process_id: u32,
    pub started_at: DateTime<Utc>,
    pub offline: bool,
}

pub struct RuntimeGuard {
    path: PathBuf,
    token: String,
}

impl Drop for RuntimeGuard {
    fn drop(&mut self) {
        let Ok(bytes) = fs::read(&self.path) else {
            return;
        };
        let Ok(current) = serde_json::from_slice::<RuntimeInfo>(&bytes) else {
            return;
        };
        if current.token == self.token {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub async fn bind(
    paths: &AppPaths,
    endpoint_id: String,
    offline: bool,
) -> Result<(TcpListener, RuntimeInfo, RuntimeGuard)> {
    let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
    let listener = TcpListener::bind(address).await?;
    let port = listener.local_addr()?.port();
    let token = hex::encode(iroh::SecretKey::generate().to_bytes());
    let runtime = RuntimeInfo {
        version: RUNTIME_VERSION,
        port,
        token: token.clone(),
        endpoint_id,
        process_id: std::process::id(),
        started_at: Utc::now(),
        offline,
    };
    write_runtime(&paths.runtime, &runtime)?;
    let guard = RuntimeGuard {
        path: paths.runtime.clone(),
        token,
    };
    Ok((listener, runtime, guard))
}

pub async fn call(paths: &AppPaths, request: CommandRequest) -> Result<RpcResponse> {
    let runtime = read_runtime(&paths.runtime)?;
    if runtime.version != RUNTIME_VERSION {
        return Err(MmError::invalid("unsupported daemon runtime version"));
    }
    let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), runtime.port);
    let mut stream = timeout(Duration::from_secs(3), TcpStream::connect(address))
        .await
        .map_err(|_| daemon_unavailable())?
        .map_err(|_| daemon_unavailable())?;
    let payload = serde_json::to_vec(&RpcRequest {
        token: runtime.token,
        request,
    })?;
    write_frame(&mut stream, &payload).await?;
    let response = timeout(Duration::from_secs(120), read_frame(&mut stream))
        .await
        .map_err(|_| MmError::network("daemon command timed out"))??;
    Ok(serde_json::from_slice(&response)?)
}

pub async fn read_request(stream: &mut TcpStream) -> Result<RpcRequest> {
    let bytes = read_frame(stream).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub async fn write_response(stream: &mut TcpStream, response: &RpcResponse) -> Result<()> {
    let bytes = serde_json::to_vec(response)?;
    write_frame(stream, &bytes).await
}

pub async fn read_frame(reader: &mut (impl AsyncRead + Unpin)) -> Result<Vec<u8>> {
    let length = reader.read_u32().await? as usize;
    if length > MAX_IPC_FRAME_BYTES {
        return Err(MmError::limit("local RPC frame exceeds 1 MiB"));
    }
    let mut bytes = vec![0u8; length];
    reader.read_exact(&mut bytes).await?;
    Ok(bytes)
}

pub async fn write_frame(writer: &mut (impl AsyncWrite + Unpin), bytes: &[u8]) -> Result<()> {
    if bytes.len() > MAX_IPC_FRAME_BYTES {
        return Err(MmError::limit("local RPC frame exceeds 1 MiB"));
    }
    writer.write_u32(bytes.len() as u32).await?;
    writer.write_all(bytes).await?;
    writer.flush().await?;
    Ok(())
}

fn read_runtime(path: &Path) -> Result<RuntimeInfo> {
    let bytes = fs::read(path).map_err(|_| daemon_unavailable())?;
    serde_json::from_slice(&bytes).map_err(|_| daemon_unavailable())
}

fn write_runtime(path: &Path, runtime: &RuntimeInfo) -> Result<()> {
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, serde_json::to_vec_pretty(runtime)?)?;
    restrict_permissions(&temporary)?;
    fs::rename(&temporary, path)?;
    restrict_permissions(path)?;
    Ok(())
}

fn daemon_unavailable() -> MmError {
    MmError::new(
        ErrorCode::DaemonUnavailable,
        "MicroMeet daemon is unavailable; start it with `mm serve`",
    )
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
    use super::*;

    #[tokio::test]
    async fn bounded_frame_round_trip() -> Result<()> {
        let (mut left, mut right) = tokio::io::duplex(128);
        let writer = tokio::spawn(async move { write_frame(&mut left, b"hello").await });
        let bytes = read_frame(&mut right).await?;
        writer
            .await
            .map_err(|error| MmError::internal(error.to_string()))??;
        assert_eq!(bytes, b"hello");
        Ok(())
    }
}
