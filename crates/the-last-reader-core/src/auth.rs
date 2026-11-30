//! Google OAuth for installed apps: loopback redirect, PKCE, token exchange and storage.
//!
//! ```text
//! app ──opens browser──▶ accounts.google.com
//!  ▲                         │  consent
//!  │                         ▼
//!  └── code ── 127.0.0.1:8976/oauth2callback ──▶ token endpoint ──▶ tokens.json
//! ```
//!
//! The user registers a Desktop OAuth client and pastes its id and secret in Settings.
//! Those are Google's requirement for installed apps; Play Books itself hands out no scope.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use crate::books_api::Http;
use crate::error::{Error, Result};
use crate::model::{GoogleConfig, now_secs};

pub const AUTHORIZE_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const SCOPE: &str = "https://www.googleapis.com/auth/books openid email";
pub const REDIRECT_PATH: &str = "/oauth2callback";
pub const TOKENS_FILE: &str = "tokens.json";

const TOKEN_SKEW_SECS: i64 = 60;
const RANDOM_BYTES: usize = 32;
const MAX_REQUEST_BYTES: usize = 8 * 1024;
const REDIRECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(180);
const REDIRECT_POLL: std::time::Duration = std::time::Duration::from_millis(50);

/// A prepared authorization request. Build it, open `url`, then wait for the redirect.
#[derive(Clone, Debug)]
pub struct Login {
    pub url: String,
    pub state: String,
    pub verifier: String,
    pub redirect_uri: String,
}

impl Login {
    pub fn new(config: &GoogleConfig) -> Result<Self> {
        if !config.is_configured() {
            return Err(Error::Auth(
                "Google client id and secret are not set".into(),
            ));
        }

        let state = random_string()?;
        let verifier = random_string()?;
        let redirect_uri = config.redirect_uri();
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));

        let mut url = Url::parse(AUTHORIZE_URL).map_err(|e| Error::Auth(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("client_id", config.client_id.trim())
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", SCOPE)
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent")
            .append_pair("include_granted_scopes", "true")
            .append_pair("state", &state)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");

        Ok(Self {
            url: url.into(),
            state,
            verifier,
            redirect_uri,
        })
    }
}

/// Opens the system browser and waits for the loopback redirect. Blocking: call off the UI
/// thread.
pub fn sign_in(config: &GoogleConfig) -> Result<(Login, String)> {
    let login = Login::new(config)?;
    let listener = TcpListener::bind(("127.0.0.1", config.port)).map_err(|e| {
        Error::Auth(format!(
            "cannot listen on port {} for the redirect ({e}); change the port in Settings",
            config.port
        ))
    })?;

    open_browser(&login.url);
    let code = receive_code(listener, &login.state)?;
    Ok((login, code))
}

/// The query returned by the provider. pCloud adds the region host here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Callback {
    pub code: String,
    pub params: BTreeMap<String, String>,
}

/// Accepts one redirect. Extracted so tests can drive the listener directly.
pub fn receive_code(listener: TcpListener, expected_state: &str) -> Result<String> {
    receive_callback(listener, expected_state).map(|callback| callback.code)
}

/// Accepts one redirect and keeps every query parameter beside the code.
pub fn receive_callback(listener: TcpListener, expected_state: &str) -> Result<Callback> {
    listener
        .set_nonblocking(true)
        .map_err(|e| Error::Auth(format!("redirect listener failed: {e}")))?;
    let deadline = std::time::Instant::now() + REDIRECT_TIMEOUT;

    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if std::time::Instant::now() >= deadline {
                    return Err(Error::Auth(
                        "sign-in timed out; close the browser tab and try again".into(),
                    ));
                }
                std::thread::sleep(REDIRECT_POLL);
            }
            Err(e) => return Err(Error::Auth(format!("redirect failed: {e}"))),
        }
    };

    let mut stream = stream;
    let request = read_request(&mut stream)?;
    let callback = callback_from_request(&request, expected_state);
    respond(&mut stream, callback.is_ok());
    callback
}

fn read_request(stream: &mut TcpStream) -> Result<String> {
    let mut buffer = [0u8; MAX_REQUEST_BYTES];
    let read = stream
        .read(&mut buffer)
        .map_err(|e| Error::Auth(format!("redirect read failed: {e}")))?;
    Ok(String::from_utf8_lossy(&buffer[..read]).into_owned())
}

/// Pulls `code` out of `GET /oauth2callback?code=...&state=... HTTP/1.1`.
pub fn code_from_request(request: &str, expected_state: &str) -> Result<String> {
    callback_from_request(request, expected_state).map(|callback| callback.code)
}

