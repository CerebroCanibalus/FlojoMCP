//! WebSocket server transport for MCP.
//!
//! This module provides `flojo_run_ws`, a standalone WebSocket server that
//! accepts MCP client connections over the WebSocket protocol. It is designed
//! for the "plugin as client" pattern (e.g. a Godot EditorPlugin connecting
//! back to the MCP server over a local WebSocket).
//!
//! The transport uses rmcp's `SinkStreamTransport` over `tokio-tungstenite`'s
//! `WebSocketStream`, adapting JSON-RPC messages to/from WebSocket frames.

use std::pin::Pin;
use std::task::{Context, Poll};

use futures::{Sink, Stream, StreamExt};
use rmcp::RoleServer;
use rmcp::ServiceExt;
use rmcp::service::{RxJsonRpcMessage, TxJsonRpcMessage};
use rmcp::transport::sink_stream::SinkStreamTransport;
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::protocol::Message;
use tokio_tungstenite::{WebSocketStream, accept_async};
use tracing::Instrument;

use crate::error::ServerError;
use crate::server::FlojoServer;

/// Error type for the WebSocket transport.
#[derive(Debug)]
pub enum WsError {
    /// WebSocket protocol error (from tungstenite).
    Ws(tokio_tungstenite::tungstenite::Error),
    /// JSON serialization/deserialization error.
    Json(serde_json::Error),
}

impl std::fmt::Display for WsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WsError::Ws(e) => write!(f, "websocket error: {e}"),
            WsError::Json(e) => write!(f, "json error: {e}"),
        }
    }
}

impl std::error::Error for WsError {}

impl From<tokio_tungstenite::tungstenite::Error> for WsError {
    fn from(e: tokio_tungstenite::tungstenite::Error) -> Self {
        WsError::Ws(e)
    }
}

impl From<serde_json::Error> for WsError {
    fn from(e: serde_json::Error) -> Self {
        WsError::Json(e)
    }
}

/// Sink side of the WebSocket transport: adapts `TxJsonRpcMessage<RoleServer>`
/// into WebSocket text frames.
#[derive(Debug)]
struct WsSink {
    inner: futures::stream::SplitSink<WebSocketStream<TcpStream>, Message>,
}

impl Sink<TxJsonRpcMessage<RoleServer>> for WsSink {
    type Error = WsError;

    fn poll_ready(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Pin::new(&mut self.inner)
            .poll_ready(cx)
            .map_err(WsError::Ws)
    }

    fn start_send(
        mut self: Pin<&mut Self>,
        item: TxJsonRpcMessage<RoleServer>,
    ) -> Result<(), Self::Error> {
        let text = serde_json::to_string(&item)?;
        Pin::new(&mut self.inner)
            .start_send(Message::Text(text.into()))
            .map_err(WsError::Ws)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Pin::new(&mut self.inner)
            .poll_flush(cx)
            .map_err(WsError::Ws)
    }

    fn poll_close(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Pin::new(&mut self.inner)
            .poll_close(cx)
            .map_err(WsError::Ws)
    }
}

/// Stream side of the WebSocket transport: adapts WebSocket frames into
/// `RxJsonRpcMessage<RoleServer>`. Invalid frames terminate the connection
/// (the transport cannot report parse errors to rmcp).
#[derive(Debug)]
struct WsStream {
    inner: futures::stream::SplitStream<WebSocketStream<TcpStream>>,
}

