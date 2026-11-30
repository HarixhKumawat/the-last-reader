//! OAuth for the cloud shelves: loopback redirect, PKCE, token exchange and refresh.
//!
//! ```text
//! connect ──▶ provider consent ──▶ 127.0.0.1:8976/oauth2callback
//!                                           │ code
//!                                           ▼
//!                                  token endpoint ──▶ remote-tokens.json
//! ```
//!
//! Every provider uses the reader's own app registration. Google still requires a client
//! secret for installed apps; Microsoft and Dropbox accept a public client with PKCE.

use std::net::TcpListener;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use url::Url;

use super::{OAuthApp, Provider, REDIRECT_PATH, Request, Wire, ensure_ok};
use crate::auth::{self, Tokens};
use crate::error::{Error, Result};
use crate::model::now_secs;

pub const GOOGLE_AUTHORIZE: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const GOOGLE_TOKEN: &str = "https://oauth2.googleapis.com/token";
pub const MICROSOFT_AUTHORIZE: &str =
    "https://login.microsoftonline.com/common/oauth2/v2.0/authorize";
pub const MICROSOFT_TOKEN: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/token";
pub const DROPBOX_AUTHORIZE: &str = "https://www.dropbox.com/oauth2/authorize";
pub const DROPBOX_TOKEN: &str = "https://api.dropboxapi.com/oauth2/token";

pub const GOOGLE_SCOPE: &str = "https://www.googleapis.com/auth/drive.readonly";
pub const MICROSOFT_SCOPE: &str = "Files.Read offline_access";
pub const DROPBOX_SCOPE: &str = "files.metadata.read files.content.read";

const TOKEN_SKEW_SECS: i64 = 60;
const RANDOM_BYTES: usize = 32;

/// A prepared authorization request. Build it, open `url`, then wait for the redirect.
#[derive(Clone, Debug)]
pub struct Login {
    pub url: String,
    pub state: String,
    pub verifier: String,
    pub redirect_uri: String,
}

impl Login {
    pub fn new(provider: Provider, app: &OAuthApp, port: u16) -> Result<Self> {
        if !provider.is_cloud() {
            return Err(Error::Auth("a server directory needs no OAuth".into()));
        }
        if !app.is_configured(provider) {
            return Err(Error::Auth(format!(
                "{} client credentials are not set",
                provider.name()
            )));
        }

        let state = random_string()?;
        let verifier = random_string()?;
        let redirect_uri = format!("http://127.0.0.1:{port}{REDIRECT_PATH}");
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));

        let mut url =
            Url::parse(authorize_url(provider)).map_err(|error| Error::Auth(error.to_string()))?;
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("client_id", app.client_id.trim())
                .append_pair("redirect_uri", &redirect_uri)
                .append_pair("response_type", "code")
                .append_pair("scope", scope(provider))
                .append_pair("state", &state)
                .append_pair("code_challenge", &challenge)
                .append_pair("code_challenge_method", "S256");

            match provider {
                Provider::Drive => {
                    query
                        .append_pair("access_type", "offline")
                        .append_pair("prompt", "consent")
                        .append_pair("include_granted_scopes", "true");
                }
                Provider::OneDrive => {
                    query.append_pair("response_mode", "query");
                }
                Provider::Dropbox => {
                    query.append_pair("token_access_type", "offline");
                }
                Provider::Server => {}
            }
        }

        Ok(Self {
            url: url.into(),
            state,
            verifier,
            redirect_uri,
        })
    }
}

/// Opens the browser and waits for the loopback redirect. Blocking: call off the UI thread.
pub fn sign_in(provider: Provider, app: &OAuthApp, port: u16) -> Result<(Login, String)> {
    let login = Login::new(provider, app, port)?;
    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|error| {
        Error::Auth(format!(
            "cannot listen on port {port} for the redirect ({error}); change the port and try again"
        ))
    })?;

    open_browser(&login.url);
    let code = auth::receive_code(listener, &login.state)?;
    Ok((login, code))
}