/// Parses the redirect and keeps every query parameter, including pCloud's hostname.
pub fn callback_from_request(request: &str, expected_state: &str) -> Result<Callback> {
    let line = request
        .lines()
        .next()
        .ok_or_else(|| Error::Auth("empty redirect request".into()))?;
    let target = line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| Error::Auth("malformed redirect request".into()))?;
    let url = Url::parse(&format!("http://127.0.0.1{target}"))
        .map_err(|e| Error::Auth(format!("malformed redirect URL: {e}")))?;

    let mut params = BTreeMap::new();
    for (key, value) in url.query_pairs() {
        params.insert(key.into_owned(), value.into_owned());
    }

    if let Some(error) = params.get("error") {
        return Err(Error::Auth(format!("Sign-in was refused: {error}")));
    }
    if !params.contains_key("code") && !params.contains_key("state") {
        return Err(Error::Auth("this is not an OAuth redirect".into()));
    }
    if params.get("state").map(String::as_str) != Some(expected_state) {
        return Err(Error::Auth("sign-in state did not match; try again".into()));
    }

    let code = params
        .remove("code")
        .ok_or_else(|| Error::Auth("The provider returned no authorization code".into()))?;
    Ok(Callback { code, params })
}

fn respond(stream: &mut TcpStream, ok: bool) {
    let (title, message) = match ok {
        true => (
            "Signed in",
            "You can close this tab and return to The Last Reader.",
        ),
        false => (
            "Sign-in failed",
            "Return to The Last Reader to see what went wrong.",
        ),
    };
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>{title}</title>\
         <style>body{{font:16px/1.6 -apple-system,system-ui,sans-serif;background:#f7f4ee;color:#202124;\
         display:grid;place-items:center;height:100vh;margin:0}}main{{text-align:center}}\
         h1{{font:600 28px/1.2 Georgia,serif}}</style>\
         <main><h1>{title}</h1><p>{message}</p></main>"
    );
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// Tokens kept on disk. `expires_at` is epoch seconds with a safety margin already applied.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Tokens {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_at: i64,
    #[serde(default)]
    pub scope: String,
    /// pCloud stores the account's API host here; every other provider leaves it empty.
    #[serde(default)]
    pub api_host: Option<String>,
}

impl Tokens {
    pub fn is_valid(&self, now: i64) -> bool {
        !self.access_token.is_empty() && self.expires_at > now
    }

    pub fn can_refresh(&self) -> bool {
        self.refresh_token
            .as_deref()
            .is_some_and(|token| !token.is_empty())
    }
}

/// Exchanges an authorization code for tokens.
pub fn exchange<H: Http>(
    http: &H,
    config: &GoogleConfig,
    login: &Login,
    code: &str,
) -> Result<Tokens> {
    let raw = http.post_form(
        TOKEN_URL,
        &[
            ("code", code),
            ("client_id", config.client_id.trim()),
            ("client_secret", config.client_secret.trim()),
            ("redirect_uri", &login.redirect_uri),
            ("grant_type", "authorization_code"),
            ("code_verifier", &login.verifier),
        ],
    )?;
    parse_tokens(&raw, None)
}

/// Refreshes an expired access token, keeping the old refresh token when Google omits one.
pub fn refresh<H: Http>(http: &H, config: &GoogleConfig, tokens: &Tokens) -> Result<Tokens> {
    let refresh_token = tokens
        .refresh_token
        .as_deref()
        .filter(|token| !token.is_empty())
        .ok_or_else(|| Error::Auth("no refresh token; sign in again".into()))?;

    let raw = http.post_form(
        TOKEN_URL,
        &[
            ("client_id", config.client_id.trim()),
            ("client_secret", config.client_secret.trim()),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ],
    )?;
    parse_tokens(&raw, Some(refresh_token))
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    scope: String,
}

fn parse_tokens(raw: &[u8], previous_refresh: Option<&str>) -> Result<Tokens> {
    let response: TokenResponse = serde_json::from_slice(raw)
        .map_err(|e| Error::Auth(format!("unexpected token response: {e}")))?;
    let lifetime = response.expires_in.unwrap_or(3600);
    Ok(Tokens {
        access_token: response.access_token,
        refresh_token: response
            .refresh_token
            .or_else(|| previous_refresh.map(str::to_string)),
        expires_at: now_secs() + lifetime - TOKEN_SKEW_SECS,
        scope: response.scope,
        api_host: None,
    })
}

/// Reads and writes `tokens.json` with owner-only permissions.
pub struct TokenStore {
    path: PathBuf,
}

impl TokenStore {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            path: root.as_ref().join(TOKENS_FILE),
        }
    }

    pub fn load(&self) -> Option<Tokens> {
        let text = std::fs::read_to_string(&self.path).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn save(&self, tokens: &Tokens) -> Result<()> {
        let text = serde_json::to_vec_pretty(tokens)?;
        std::fs::write(&self.path, text)?;
        restrict(&self.path)?;
        Ok(())
    }

    pub fn clear(&self) -> Result<()> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

#[cfg(unix)]
fn restrict(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict(_: &Path) -> Result<()> {
    Ok(())
}

fn random_string() -> Result<String> {
    let mut bytes = [0u8; RANDOM_BYTES];
    getrandom::fill(&mut bytes).map_err(|e| Error::Auth(format!("no system randomness: {e}")))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn open_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = std::process::Command::new("cmd");
        command.args(["/C", "start", ""]);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");

    let _ = command.arg(url).spawn();
}

#[cfg(test)]
mod tests;
