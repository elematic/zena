//! Fail-closed, host-allowlisted `wasi:http/client@0.3.0` +
//! `wasi:http/types@0.3.0` binding for top-level ZenaFX applications.
//!
//! Embedded micro-apps mounted via `zenafx:host/embed@0.1.0` are never linked
//! with `wasi:http/*` and remain strictly zero-network-capability.

use std::future::Future;

use anyhow::Result;
use http::uri::Authority;
use http::{Request, Response, Uri};
use wasmtime::component::Linker;
use wasmtime_wasi_http::{Error, RequestOptions, WasiBody, WasiHttpHooks, WasiHttpView};
use zena_runtime::http_client::HttpHooks;

/// One normalized entry in a top-level ZenaFX app's `--allow-http-host` list.
#[derive(Clone, Debug, PartialEq, Eq)]
struct AllowedHostEntry {
    /// Lowercase host without brackets for IPv6 or standard hostname/IPv4.
    host: String,
    /// Optional explicit port; when `None`, any port on `host` is permitted.
    port: Option<u16>,
}

/// Normalize a host string by stripping surrounding IPv6 brackets and
/// lowercasing ASCII letters.
fn normalize_host(host: &str) -> String {
    let trimmed = host.trim();
    let unbracketed = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    unbracketed.to_ascii_lowercase()
}

/// Parse one `--allow-http-host` value (`host`, `host:port`, `[::1]`, or
/// `[::1]:port`). Rejects empty strings, wildcards, schemes, or paths.
fn parse_allowed_entry(raw: &str) -> Option<AllowedHostEntry> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('*')
        || trimmed.contains('/')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains('@')
    {
        return None;
    }
    let authority: Authority = trimmed.parse().ok()?;
    let host = normalize_host(authority.host());
    if host.is_empty() {
        return None;
    }
    Some(AllowedHostEntry {
        host,
        port: authority.port_u16(),
    })
}

fn default_port_for_scheme(scheme: Option<&str>) -> Option<u16> {
    match scheme.map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("https") => Some(443),
        Some("http") => Some(80),
        _ => None,
    }
}

/// `WasiHttpHooks` wrapper around `zena-runtime`'s pooled [`HttpHooks`] that
/// enforces a fail-closed host allowlist.
///
/// If `allowed` is empty, every outgoing request is refused with
/// [`Error::HttpRequestDenied`].
pub struct ScopedHttpHooks {
    inner: HttpHooks,
    allowed: Vec<AllowedHostEntry>,
}

impl ScopedHttpHooks {
    /// Build fail-closed HTTP hooks allowing only the listed hosts.
    pub fn new(allowed_hosts: &[String]) -> Self {
        let allowed = allowed_hosts
            .iter()
            .filter_map(|raw| parse_allowed_entry(raw))
            .collect();
        Self {
            inner: HttpHooks::default(),
            allowed,
        }
    }

    /// Fail-closed hooks that refuse all outgoing HTTP requests.
    pub fn deny_all() -> Self {
        Self::new(&[])
    }

    /// Return whether `uri` is permitted by this allowlist.
    pub fn is_uri_allowed(&self, uri: &Uri) -> bool {
        if self.allowed.is_empty() {
            return false;
        }
        let Some(authority) = uri.authority() else {
            return false;
        };
        let req_host = normalize_host(authority.host());
        if req_host.is_empty() {
            return false;
        }
        let req_port = authority
            .port_u16()
            .or_else(|| default_port_for_scheme(uri.scheme_str()));

        self.allowed.iter().any(|entry| {
            if entry.host != req_host {
                return false;
            }
            match entry.port {
                Some(allowed_port) => req_port == Some(allowed_port),
                None => true,
            }
        })
    }
}

impl WasiHttpHooks for ScopedHttpHooks {
    fn set_host_header(&mut self) -> bool {
        self.inner.set_host_header()
    }

    fn send_request(
        &mut self,
        request: Request<WasiBody>,
        options: Option<RequestOptions>,
        fut: Box<dyn Future<Output = Result<(), Error>> + Send>,
    ) -> Box<
        dyn Future<
                Output = Result<
                    (
                        Response<WasiBody>,
                        Box<dyn Future<Output = Result<(), Error>> + Send>,
                    ),
                    Error,
                >,
            > + Send,
    > {
        if !self.is_uri_allowed(request.uri()) {
            _ = fut;
            log::warn!(
                "wasi:http/client denied request to non-allowlisted URI: {}",
                request.uri()
            );
            return Box::new(async { Err(Error::HttpRequestDenied) });
        }
        self.inner.send_request(request, options, fut)
    }
}

