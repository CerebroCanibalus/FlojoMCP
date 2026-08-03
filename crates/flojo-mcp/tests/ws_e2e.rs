//! End-to-end tests for the WebSocket server transport.
//!
//! These tests spin up a real `flojo_run_ws` server on an ephemeral port and
//! act as an MCP client over a WebSocket connection, exercising the full
//! protocol: initialize, list_tools, and a tool call. Requests are sent as
//! raw JSON-RPC (exactly like a real plugin client would), and responses are
//! parsed back into rmcp's `ServerJsonRpcMessage`.

use std::net::TcpListener as StdTcpListener;

use flojo_mcp::prelude::*;
use futures::{SinkExt, StreamExt};
use rmcp::model::ServerJsonRpcMessage;
use serde_json::json;
use tokio_tungstenite::connect_async;

/// Get an ephemeral port by binding a std listener and dropping it.
fn ephemeral_port() -> u16 {
    let listener = StdTcpListener::bind("127.0.0.1:0").expect("bind ephemeral");
    listener.local_addr().expect("local addr").port()
}

#[flojo_mcp(name = "ws-test-server", version = "1.0.0")]
struct WsTestServer;

#[tool(description = "Echo the provided text back")]
async fn echo(text: String) -> Result<String, ToolError> {
    Ok(text)
}

/// Start the WS server in a background task. Returns the ws:// address.
async fn start_ws_server() -> String {
    let port = ephemeral_port();
    let addr = format!("127.0.0.1:{port}");
    let addr_clone = addr.clone();
    let shutdown = CancellationToken::new();

    tokio::spawn(async move {
        let _ = flojo_run_ws_with_shutdown(WsTestServer::new, &addr_clone, Some(shutdown)).await;
    });

    // Wait for the listener to be ready.
    let ws_addr = format!("ws://{addr}");
    for _ in 0..50 {
        if tokio::net::TcpStream::connect(&addr).await.is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    ws_addr
}

/// Connect to a WS MCP server and perform the MCP initialize handshake.
type WsSink = futures::stream::SplitSink<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    tokio_tungstenite::tungstenite::protocol::Message,
>;
type WsStream = futures::stream::SplitStream<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
>;

/// Send a JSON-RPC message and await the next text frame, parsed as
/// `ServerJsonRpcMessage`.
async fn send_and_recv(
    sink: &mut WsSink,
    stream: &mut WsStream,
    message: serde_json::Value,
) -> ServerJsonRpcMessage {
    sink.send(tokio_tungstenite::tungstenite::protocol::Message::Text(
        serde_json::to_string(&message).unwrap().into(),
    ))
    .await
    .expect("send message");

    let msg = tokio::time::timeout(std::time::Duration::from_secs(5), stream.next())
        .await
        .expect("timeout waiting for response")
        .expect("stream closed")
        .expect("ws error");
    let text = match msg {
        tokio_tungstenite::tungstenite::protocol::Message::Text(t) => t.to_string(),
        other => panic!("expected text message, got {other:?}"),
    };
    serde_json::from_str(&text).expect("parse response")
}

async fn connect_and_initialize() -> (WsSink, WsStream) {
    let ws_addr = start_ws_server().await;
    let (ws, _) = connect_async(&ws_addr).await.expect("ws connect");
    let (mut sink, mut stream) = ws.split();

    // 1. initialize request.
    let resp = send_and_recv(
        &mut sink,
        &mut stream,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name": "flojo-ws-test", "version": "1.0.0"}
            }
        }),
    )
    .await;
    assert!(
        matches!(resp, ServerJsonRpcMessage::Response(_)),
        "got: {resp:?}"
    );

    // 2. initialized notification (no response expected).
    sink.send(tokio_tungstenite::tungstenite::protocol::Message::Text(
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
            "params": {}
        })
        .to_string()
        .into(),
    ))
    .await
    .expect("send initialized");

    (sink, stream)
}

#[tokio::test]
async fn ws_server_completes_initialize_handshake() {
    let (_sink, _stream) = connect_and_initialize().await;
    // If we got here, the handshake succeeded.
}

#[tokio::test]
async fn ws_server_lists_tools_and_calls_echo() {
    let (mut sink, mut stream) = connect_and_initialize().await;

    // 1. list_tools.
    let resp = send_and_recv(
        &mut sink,
        &mut stream,
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
    )
    .await;
    let ServerJsonRpcMessage::Response(r) = resp else {
        panic!("expected response, got: {resp:?}");
    };
    let value = serde_json::to_value(&r.result).expect("serialize result");
    let tools = value["tools"].as_array().expect("tools array");
    assert!(
        tools.iter().any(|t| t["name"] == "echo"),
        "tools: {tools:?}"
    );

    // 2. call_tool echo.
    let resp = send_and_recv(
        &mut sink,
        &mut stream,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {"name": "echo", "arguments": {"text": "hola general"}}
        }),
    )
    .await;
    let ServerJsonRpcMessage::Response(r) = resp else {
        panic!("expected response, got: {resp:?}");
    };
    let value = serde_json::to_value(&r.result).expect("serialize result");
    let content = value["content"].as_array().expect("content array");
    let text = content
        .iter()
        .find_map(|c| c["text"].as_str())
        .expect("text content");
    assert!(text.contains("hola general"), "got: {text}");
}
