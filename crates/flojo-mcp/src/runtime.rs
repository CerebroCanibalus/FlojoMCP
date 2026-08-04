use rmcp::ServiceExt;
use rmcp::transport::stdio;
use tracing::Instrument;

use crate::error::ServerError;
use crate::server::FlojoServer;

pub async fn flojo_run_stdio<S: FlojoServer>(server: S) -> Result<(), ServerError> {
    let span = tracing::info_span!("flojo.runtime.stdio", server.name = S::name());
    async {
        tracing::info!(
            server.name = S::name(),
            "starting stdio server with NDJSON framing"
        );
        let service = server
            .serve(stdio())
            .await
            .map_err(|e| ServerError::Initialize(Box::new(e)))?;
        service.waiting().await?;
        Ok(())
    }
    .instrument(span)
    .await
}

/// Server MCP stdio con framing **Content-Length** (LSP-style).
///
/// OpenCode 1.18 y varios clientes MCP esperan `Content-Length: N\r\n\r\n{json}`,
/// no NDJSON. Usar este runtime en vez de [`flojo_run_stdio`] para esos clientes.
pub async fn flojo_run_stdio_cl<S: FlojoServer>(server: S) -> Result<(), ServerError> {
    let span = tracing::info_span!("flojo.runtime.stdio_cl", server.name = S::name());
    async {
        tracing::info!(
            server.name = S::name(),
            "starting stdio server with Content-Length framing"
        );
        let service = server
            .serve(crate::transport_cl::stdio_cl())
            .await
            .map_err(|e| ServerError::Initialize(Box::new(e)))?;
        service.waiting().await?;
        Ok(())
    }
    .instrument(span)
    .await
}

#[cfg(feature = "http")]
pub async fn flojo_run_http<S>(
    server_factory: impl Fn() -> S + Send + Sync + 'static,
    addr: &str,
) -> Result<(), ServerError>
where
    S: FlojoServer,
{
    flojo_run_http_with_options(server_factory, addr, crate::http::HttpOptions::default()).await
}

#[cfg(feature = "http")]
pub async fn flojo_run_http_with_shutdown<S>(
    server_factory: impl Fn() -> S + Send + Sync + 'static,
    addr: &str,
    shutdown: Option<crate::CancellationToken>,
) -> Result<(), ServerError>
where
    S: FlojoServer,
{
    flojo_run_http_with_options(
        server_factory,
        addr,
        crate::http::HttpOptions {
            shutdown,
            ..Default::default()
        },
    )
    .await
}

#[cfg(feature = "http")]
pub async fn flojo_run_http_with_options<S>(
    server_factory: impl Fn() -> S + Send + Sync + 'static,
    addr: &str,
    options: crate::http::HttpOptions,
) -> Result<(), ServerError>
where
    S: FlojoServer,
{
    use rmcp::transport::streamable_http_server::{
        StreamableHttpService, session::local::LocalSessionManager,
    };
    use std::sync::Arc;
    use tracing::Instrument;

    let span =
        tracing::info_span!("flojo.runtime.http", server.name = S::name(), bind.addr = %addr);
    async {
        tracing::info!(server.name = S::name(), bind.addr = %addr, "starting HTTP server");
        let session_manager: Arc<LocalSessionManager> = Arc::new(LocalSessionManager::default());
        let service = StreamableHttpService::new(
            move || Ok(server_factory()),
            session_manager,
            Default::default(),
        );

        async fn health() -> axum::Json<serde_json::Value> {
            axum::Json(serde_json::json!({ "status": "ok" }))
        }

        let mut router = axum::Router::new().route("/health", axum::routing::get(health));

        let mcp_service = axum::Router::new().nest_service("/mcp", service);

        #[cfg(feature = "rate-limit")]
        let mcp_service = {
            let svc = mcp_service;
            let svc = if let Some(config) = options.rate_limit {
                use std::num::NonZeroU32;
                let burst_size = NonZeroU32::new(config.burst_size.max(1)).unwrap();
                let per_second = NonZeroU32::new(config.requests_per_second.max(1)).unwrap();
                let gov_config = tower_governor::governor::GovernorConfigBuilder::default()
                    .per_second(per_second.get() as u64)
                    .burst_size(burst_size.get())
                    .finish()
                    .expect("failed to build rate limiter config");
                svc.layer(tower_governor::GovernorLayer::new(gov_config))
            } else {
                svc
            };
            if let Some(token) = options.bearer_token {
                svc.layer(axum::middleware::from_fn_with_state(
                    std::sync::Arc::new(token),
                    crate::http::bearer_auth,
                ))
            } else {
                svc
            }
        };

        router = router.merge(mcp_service);

        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|e| ServerError::Io(e.to_string()))?;

        let shutdown_token = options.shutdown.unwrap_or_else(|| {
            let token = crate::CancellationToken::new();
            let token_clone = token.clone();
            tokio::spawn(async move {
                let _ = tokio::signal::ctrl_c().await;
                token_clone.cancel();
            });
            token
        });

        axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                shutdown_token.cancelled().await;
            })
            .await
            .map_err(|e| ServerError::Io(e.to_string()))?;
        Ok(())
    }
    .instrument(span)
    .await
}
