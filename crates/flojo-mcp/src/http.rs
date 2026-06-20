/// Options for the HTTP transport.
#[derive(Debug, Clone, Default)]
pub struct HttpOptions {
    pub shutdown: Option<crate::CancellationToken>,
    #[cfg(feature = "rate-limit")]
    pub rate_limit: Option<RateLimitConfig>,
    #[cfg(feature = "rate-limit")]
    pub bearer_token: Option<String>,
}

#[cfg(feature = "rate-limit")]
#[derive(Debug, Clone)]
pub struct RateLimitConfig {
    pub requests_per_second: u32,
    pub burst_size: u32,
}

#[cfg(feature = "rate-limit")]
impl RateLimitConfig {
    pub fn per_second(requests_per_second: u32, burst_size: u32) -> Self {
        Self {
            requests_per_second,
            burst_size,
        }
    }
}

#[cfg(feature = "rate-limit")]
pub async fn bearer_auth(
    axum::extract::State(token): axum::extract::State<std::sync::Arc<String>>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Result<axum::response::Response, axum::http::StatusCode> {
    let auth = request
        .headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok());
    match auth {
        Some(value) if value == format!("Bearer {token}") => Ok(next.run(request).await),
        _ => Err(axum::http::StatusCode::UNAUTHORIZED),
    }
}
