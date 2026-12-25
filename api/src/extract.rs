use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};

use axum::{
    extract::{ConnectInfo, FromRequestParts},
    http::{HeaderMap, request::Parts},
};

use crate::state::AppState;

/// Best-effort client IP. When `TRUST_PROXY=true`, the right-most valid `X-Forwarded-For` value
/// (the one appended by the trusted reverse proxy) is preferred, then `X-Real-IP`. Client-supplied
/// values further to the left are never trusted. Otherwise the socket peer address wins.
pub struct ClientIp(pub String);

pub fn forwarded_ip(headers: &HeaderMap) -> Option<String> {
    if let Some(value) = headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
    {
        for candidate in value.rsplit(',') {
            let candidate = candidate.trim();
            if let Ok(ip) = candidate.parse::<IpAddr>() {
                return Some(ip.to_string());
            }
        }
    }
    headers
        .get("x-real-ip")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<IpAddr>().ok())
        .map(|ip| ip.to_string())
}

pub fn resolve_client_ip(
    trust_proxy: bool,
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
) -> String {
    if trust_proxy && let Some(ip) = forwarded_ip(headers) {
        return ip;
    }
    peer.map(|address| address.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

impl FromRequestParts<AppState> for ClientIp {
    type Rejection = Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(address)| *address);
        Ok(Self(resolve_client_ip(
            state.config.trust_proxy,
            &parts.headers,
            peer,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn trusted_proxy_uses_proxy_appended_forwarded_ip() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("203.0.113.9, 10.0.0.2"),
        );
        let peer: SocketAddr = "127.0.0.1:8080".parse().unwrap();
        // A client can prepend arbitrary entries; only the value appended by our trusted proxy is
        // authoritative.
        assert_eq!(resolve_client_ip(true, &headers, Some(peer)), "10.0.0.2");
        assert_eq!(resolve_client_ip(false, &headers, Some(peer)), "127.0.0.1");
    }

    #[test]
    fn invalid_forwarded_values_fall_back_to_real_ip_or_peer() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_static("not-an-ip"));
        headers.insert("x-real-ip", HeaderValue::from_static("198.51.100.7"));
        assert_eq!(forwarded_ip(&headers).as_deref(), Some("198.51.100.7"));
        headers.remove("x-real-ip");
        let peer: SocketAddr = "127.0.0.1:8080".parse().unwrap();
        assert_eq!(resolve_client_ip(true, &headers, Some(peer)), "127.0.0.1");
    }
}
