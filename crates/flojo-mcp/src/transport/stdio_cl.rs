//! StdIO transport with MCP-standard Content-Length framing.
//!
//! The official MCP stdio transport uses `Content-Length: N\r\n\r\n` followed
//! by exactly N bytes of JSON. This module provides that transport as the
//! default for `flojo_run_stdio`.
//!
//! The legacy NDJSON transport is still available via `rmcp::transport::stdio`
//! and `flojo_run_stdio_ndjson`.

use std::future::Future;
use rmcp::{
    model::JsonRpcMessage,
    service::{RoleServer, ServiceRole},
    transport::Transport,
};
use std::{io, sync::Arc};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, BufReader},
    sync::Mutex,
};

/// Create a stdio transport using MCP Content-Length framing.
pub fn stdio_content_length() -> StdioContentLengthTransport {
    StdioContentLengthTransport::new(tokio::io::stdin(), tokio::io::stdout())
}

/// StdIO transport that speaks the MCP `Content-Length` protocol.
pub struct StdioContentLengthTransport {
    read: BufReader<tokio::io::Stdin>,
    write: Arc<Mutex<tokio::io::Stdout>>,
}

impl StdioContentLengthTransport {
    fn new(stdin: tokio::io::Stdin, stdout: tokio::io::Stdout) -> Self {
        Self {
            read: BufReader::new(stdin),
            write: Arc::new(Mutex::new(stdout)),
        }
    }
}

impl Transport<RoleServer> for StdioContentLengthTransport {
    type Error = io::Error;

    fn send(
        &mut self,
        item: JsonRpcMessage<
            <RoleServer as ServiceRole>::Req,
            <RoleServer as ServiceRole>::Resp,
            <RoleServer as ServiceRole>::Not,
        >,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        let write = self.write.clone();
        async move {
            let payload = serde_json::to_vec(&item).map_err(|e| {
                io::Error::new(io::ErrorKind::InvalidData, format!("serialization error: {e}"))
            })?;
            let header = format!("Content-Length: {}\r\n\r\n", payload.len());
            let mut guard = write.lock().await;
            guard.write_all(header.as_bytes()).await?;
            guard.write_all(&payload).await?;
            guard.flush().await
        }
    }

    fn receive(
        &mut self,
    ) -> impl Future<Output = Option<JsonRpcMessage<<RoleServer as ServiceRole>::PeerReq, <RoleServer as ServiceRole>::PeerResp, <RoleServer as ServiceRole>::PeerNot>>> + Send {
        let read = self.read.get_mut();
        async move {
            let mut header = Vec::new();

            loop {
                let mut byte = [0u8; 1];
                read.read_exact(&mut byte).await.ok()?;
                header.push(byte[0]);
                if header.len() >= 4
                    && &header[header.len() - 4..] == b"\r\n\r\n"
                {
                    break;
                }
            }

            let header_str = String::from_utf8_lossy(&header);
            let mut content_length: Option<usize> = None;
            for line in header_str.lines() {
                if let Some((key, value)) = line.split_once(':') {
                    if key.trim().eq_ignore_ascii_case("Content-Length") {
                        content_length = value.trim().parse().ok();
                    }
                }
            }

            let length = content_length?;
            let mut body = vec![0u8; length];
            read.read_exact(&mut body).await.ok()?;

            serde_json::from_slice(&body).ok()
        }
    }

    fn close(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send {
        std::future::ready(Ok(()))
    }
}