impl Stream for WsStream {
    type Item = RxJsonRpcMessage<RoleServer>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            match Pin::new(&mut self.inner).poll_next(cx) {
                Poll::Ready(Some(Ok(Message::Text(text)))) => {
                    match serde_json::from_str::<RxJsonRpcMessage<RoleServer>>(text.as_str()) {
                        Ok(msg) => return Poll::Ready(Some(msg)),
                        Err(e) => {
                            tracing::warn!(error = %e, "dropping invalid jsonrpc frame");
                            // Terminate: malformed protocol.
                            return Poll::Ready(None);
                        }
                    }
                }
                Poll::Ready(Some(Ok(Message::Binary(bytes)))) => {
                    match serde_json::from_slice::<RxJsonRpcMessage<RoleServer>>(&bytes) {
                        Ok(msg) => return Poll::Ready(Some(msg)),
                        Err(e) => {
                            tracing::warn!(error = %e, "dropping invalid jsonrpc frame");
                            return Poll::Ready(None);
                        }
                    }
                }
                Poll::Ready(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => {
                    // Control frames are handled by tungstenite; skip.
                    continue;
                }
                Poll::Ready(Some(Ok(Message::Close(_) | Message::Frame(_)))) => {
                    return Poll::Ready(None);
                }
                Poll::Ready(Some(Err(e))) => {
                    tracing::warn!(error = %e, "ws receive error");
                    return Poll::Ready(None);
                }
                Poll::Ready(None) => return Poll::Ready(None),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

/// Serve a single WebSocket connection with the given server instance.
async fn serve_connection<S>(stream: TcpStream, server: S) -> Result<(), ServerError>
where
    S: FlojoServer + 'static,
{
    let ws_stream = accept_async(stream)
        .await
        .map_err(|e| ServerError::Io(format!("ws handshake failed: {e}")))?;

    let (sink, rx) = ws_stream.split();
    let sink = WsSink { inner: sink };
    let tx = WsStream { inner: rx };

    let transport = SinkStreamTransport::new(sink, tx);
    let service = server
        .serve(transport)
        .await
        .map_err(|e| ServerError::Initialize(Box::new(e)))?;
    service.waiting().await?;
    Ok(())
}

/// Run an MCP server over a WebSocket listener.
///
/// Accepts connections on `addr`, spawning a task per connection. Each
/// connection is served by a fresh instance produced by `server_factory`.
pub async fn flojo_run_ws<S>(
    server_factory: impl Fn() -> S + Send + Sync + 'static,
    addr: &str,
) -> Result<(), ServerError>
where
    S: FlojoServer,
{
    flojo_run_ws_with_shutdown(server_factory, addr, None).await
}

/// Run an MCP server over a WebSocket listener with a shutdown token.
pub async fn flojo_run_ws_with_shutdown<S>(
    server_factory: impl Fn() -> S + Send + Sync + 'static,
    addr: &str,
    shutdown: Option<crate::CancellationToken>,
) -> Result<(), ServerError>
where
    S: FlojoServer,
{
    let span = tracing::info_span!("flojo.runtime.ws", server.name = S::name(), bind.addr = %addr);
    async {
        tracing::info!(server.name = S::name(), bind.addr = %addr, "starting WebSocket server");

        let listener = TcpListener::bind(addr)
            .await
            .map_err(|e| ServerError::Io(format!("ws bind failed: {e}")))?;

        let shutdown_token = shutdown.unwrap_or_else(|| {
            let token = crate::CancellationToken::new();
            let token_clone = token.clone();
            tokio::spawn(async move {
                let _ = tokio::signal::ctrl_c().await;
                token_clone.cancel();
            });
            token
        });

        loop {
            tokio::select! {
                _ = shutdown_token.cancelled() => {
                    tracing::info!("ws server shutting down");
                    break;
                }
                accepted = listener.accept() => {
                    let (stream, peer) = match accepted {
                        Ok(v) => v,
                        Err(e) => {
                            tracing::warn!(error = %e, "ws accept error");
                            continue;
                        }
                    };
                    let server = server_factory();
                    tokio::spawn(
                        async move {
                            if let Err(e) = serve_connection(stream, server).await {
                                tracing::warn!(error = %e, "ws connection error");
                            }
                        }
                        .instrument(tracing::info_span!("flojo.ws.connection", peer = %peer)),
                    );
                }
            }
        }
        Ok(())
    }
    .instrument(span)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ws_error_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<WsError>();
    }
}
