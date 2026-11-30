//! OAuth request, redirect and token tests. No network is touched.

use std::sync::{Arc, Mutex};

use super::*;
use crate::books_api::Http;

type Form = Vec<(String, String)>;

struct Fake {
    response: String,
    calls: Arc<Mutex<Vec<Form>>>,
}

impl Fake {
    fn new(response: &str) -> Self {
        Self {
            response: response.into(),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl Http for Fake {
    fn get(&self, _: &str, _: Option<&str>) -> Result<Vec<u8>> {
        Ok(Vec::new())
    }

    fn post_form(&self, _: &str, form: &[(&str, &str)]) -> Result<Vec<u8>> {
        self.calls.lock().unwrap().push(
            form.iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        );
        Ok(self.response.clone().into_bytes())
    }
}

fn config() -> GoogleConfig {
    GoogleConfig {
        client_id: "client.apps.googleusercontent.com".into(),
        client_secret: "secret".into(),
        api_key: String::new(),
        port: 8976,
    }
}

fn find<'a>(form: &'a [(String, String)], key: &str) -> &'a str {
    form.iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap()
}

#[test]
fn builds_a_pkce_authorization_url() {
    let login = Login::new(&config()).unwrap();
    let url = Url::parse(&login.url).unwrap();
    let params: std::collections::HashMap<_, _> = url.query_pairs().collect();

    assert_eq!(params["client_id"], "client.apps.googleusercontent.com");
    assert_eq!(
        params["redirect_uri"],
        "http://127.0.0.1:8976/oauth2callback"
    );
    assert_eq!(params["response_type"], "code");
    assert_eq!(params["access_type"], "offline");
    assert_eq!(params["code_challenge_method"], "S256");
    assert_eq!(params["scope"], SCOPE);
    assert_eq!(params["state"], login.state);
    assert_ne!(params["code_challenge"], login.verifier);
    assert_eq!(login.verifier.len(), 43);
}

#[test]
fn refuses_to_start_without_client_credentials() {
    let err = Login::new(&GoogleConfig::default())
        .unwrap_err()
        .to_string();
    assert!(err.contains("client id"), "{err}");
}

#[test]
fn extracts_the_code_and_checks_state() {
    let request = "GET /oauth2callback?code=abc123&state=st HTTP/1.1\r\nHost: x\r\n\r\n";
    assert_eq!(code_from_request(request, "st").unwrap(), "abc123");
    assert!(code_from_request(request, "other").is_err());
    assert!(code_from_request("GET /?error=access_denied&state=st HTTP/1.1", "st").is_err());
    assert!(code_from_request("nonsense", "st").is_err());
}

#[test]
fn exchanges_a_code_with_pkce_verifier() {
    let fake = Fake::new(
        r#"{"access_token":"a-token","refresh_token":"r-token","expires_in":3600,"scope":"books"}"#,
    );
    let calls = fake.calls.clone();
    let cfg = config();
    let login = Login::new(&cfg).unwrap();
    let tokens = exchange(&fake, &cfg, &login, "code-1").unwrap();

    assert_eq!(tokens.access_token, "a-token");
    assert_eq!(tokens.refresh_token.as_deref(), Some("r-token"));
    assert!(tokens.is_valid(now_secs()));
    assert!(tokens.can_refresh());

    let calls = calls.lock().unwrap();
    assert_eq!(calls[0][0].0, "code");
    assert_eq!(find(&calls[0], "code"), "code-1");
    assert_eq!(find(&calls[0], "code_verifier"), login.verifier);
    assert_eq!(find(&calls[0], "grant_type"), "authorization_code");
}

#[test]
fn refresh_keeps_the_previous_refresh_token() {
    let fake = Fake::new(r#"{"access_token":"fresh","expires_in":1800}"#);
    let calls = fake.calls.clone();
    let old = Tokens {
        access_token: "old".into(),
        refresh_token: Some("keep-me".into()),
        expires_at: 0,
        scope: String::new(),
        api_host: None,
    };
    let tokens = refresh(&fake, &config(), &old).unwrap();

    assert_eq!(tokens.access_token, "fresh");
    assert_eq!(tokens.refresh_token.as_deref(), Some("keep-me"));
    let calls = calls.lock().unwrap();
    assert_eq!(find(&calls[0], "refresh_token"), "keep-me");
}

#[test]
fn refresh_without_a_token_is_an_error() {
    let tokens = Tokens::default();
    let err = refresh(&Fake::new("{}"), &config(), &tokens)
        .unwrap_err()
        .to_string();
    assert!(err.contains("sign in again"), "{err}");
}

#[test]
fn token_store_round_trips_and_restricts_permissions() {
    let dir = tempfile::tempdir().unwrap();
    let store = TokenStore::new(dir.path());
    let tokens = Tokens {
        access_token: "a".into(),
        refresh_token: Some("r".into()),
        expires_at: 123,
        scope: "books".into(),
        api_host: None,
    };
    store.save(&tokens).unwrap();
    assert_eq!(store.load().unwrap(), tokens);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.path().join(TOKENS_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    store.clear().unwrap();
    assert!(store.load().is_none());
}

#[test]
fn loopback_receives_one_redirect() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || receive_code(listener, "state-1"));

    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .write_all(
            b"GET /oauth2callback?code=from-google&state=state-1 HTTP/1.1\r\nHost: x\r\n\r\n",
        )
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();

    assert!(response.contains("200 OK"));
    assert!(response.contains("Signed in"));
    assert_eq!(handle.join().unwrap().unwrap(), "from-google");
}
