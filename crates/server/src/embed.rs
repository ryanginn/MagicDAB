//! MagicDAB inside another program (for example a multiplexer showing it as
//! its monitor), under a path of that program's web server and logged in by
//! it (docs/embedding.md):
//!
//! - Base path (`--base-path /listen`, `MAGICDAB_BASE_PATH`), for a reverse
//!   proxy that passes the whole path on: `/listen/x` is served as `/x`, and
//!   `/listen` sends the browser to `/listen/` (the addresses of the interface
//!   are relative to its page). A proxy that takes the prefix off needs
//!   nothing; the plain paths keep working beside it.
//! - Proxy login (`MAGICDAB_PROXY_TOKEN`, at least 32 characters): a
//!   connection that brings `X-MagicDAB-Proxy-Token` with the same secret is
//!   the admin's, the program in front having logged its own user in. Not
//!   by address: the tunnel comes from 127.0.0.1 as well.
//! - Embedded (`MAGICDAB_EMBEDDED=1`): no setup wizard, server map, chat,
//!   tunnel or updates of its own (`config::Settings::embedded`).

use axum::extract::Request;
use axum::http::uri::{PathAndQuery, Uri};
use axum::http::HeaderMap;
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use std::sync::OnceLock;

/// The header the program in front sets (and takes off the browser's requests).
pub const PROXY_HEADER: &str = "x-magicdab-proxy-token";
const TOKEN_MIN: usize = 32;

static BASE: OnceLock<String> = OnceLock::new();
static TOKEN: OnceLock<Option<String>> = OnceLock::new();
static EMBEDDED: OnceLock<bool> = OnceLock::new();

/// "/listen" from "listen", "/listen/", " /listen "; empty for none or "/".
pub fn normalize(path: &str) -> String {
    let p = path.trim().trim_matches('/');
    if p.is_empty()
        || !p.chars().all(|c| c.is_ascii_alphanumeric() || "-._~/".contains(c))
        || p.contains("//")
        || p.split('/').any(|s| s == "..")
    {
        String::new()
    } else {
        format!("/{p}")
    }
}

/// The settings of the environment and the command line, once at the start.
pub fn init(base_arg: Option<&str>) {
    let given = std::env::var("MAGICDAB_BASE_PATH").ok().or(base_arg.map(str::to_string)).unwrap_or_default();
    let base = normalize(&given);
    if !given.trim().trim_matches('/').is_empty() && base.is_empty() {
        log::warn!("base path {given:?} not taken: letters, digits and - . _ ~ / only");
    } else if !base.is_empty() {
        log::info!("served under {base}/ as well");
    }
    let _ = BASE.set(base);
    let token = std::env::var("MAGICDAB_PROXY_TOKEN").ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    let token = match token {
        Some(t) if t.len() < TOKEN_MIN => {
            log::warn!("MAGICDAB_PROXY_TOKEN has fewer than {TOKEN_MIN} characters: not taken, nobody logs in by it");
            None
        }
        Some(t) => {
            log::info!("logins by the proxy in front (MAGICDAB_PROXY_TOKEN) taken");
            Some(t)
        }
        None => None,
    };
    let _ = TOKEN.set(token);
    let embedded = std::env::var("MAGICDAB_EMBEDDED").is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
    if embedded {
        log::info!("embedded in another program: no setup wizard, server map, chat, tunnel or updates of its own");
    }
    let _ = EMBEDDED.set(embedded);
}

pub fn base_path() -> &'static str {
    BASE.get().map(String::as_str).unwrap_or("")
}

pub fn embedded() -> bool {
    EMBEDDED.get().copied().unwrap_or(false)
}

/// The request comes from the program in front with its secret.
pub fn proxy_admin(headers: &HeaderMap) -> bool {
    let Some(Some(token)) = TOKEN.get() else { return false };
    headers.get(PROXY_HEADER).and_then(|v| v.to_str().ok()).is_some_and(|v| same(v.trim().as_bytes(), token.as_bytes()))
}

/// (in the same time whatever the difference: the secret is not guessed byte by byte)
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Before the routes: the base path taken off (middleware of an outer router).
pub async fn strip_base(mut req: Request, next: Next) -> Response {
    let base = base_path();
    if base.is_empty() {
        return next.run(req).await;
    }
    let path = req.uri().path();
    if path == base {
        let query = req.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
        return Redirect::permanent(&format!("{base}/{query}")).into_response();
    }
    if let Some(rest) = strip(path, base) {
        let pq = match req.uri().query() {
            Some(q) => format!("{rest}?{q}"),
            None => rest.to_string(),
        };
        if let Ok(pq) = pq.parse::<PathAndQuery>() {
            let mut parts = req.uri().clone().into_parts();
            parts.path_and_query = Some(pq);
            if let Ok(uri) = Uri::from_parts(parts) {
                *req.uri_mut() = uri;
            }
        }
    }
    next.run(req).await
}

/// "/listen/x" less "/listen": "/x" ("/listener" is not under it).
fn strip<'a>(path: &'a str, base: &str) -> Option<&'a str> {
    path.strip_prefix(base).filter(|r| r.starts_with('/'))
}

/// The path of the page for its addresses (og:url): the base path, or the
/// prefix a proxy names (`X-Forwarded-Prefix`).
pub fn prefix(headers: &HeaderMap) -> String {
    let base = base_path();
    if !base.is_empty() {
        return base.to_string();
    }
    headers.get("x-forwarded-prefix").and_then(|v| v.to_str().ok()).map(normalize).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_paths_are_cleaned() {
        assert_eq!(normalize("listen"), "/listen");
        assert_eq!(normalize(" /listen/ "), "/listen");
        assert_eq!(normalize("/a/b"), "/a/b");
        assert_eq!(normalize("/"), "");
        assert_eq!(normalize(""), "");
        assert_eq!(normalize("/a/../b"), "");
        assert_eq!(normalize("/a\"><script>"), "");
        assert_eq!(normalize("a//b"), "");
    }

    #[test]
    fn only_paths_under_the_base_are_stripped() {
        assert_eq!(strip("/listen/ws", "/listen"), Some("/ws"));
        assert_eq!(strip("/listen/", "/listen"), Some("/"));
        assert_eq!(strip("/listener", "/listen"), None);
        assert_eq!(strip("/ws", "/listen"), None);
    }

    #[test]
    fn the_secret_is_compared_whole() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"abcd"));
        assert!(!same(b"", b"a"));
    }
}