/// Exchanges an authorization code for tokens.
pub fn exchange<W: Wire>(
    wire: &W,
    provider: Provider,
    app: &OAuthApp,
    login: &Login,
    code: &str,
) -> Result<Tokens> {
    let mut form = vec![
        ("code", code),
        ("client_id", app.client_id.trim()),
        ("redirect_uri", login.redirect_uri.as_str()),
        ("grant_type", "authorization_code"),
        ("code_verifier", login.verifier.as_str()),
    ];
    if let Some(secret) = secret(provider, app) {
        form.push(("client_secret", secret));
    }
    if provider == Provider::OneDrive {
        form.push(("scope", MICROSOFT_SCOPE));
    }

    let response = wire.send(
        &Request::post(token_url(provider), form_body(&form))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json"),
    )?;
    parse_tokens(&ensure_ok(response)?.body, None)
}

/// Refreshes an expired access token, keeping the old refresh token when one is omitted.
pub fn refresh<W: Wire>(
    wire: &W,
    provider: Provider,
    app: &OAuthApp,
    tokens: &Tokens,
) -> Result<Tokens> {
    let refresh_token = tokens
        .refresh_token
        .as_deref()
        .filter(|token| !token.is_empty())
        .ok_or_else(|| Error::Auth("the session expired; connect again".into()))?;

    let mut form = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", app.client_id.trim()),
    ];
    if let Some(secret) = secret(provider, app) {
        form.push(("client_secret", secret));
    }
    if provider == Provider::OneDrive {
        form.push(("scope", MICROSOFT_SCOPE));
    }

    let response = wire.send(
        &Request::post(token_url(provider), form_body(&form))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json"),
    )?;
    parse_tokens(&ensure_ok(response)?.body, Some(refresh_token))
}

fn authorize_url(provider: Provider) -> &'static str {
    match provider {
        Provider::Drive => GOOGLE_AUTHORIZE,
        Provider::OneDrive => MICROSOFT_AUTHORIZE,
        Provider::Dropbox => DROPBOX_AUTHORIZE,
        Provider::Server => GOOGLE_AUTHORIZE,
    }
}

fn token_url(provider: Provider) -> &'static str {
    match provider {
        Provider::Drive => GOOGLE_TOKEN,
        Provider::OneDrive => MICROSOFT_TOKEN,
        Provider::Dropbox => DROPBOX_TOKEN,
        Provider::Server => GOOGLE_TOKEN,
    }
}

fn scope(provider: Provider) -> &'static str {
    match provider {
        Provider::Drive => GOOGLE_SCOPE,
        Provider::OneDrive => MICROSOFT_SCOPE,
        Provider::Dropbox => DROPBOX_SCOPE,
        Provider::Server => GOOGLE_SCOPE,
    }
}

fn secret(provider: Provider, app: &OAuthApp) -> Option<&str> {
    let secret = app.client_secret.trim();
    if secret.is_empty() && provider.needs_secret() {
        return None;
    }
    (!secret.is_empty()).then_some(secret)
}

fn form_body(form: &[(&str, &str)]) -> Vec<u8> {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(form)
        .finish()
        .into_bytes()
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    scope: Option<String>,
}

fn parse_tokens(raw: &[u8], previous_refresh: Option<&str>) -> Result<Tokens> {
    let response: TokenResponse = serde_json::from_slice(raw)
        .map_err(|error| Error::Auth(format!("unexpected token response: {error}")))?;
    let lifetime = response.expires_in.unwrap_or(3600);
    Ok(Tokens {
        access_token: response.access_token,
        refresh_token: response
            .refresh_token
            .or_else(|| previous_refresh.map(str::to_string)),
        expires_at: now_secs() + lifetime - TOKEN_SKEW_SECS,
        scope: response.scope.unwrap_or_default(),
    })
}

fn random_string() -> Result<String> {
    let mut bytes = [0u8; RANDOM_BYTES];
    getrandom::fill(&mut bytes)
        .map_err(|error| Error::Auth(format!("no system randomness: {error}")))?;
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
