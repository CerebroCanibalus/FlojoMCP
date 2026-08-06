//! Transporte stdio con framing **Content-Length** (LSP-style).
//!
//! OpenCode 1.18 y otros clientes MCP esperan Content-Length framing:
//! ```text
//! Content-Length: 123\r\n\r\n{...json...}
//! ```
//! El `stdio()` nativo de rmcp 1.7 usa **NDJSON** (newline-delimited).
//! Este transporte implementa [`Transport`] con Content-Length para que
//! el server hable el protocolo que OpenCode entiende SIN bridge externo.

use std::{future::Future, marker::PhantomData, sync::Arc};

use rmcp::{
    RoleServer,
    service::{RxJsonRpcMessage, TxJsonRpcMessage},
    transport::Transport,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, BufReader, Stdin, Stdout},
    sync::Mutex,
};

/// Transporte stdio Content-Length para un server MCP.
pub struct ContentLengthTransport<R = RoleServer> {
    read: BufReader<Stdin>,
    write: Arc<Mutex<Stdout>>,
    _role: PhantomData<fn() -> R>,
}

impl Default for ContentLengthTransport<RoleServer> {
    fn default() -> Self {
        Self::new()
    }
}

impl ContentLengthTransport<RoleServer> {
    /// Crea el transporte sobre stdin/stdout estándar.
    pub fn new() -> Self {
        Self {
            read: BufReader::new(tokio::io::stdin()),
            write: Arc::new(Mutex::new(tokio::io::stdout())),
            _role: PhantomData,
        }
    }
}

/// Lee el header `Content-Length: N\r\n\r\n` y devuelve el body de N bytes.
async fn read_content_length_frame<R: AsyncReadExt + Unpin>(read: &mut R) -> Option<Vec<u8>> {
    tracing::debug!("CL-transport: esperando frame del stdin...");
    // Leer headers hasta \r\n\r\n
    let mut headers: Vec<u8> = Vec::new();
    loop {
        let byte = read.read_u8().await.ok()?;
        headers.push(byte);
        if headers.ends_with(b"\r\n\r\n") {
            break;
        }
        if headers.len() > 64 * 1024 {
            // header demasiado largo
            tracing::warn!("CL-transport: header demasiado largo, descartando");
            return None;
        }
    }

    // Parsear Content-Length
    let header_str = String::from_utf8_lossy(&headers);
    tracing::debug!(
        "CL-transport: headers recibidos: {:?}",
        header_str.trim_end()
    );
    let mut content_length: Option<usize> = None;
    for line in header_str.split("\r\n") {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                match value.trim().parse::<usize>() {
                    Ok(n) => content_length = Some(n),
                    Err(_) => {
                        tracing::warn!("CL-transport: content-length no parseable: {value:?}");
                        return None;
                    }
                }
            }
        }
    }
    let content_length = match content_length {
        Some(n) => n,
        None => {
            tracing::warn!(
                "CL-transport: sin header content-length en: {:?}",
                header_str
            );
            return None;
        }
    };

    // Leer body
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        read.read_exact(&mut body).await.ok()?;
    }
    let preview = String::from_utf8_lossy(&body[..body.len().min(200)]);
    tracing::debug!(
        "CL-transport: body ({} bytes): {:?}",
        content_length,
        preview
    );
    Some(body)
}

impl Transport<RoleServer> for ContentLengthTransport {
    type Error = std::io::Error;

    fn send(
        &mut self,
        item: TxJsonRpcMessage<RoleServer>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
        // Serializar AQUÍ (fuera del future) para que el future sea 'static.
        let serialized = serde_json::to_vec(&item)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e));
        let write = self.write.clone();
        async move {
            let body = match serialized {
                Ok(b) => b,
                Err(e) => return Err(e),
            };
            let header = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
            let mut guard = write.lock().await;
            guard.write_all(&header).await?;
            guard.write_all(&body).await?;
            guard.flush().await?;
            Ok(())
        }
    }

    async fn receive(&mut self) -> Option<RxJsonRpcMessage<RoleServer>> {
        let body = read_content_length_frame(&mut self.read).await?;
        match serde_json::from_slice(&body) {
            Ok(msg) => Some(msg),
            Err(e) => {
                tracing::debug!("Content-Length transport parse error: {e}");
                None
            }
        }
    }

    async fn close(&mut self) -> Result<(), Self::Error> {
        let mut guard = self.write.lock().await;
        guard.shutdown().await?;
        Ok(())
    }
}

/// Crea el transporte Content-Length sobre stdin/stdout.
pub fn stdio_cl() -> ContentLengthTransport<RoleServer> {
    ContentLengthTransport::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_header_parse_shape() {
        // El parser de headers espera \r\n\r\n — verificar con un buffer simulado
        // es async; testeamos solo el formato de frame.
        let header = format!("Content-Length: {}\r\n\r\n", 42).into_bytes();
        let header_str = String::from_utf8_lossy(&header);
        assert!(header_str.contains("Content-Length: 42"));
        assert!(header_str.ends_with("\r\n\r\n"));
    }

    #[tokio::test]
    async fn test_roundtrip_frame() {
        // Usar un duplex como stream: Content-Length <-> NDJSON no; aquí
        // testeamos que read_content_length_frame parsea un frame correcto.
        use tokio::io::{AsyncWriteExt, duplex};

        let (mut client_w, server_r) = duplex(1024);
        let payload = br#"{"jsonrpc":"2.0","id":1}"#;
        let mut frame = format!("Content-Length: {}\r\n\r\n", payload.len()).into_bytes();
        frame.extend_from_slice(payload);
        client_w.write_all(&frame).await.unwrap();
        client_w.shutdown().await.unwrap();

        let mut reader = tokio::io::BufReader::new(server_r);
        let body = read_content_length_frame(&mut reader).await.unwrap();
        assert_eq!(body, payload);
    }
}