/// Bind `wasi:http/types@0.3.0` and `wasi:http/client@0.3.0` on `linker`.
///
/// Call only for top-level application and driver components — never for
/// embedded micro-apps mounted via `zenafx:host/embed`.
pub fn add_http_to_linker<T: WasiHttpView + 'static>(linker: &mut Linker<T>) -> Result<()> {
    wasmtime_wasi_http::p3::add_to_linker(linker)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_allowlist_denies_everything() {
        let hooks = ScopedHttpHooks::deny_all();
        assert!(!hooks.is_uri_allowed(&"https://api.anthropic.com/v1/messages".parse().unwrap()));
        assert!(!hooks.is_uri_allowed(&"http://127.0.0.1:8080/".parse().unwrap()));
        assert!(!hooks.is_uri_allowed(&"http://localhost/".parse().unwrap()));
    }

    #[test]
    fn host_only_entry_matches_case_insensitively_across_ports() {
        let hooks = ScopedHttpHooks::new(&[
            "API.Anthropic.COM".to_owned(),
            "127.0.0.1".to_owned(),
            "localhost".to_owned(),
            "[::1]".to_owned(),
        ]);
        assert!(hooks.is_uri_allowed(&"https://api.anthropic.com/v1/messages".parse().unwrap()));
        assert!(hooks.is_uri_allowed(&"https://API.ANTHROPIC.COM:443/v1".parse().unwrap()));
        assert!(hooks.is_uri_allowed(&"http://127.0.0.1:54321/echo".parse().unwrap()));
        assert!(hooks.is_uri_allowed(&"http://localhost:11434/v1/chat".parse().unwrap()));
        assert!(hooks.is_uri_allowed(&"http://[::1]:8080/ping".parse().unwrap()));

        // Subdomains and sibling hosts are rejected.
        assert!(!hooks.is_uri_allowed(&"https://evil.api.anthropic.com/".parse().unwrap()));
        assert!(!hooks.is_uri_allowed(&"https://api.openai.com/v1/chat".parse().unwrap()));
        assert!(!hooks.is_uri_allowed(&"http://127.0.0.2:8080/".parse().unwrap()));
    }

    #[test]
    fn explicit_port_entry_restricts_to_exact_port() {
        let hooks = ScopedHttpHooks::new(&["localhost:11434".to_owned(), "example.com:443".to_owned()]);
        assert!(hooks.is_uri_allowed(&"http://localhost:11434/v1/models".parse().unwrap()));
        assert!(!hooks.is_uri_allowed(&"http://localhost:8080/".parse().unwrap()));
        assert!(hooks.is_uri_allowed(&"https://example.com/path".parse().unwrap()));
        assert!(hooks.is_uri_allowed(&"https://example.com:443/path".parse().unwrap()));
        assert!(!hooks.is_uri_allowed(&"http://example.com/path".parse().unwrap()));
    }

    #[test]
    fn wildcard_and_malformed_entries_are_ignored() {
        let hooks = ScopedHttpHooks::new(&[
            "*".to_owned(),
            "*.example.com".to_owned(),
            "https://api.openai.com".to_owned(),
            "user@example.com".to_owned(),
            "".to_owned(),
        ]);
        assert!(!hooks.is_uri_allowed(&"https://api.openai.com/".parse().unwrap()));
        assert!(!hooks.is_uri_allowed(&"https://sub.example.com/".parse().unwrap()));
    }

    #[test]
    fn send_request_returns_http_request_denied_when_host_not_allowed() {
        let mut hooks = ScopedHttpHooks::new(&["api.anthropic.com".to_owned()]);
        let req = Request::builder()
            .uri("http://127.0.0.1:9999/secret")
            .body(WasiBody::default())
            .expect("request");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let fut = std::pin::Pin::from(hooks.send_request(req, None, Box::new(async { Ok(()) })));
        let err = rt
            .block_on(fut)
            .err()
            .expect("non-allowlisted request must fail");
        assert!(
            matches!(err, Error::HttpRequestDenied),
            "expected HttpRequestDenied, got {err:?}"
        );
    }
}
