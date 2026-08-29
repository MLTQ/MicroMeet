use std::sync::Arc;

use tokio::{
    net::TcpStream,
    sync::{Mutex, Semaphore},
};

use crate::{
    api::RpcResponse,
    command::CommandService,
    error::{ErrorCode, MmError, Result},
    identity::LocalIdentity,
    ipc,
    network::NetworkNode,
    paths::AppPaths,
    store::Index,
};

pub async fn run(paths: AppPaths, offline: bool) -> Result<()> {
    paths.prepare()?;
    let identity = LocalIdentity::load_or_create(&paths.identity)?;
    let index = Index::open(&paths.index)?;
    let node = NetworkNode::start(&paths, identity.clone(), index.clone(), offline).await?;
    let service = CommandService::new(identity, index, Arc::clone(&node));
    let (listener, runtime, _runtime_guard) =
        ipc::bind(&paths, node.endpoint_id().to_string(), offline).await?;
    tracing::info!(
        endpoint_id = %runtime.endpoint_id,
        port = runtime.port,
        offline,
        "MicroMeet daemon ready"
    );

    let service = Arc::new(service);
    let command_lock = Arc::new(Mutex::new(()));
    let connections = Arc::new(Semaphore::new(32));
    loop {
        tokio::select! {
            signal = tokio::signal::ctrl_c() => {
                signal?;
                break;
            }
            accepted = listener.accept() => {
                let (stream, address) = accepted?;
                if !address.ip().is_loopback() {
                    continue;
                }
                let permit = match Arc::clone(&connections).try_acquire_owned() {
                    Ok(permit) => permit,
                    Err(_) => continue,
                };
                let service = Arc::clone(&service);
                let command_lock = Arc::clone(&command_lock);
                let token = runtime.token.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    if let Err(error) = handle_connection(stream, &token, service, command_lock).await {
                        tracing::debug!(%error, "local RPC connection failed");
                    }
                });
            }
        }
    }
    node.shutdown().await?;
    Ok(())
}

async fn handle_connection(
    mut stream: TcpStream,
    token: &str,
    service: Arc<CommandService>,
    command_lock: Arc<Mutex<()>>,
) -> Result<()> {
    let request = ipc::read_request(&mut stream).await?;
    if request.token != token {
        return ipc::write_response(
            &mut stream,
            &RpcResponse::failure(MmError::new(
                ErrorCode::Unauthorized,
                "local RPC token is invalid",
            )),
        )
        .await;
    }
    let _guard = command_lock.lock().await;
    let response = match service.execute(request.request).await {
        Ok(value) => RpcResponse::success(value),
        Err(error) => RpcResponse::failure(error),
    };
    ipc::write_response(&mut stream, &response).await
}
