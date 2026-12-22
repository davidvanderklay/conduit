//! Sign in through the system browser, for servers with Google or OpenID Connect.
//!
//! The same exchange as `apps/web/src/lib/desktop-auth.ts`: the browser ends on a
//! one-time address on this computer, and the code it brings back only works
//! together with a secret that never leaves the app (PKCE).

use crate::api::{HTTP, Session, check, normalize_server_url, on_runtime};
use anyhow::{Context as _, Result, bail};
use base64::{Engine as _, prelude::BASE64_URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest as _, Sha256};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use url::Url;

/// The provider a server offers.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    #[serde(rename = "provider")]
    pub kind: String,
    pub display_name: String,
}

/// Asks a server which provider it offers, if any.
pub async fn provider(server: String) -> Result<Option<Provider>> {
    #[derive(Deserialize)]
    struct Config {
        oidc: serde_json::Value,
    }
    on_runtime(async move {
        let server = normalize_server_url(&server)?;
        let response = HTTP.get(format!("{server}/v1/auth/config")).send().await?;
        let config: Config = check(response).await?.json().await?;
        if config.oidc["enabled"] != true {
            return Ok(None);
        }
        Ok(Some(serde_json::from_value(config.oidc)?))
    })
    .await
}

/// A sign-in waiting for the browser.
pub struct BrowserSignIn {
    /// The page to open in the browser.
    pub url: String,
    server: String,
    request: String,
    verifier: String,
    listener: TcpListener,
}

impl BrowserSignIn {
    pub async fn start(server: String) -> Result<Self> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Handoff {
            request_id: String,
        }
        on_runtime(async move {
            let server = normalize_server_url(&server)?;
            let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
            let port = listener.local_addr()?.port();
            // Two random UUIDs hold 244 random bits.
            let verifier = [uuid::Uuid::new_v4(), uuid::Uuid::new_v4()]
                .map(|id| id.simple().to_string())
                .concat();
            let response = HTTP
                .post(format!("{server}/v1/auth/desktop/start"))
                .json(&json!({
                    "callbackUrl": format!("http://127.0.0.1:{port}/oauth/callback"),
                    "codeChallenge": challenge(&verifier),
                }))
                .send()
                .await
                .context("Could not reach the server.")?;
            let handoff: Handoff = check(response).await?.json().await?;
            let mut url = Url::parse(&format!("{server}/v1/auth/desktop/authorize"))?;
            url.query_pairs_mut()
                .append_pair("request", &handoff.request_id);
            Ok(Self {
                url: url.into(),
                server,
                request: handoff.request_id,
                verifier,
                listener,
            })
        })
        .await
    }

    /// Waits for the browser to come back, then trades its code for a session.
    pub async fn finish(self) -> Result<Session> {
        #[derive(Deserialize)]
        struct Exchange {
            token: String,
        }
        on_runtime(async move {
            let code = timeout(Duration::from_secs(5 * 60), self.code())
                .await
                .context("Sign-in expired. Try again.")??;
            let response = HTTP
                .post(format!("{}/v1/auth/desktop/exchange", self.server))
                .json(&json!({
                    "requestId": self.request,
                    "code": code,
                    "verifier": self.verifier,
                }))
                .send()
                .await?;
            let exchange: Exchange = check(response).await?.json().await?;
            Ok(Session::new(self.server, exchange.token))
        })
        .await
    }

    async fn code(&self) -> Result<String> {
        loop {
            let (mut stream, _) = self.listener.accept().await?;
            // Browsers also open connections they never use, so do not wait long.
            let line = timeout(Duration::from_secs(1), request_line(&mut stream)).await;
            let answer = line
                .ok()
                .and_then(Result::ok)
                .and_then(|line| callback(&line, &self.request));
            let (status, page) = match answer {
                Some(_) => ("200 OK", PAGE),
                None => ("404 Not Found", ""),
            };
            let _ = stream
                .write_all(
                    format!(
                        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
                         Content-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{page}",
                        page.len()
                    )
                    .as_bytes(),
                )
                .await;
            let _ = stream.shutdown().await;
            if let Some(answer) = answer {
                return answer;
            }
        }
    }
}

const PAGE: &str = "<!doctype html><title>Conduit</title>\
    <style>body{color-scheme:dark;background:#09090b;color:#e4e4e7;font:16px system-ui;display:grid;place-items:center;min-height:100vh;margin:0}</style>\
    <h1>Return to Conduit</h1>";

fn challenge(verifier: &str) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
}

async fn request_line(stream: &mut TcpStream) -> Result<String> {
    let mut request = Vec::new();
    while !request.contains(&b'\n') {
        if request.len() > 8192 || stream.read_buf(&mut request).await? == 0 {
            bail!("not an HTTP request");
        }
    }
    let line = request.split(|byte| *byte == b'\n').next();
    Ok(String::from_utf8_lossy(line.unwrap_or_default()).into_owned())
}

/// The code or error in a callback. Nothing for any request that does not belong
/// to this sign-in, so other pages and programs cannot end it.
fn callback(line: &str, request: &str) -> Option<Result<String>> {
    let path = line.strip_prefix("GET ")?.split(' ').next()?;
    let url = Url::parse("http://127.0.0.1").ok()?.join(path).ok()?;
    let value = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    if url.path() != "/oauth/callback" || value("request")? != request {
        return None;
    }
    match value("error") {
        Some(error) => Some(Err(anyhow::anyhow!("Browser sign-in failed: {error}"))),
        None => value("code").map(Ok),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenge_matches_the_pkce_standard() {
        // The example in RFC 7636, appendix B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn only_this_sign_in_is_accepted() {
        let read = |path: &str| callback(&format!("GET {path} HTTP/1.1\r"), "mine");
        let code = read("/oauth/callback?request=mine&code=abc").unwrap();
        assert_eq!(code.unwrap(), "abc");
        let denied = read("/oauth/callback?request=mine&error=access_denied").unwrap();
        assert!(denied.is_err());
        for other in [
            "/favicon.ico",
            "/oauth/callback?request=other&code=abc",
            "/oauth/callback?code=abc",
        ] {
            assert!(read(other).is_none(), "{other}");
        }
    }
}
