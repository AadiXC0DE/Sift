//! “Continue with ChatGPT”: OpenAI's sign-in for open-source apps, which lets
//! someone use their ChatGPT plan here.
//! <https://developers.openai.com/siwc/token-sharing-open-source>
//!
//! The refresh token is in the system keychain, the access token only in
//! memory. The client id OpenAI issued stays after signing out, because
//! signing in to the same account again must reuse it.

use super::offline;
use crate::ai::failed;
use crate::db::Db;
use crate::errors::SiftError;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use oauth2::PkceCodeChallenge;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const ISSUER: &str = "https://auth.openai.com";
const RESOURCE: &str = "https://api.openai.com/v1";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
/// The id for a first registration. Never saved, never used for tokens.
const FIRST_TIME: &str = "dynamic_agent_client";
const SECRET: &str = "ai:chatgpt";
const SETTING: &str = "ai_chatgpt";
const SIGN_IN_LIMIT: Duration = Duration::from_secs(600);

/// Error codes that mean a refresh token is really gone. Anything else, such
/// as a proxy's error page, must not cost the user their sign-in.
const ENDED: [&str; 6] = [
    "invalid_grant",
    "invalid_refresh_token",
    "token_expired",
    "refresh_token_expired",
    "refresh_token_invalidated",
    "refresh_token_reused",
];

/// One ChatGPT account that Sift was registered with. None of it is secret.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Registration {
    pub client_id: String,
    /// Empty while a first sign-in has not been completed.
    pub subject: String,
    pub email: String,
    /// The user signed in without allowing plan use, so it must be asked again.
    pub needs_consent: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Registrations {
    /// Identifies this copy of Sift to OpenAI; made once.
    host_id: String,
    /// The one used last comes first.
    known: Vec<Registration>,
}

impl Registrations {
    pub async fn load(db: &Db) -> Result<Self, SiftError> {
        let stored = db.setting_get_raw(SETTING).await.map_err(db_error)?;
        Ok(stored
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default())
    }

    async fn save(&self, db: &Db) -> Result<(), SiftError> {
        db.setting_set_raw(SETTING, &serde_json::to_string(self).unwrap_or_default())
            .await
            .map_err(db_error)
    }

    /// Accounts that can be offered again, the last one first.
    pub fn emails(&self) -> Vec<String> {
        let known = self.known.iter().filter(|r| !r.subject.is_empty());
        known.map(|r| r.email.clone()).collect()
    }

    fn current(&self) -> Option<&Registration> {
        self.known.first()
    }

    /// Put a registration first, replacing what was known about it.
    fn remember(&mut self, registration: Registration) {
        self.known.retain(|r| r.client_id != registration.client_id);
        self.known.insert(0, registration);
    }
}

/// Which ChatGPT account to sign in to.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Account {
    /// The last one, or a first one.
    #[default]
    Last,
    /// One Sift does not know yet.
    New,
    Known(String),
}

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

struct Access {
    token: String,
    /// Wall-clock time: a monotonic clock stands still while a laptop sleeps.
    renew_at: SystemTime,
}

/// The signed-in session. The lock also makes sure two requests never spend
/// the same single-use refresh token.
#[derive(Clone)]
pub struct Session {
    issuer: String,
    access: Arc<tokio::sync::Mutex<Option<Access>>>,
}

impl Default for Session {
    fn default() -> Self {
        Self::at(ISSUER)
    }
}

impl Session {
    fn at(issuer: &str) -> Self {
        Self {
            issuer: issuer.into(),
            access: Default::default(),
        }
    }

    /// Open the browser, wait for the answer, and keep the result. Returns the
    /// account's email.
    pub async fn sign_in(
        &self,
        db: &Db,
        account: Account,
        open: impl FnOnce(&str) -> Result<(), SiftError>,
    ) -> Result<String, SiftError> {
        let mut all = Registrations::load(db).await?;
        if all.host_id.is_empty() {
            all.host_id = format!("urn:uuid:{}", random_uuid());
            all.save(db).await?;
        }
        let mut known = match &account {
            Account::Last => all.current().cloned(),
            Account::Known(email) => all.known.iter().find(|r| r.email == *email).cloned(),
            // An id that was issued but never finished is as good as new.
            Account::New => all.known.iter().find(|r| r.subject.is_empty()).cloned(),
        }
        .unwrap_or_default();
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let redirect = format!(
            "http://127.0.0.1:{}/auth/callback",
            listener.local_addr()?.port()
        );
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let state = random_text();
        let nonce = random_text();
        let url = authorize_url(
            &self.issuer,
            &all.host_id,
            &known,
            &redirect,
            &state,
            &nonce,
            challenge.as_str(),
        )?;
        open(url.as_str())?;

        let answer = tokio::time::timeout(SIGN_IN_LIMIT, wait_for_callback(&listener, &state))
            .await
            .map_err(|_| failed("The sign-in took too long. Try again.", true))??;
        known.client_id = match (known.client_id.is_empty(), answer.client_id) {
            (true, Some(issued)) if issued != FIRST_TIME => issued,
            (false, None) => known.client_id.clone(),
            (false, Some(same)) if same == known.client_id => same,
            _ => return Err(unfinished()),
        };
        // Kept from here on: OpenAI issued it, so a failure below must not
        // register Sift a second time.
        all.remember(known.clone());
        all.save(db).await?;

        let tokens = self
            .request_tokens(&[
                ("grant_type", "authorization_code"),
                ("client_id", &known.client_id),
                ("code", &answer.code),
                ("code_verifier", verifier.secret()),
                ("redirect_uri", &redirect),
                ("resource", RESOURCE),
            ])
            .await
            .map_err(|_| unfinished())?;

        let identity = self
            .verify(&tokens.id_token, &known.client_id, &nonce)
            .await?;
        if !known.subject.is_empty() && identity.subject != known.subject {
            return Err(failed(
                "That’s a different ChatGPT account. Choose “Use another account” to switch.",
                false,
            ));
        }
        known.subject = identity.subject;
        known.email = identity.email;
        known.needs_consent = !tokens.scope.split_whitespace().any(|s| s == PLAN_SCOPE);
        all.remember(known.clone());
        all.save(db).await?;
        if known.needs_consent {
            return Err(failed(
                "Sift needs permission to use your ChatGPT plan. Connect again and allow it.",
                false,
            ));
        }
        let refresh = tokens.refresh_token.as_deref().ok_or_else(unfinished)?;
        crate::secrets::store(SECRET, refresh)?;
        *self.access.lock().await = Some(tokens.access());
        Ok(known.email)
    }

    /// A token for one request, renewed shortly before it runs out.
    ///
    /// The renewal runs on its own task. The caller may be cancelled at any
    /// moment, and a replacement token that is dropped after OpenAI has
    /// already retired the old one would end the sign-in.
    pub async fn access_token(&self, db: &Db) -> Result<String, SiftError> {
        let (session, db) = (self.clone(), db.clone());
        tokio::spawn(async move { session.renewed(&db).await })
            .await
            .map_err(|_| unreachable_now())?
    }

    async fn renewed(&self, db: &Db) -> Result<String, SiftError> {
        let mut access = self.access.lock().await;
        if let Some(current) = access.as_ref().filter(|a| SystemTime::now() < a.renew_at) {
            return Ok(current.token.clone());
        }
        let all = Registrations::load(db).await?;
        let known = all.current().ok_or_else(signed_out)?;
        let refresh = crate::secrets::load(SECRET)?.ok_or_else(signed_out)?;
        let tokens = match self
            .request_tokens(&[
                ("grant_type", "refresh_token"),
                ("client_id", &known.client_id),
                ("refresh_token", &refresh),
                ("resource", RESOURCE),
            ])
            .await
        {
            Ok(tokens) => tokens,
            Err(TokenError::Ended) => {
                *access = None;
                crate::secrets::remove(SECRET)?;
                return Err(signed_out());
            }
            Err(TokenError::Unavailable) => return Err(unreachable_now()),
        };
        if let Some(replacement) = &tokens.refresh_token {
            crate::secrets::store(SECRET, replacement)?;
        }
        let fresh = tokens.access();
        let token = fresh.token.clone();
        *access = Some(fresh);
        Ok(token)
    }

    /// Drop a token the API refused, so that the next one is new.
    pub async fn forget_access(&self) {
        *self.access.lock().await = None;
    }

    /// Sign out here and at OpenAI. Returns whether OpenAI confirmed it.
    pub async fn sign_out(&self, db: &Db) -> Result<bool, SiftError> {
        let mut access = self.access.lock().await;
        *access = None;
        let Some(refresh) = crate::secrets::load(SECRET)? else {
            return Ok(true);
        };
        let all = Registrations::load(db).await?;
        let client_id = all.current().map(|r| r.client_id.as_str()).unwrap_or("");
        let mut confirmed = false;
        for wait in [0, 1, 3] {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            let answer = http()?
                .post(format!("{}/api/accounts/oauth/revoke", self.issuer))
                .form(&[
                    ("token", refresh.as_str()),
                    ("token_type_hint", "refresh_token"),
                    ("client_id", client_id),
                ])
                .send()
                .await;
            match answer {
                Ok(r) if r.status().is_success() => {
                    confirmed = true;
                    break;
                }
                Ok(r) if !r.status().is_server_error() => break,
                _ => {}
            }
        }
        crate::secrets::remove(SECRET)?;
        Ok(confirmed)
    }

    async fn request_tokens(&self, form: &[(&str, &str)]) -> Result<Tokens, TokenError> {
        let response = http()
            .map_err(|_| TokenError::Unavailable)?
            .post(format!("{}/api/accounts/oauth/token", self.issuer))
            .form(form)
            .send()
            .await
            .map_err(|_| TokenError::Unavailable)?;
        let status = response.status();
        if status.is_success() {
            return response.json().await.map_err(|_| TokenError::Unavailable);
        }
        let body: Value = response.json().await.unwrap_or_default();
        let code = body["error"]
            .as_str()
            .or(body["error"]["code"].as_str())
            .unwrap_or("");
        log::warn!("chatgpt token request refused: {status} {code}");
        Err(if ENDED.contains(&code) {
            TokenError::Ended
        } else {
            TokenError::Unavailable
        })
    }

    /// Check who signed in: signature, issuer, audience, expiry and nonce.
    async fn verify(
        &self,
        token: &str,
        client_id: &str,
        nonce: &str,
    ) -> Result<Identity, SiftError> {
        let keys: Value = http()?
            .get(format!("{}/.well-known/jwks.json", self.issuer))
            .send()
            .await
            .map_err(offline)?
            .json()
            .await
            .map_err(offline)?;
        let now = crate::db::now_ms() / 1000;
        check_identity(token, &keys, &self.issuer, client_id, nonce, now)
            .ok_or_else(|| failed("Sift couldn’t verify the ChatGPT sign-in. Try again.", true))
    }
}

fn unreachable_now() -> SiftError {
    failed(
        "Couldn’t reach ChatGPT. Check your connection and try again.",
        true,
    )
}

fn unfinished() -> SiftError {
    failed("ChatGPT didn’t finish connecting Sift. Try again.", true)
}

fn signed_out() -> SiftError {
    SiftError::app(
        "ai_not_connected",
        "Your ChatGPT sign-in has ended. Connect again in Settings.",
        false,
    )
}

#[derive(Debug)]
enum TokenError {
    /// The sign-in is over; only the user can start a new one.
    Ended,
    /// Nothing is known about the sign-in. It is kept.
    Unavailable,
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    #[serde(default)]
    id_token: String,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    expires_in: u64,
}

impl Tokens {
    fn access(&self) -> Access {
        Access {
            token: self.access_token.clone(),
            renew_at: SystemTime::now() + Duration::from_secs(self.expires_in.saturating_sub(120)),
        }
    }
}

struct Identity {
    subject: String,
    email: String,
}

fn check_identity(
    token: &str,
    keys: &Value,
    issuer: &str,
    client_id: &str,
    nonce: &str,
    now: i64,
) -> Option<Identity> {
    let mut parts = token.split('.');
    let (header, payload, signature) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let decode = |part: &str| URL_SAFE_NO_PAD.decode(part).ok();
    let head: Value = serde_json::from_slice(&decode(header)?).ok()?;
    if head["alg"] != "RS256" {
        return None;
    }
    let key = keys["keys"]
        .as_array()?
        .iter()
        .find(|k| k["kid"] == head["kid"] && k["kty"] == "RSA")?;
    ring::signature::RsaPublicKeyComponents {
        n: decode(key["n"].as_str()?)?,
        e: decode(key["e"].as_str()?)?,
    }
    .verify(
        &ring::signature::RSA_PKCS1_2048_8192_SHA256,
        format!("{header}.{payload}").as_bytes(),
        &decode(signature)?,
    )
    .ok()?;

    let claims: Value = serde_json::from_slice(&decode(payload)?).ok()?;
    let audience = match &claims["aud"] {
        Value::String(one) => one == client_id,
        Value::Array(many) => many.iter().any(|a| a == client_id),
        _ => false,
    };
    // A minute of slack for a clock that is slightly off.
    let current = claims["exp"].as_i64()? + 60 > now;
    if !(audience && current && claims["iss"] == issuer && claims["nonce"] == nonce) {
        return None;
    }
    Some(Identity {
        subject: claims["sub"].as_str()?.to_string(),
        email: claims["email"].as_str().unwrap_or("").to_string(),
    })
}

fn authorize_url(
    issuer: &str,
    host_id: &str,
    known: &Registration,
    redirect: &str,
    state: &str,
    nonce: &str,
    challenge: &str,
) -> Result<url::Url, SiftError> {
    let mut query: Vec<(&str, &str)> = if known.client_id.is_empty() {
        vec![("client_id", FIRST_TIME), ("agent_name_hint", "Sift")]
    } else {
        vec![("client_id", &known.client_id)]
    };
    if !known.client_id.is_empty() && !known.email.is_empty() {
        query.push(("login_hint", &known.email));
    }
    if known.needs_consent {
        query.push(("prompt", "consent"));
    }
    query.extend([
        ("ext_agent_host_id", host_id),
        ("response_type", "code"),
        ("redirect_uri", redirect),
        ("scope", SCOPES),
        ("resource", RESOURCE),
        ("state", state),
        ("nonce", nonce),
        ("code_challenge_method", "S256"),
        ("code_challenge", challenge),
    ]);
    url::Url::parse_with_params(&format!("{issuer}/api/accounts/authorize"), query)
        .map_err(|e| SiftError::Oauth(e.to_string()))
}

struct Callback {
    code: String,
    client_id: Option<String>,
}

/// Serve the one page the browser returns to. Requests without the right
/// `state` are somebody else's and change nothing.
async fn wait_for_callback(listener: &TcpListener, state: &str) -> Result<Callback, SiftError> {
    loop {
        let (mut stream, _) = listener.accept().await?;
        let mut buffer = vec![0u8; 16 * 1024];
        let read = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buffer)).await;
        let Ok(Ok(length)) = read else { continue };
        let request = String::from_utf8_lossy(&buffer[..length]);
        let path = request.split_whitespace().nth(1).unwrap_or("/");
        let query: HashMap<String, String> = path
            .strip_prefix("/auth/callback?")
            .map(|q| {
                url::form_urlencoded::parse(q.as_bytes())
                    .into_owned()
                    .collect()
            })
            .unwrap_or_default();
        if query.get("state").map(String::as_str) != Some(state) {
            respond(&mut stream, "404 Not Found", "").await;
            continue;
        }
        if let Some(code) = query.get("code") {
            let page = include_str!("../../../assets/oauth-done.html");
            respond(&mut stream, "200 OK", page).await;
            return Ok(Callback {
                code: code.clone(),
                client_id: query.get("client_id").cloned(),
            });
        }
        let page = "<!doctype html><title>Sift</title><p>Not connected. You can close this tab.";
        respond(&mut stream, "200 OK", page).await;
        return Err(failed("ChatGPT wasn’t connected.", false));
    }
}

async fn respond(stream: &mut tokio::net::TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

fn http() -> Result<reqwest::Client, SiftError> {
    crate::http_client()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(offline)
}

fn random_text() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

fn random_uuid() -> uuid::Uuid {
    uuid::Builder::from_random_bytes(rand::random()).into_uuid()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn known(client_id: &str) -> Registration {
        Registration {
            client_id: client_id.into(),
            subject: "user-1".into(),
            email: "ana@example.com".into(),
            needs_consent: false,
        }
    }

    fn query(registration: &Registration) -> HashMap<String, String> {
        let back = "http://127.0.0.1:5/auth/callback";
        authorize_url(ISSUER, "urn:uuid:1", registration, back, "s", "n", "c")
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect()
    }

    #[test]
    fn only_a_first_sign_in_registers_sift() {
        let first = query(&known(""));
        assert_eq!(first["client_id"], FIRST_TIME);
        assert_eq!(first["agent_name_hint"], "Sift");
        assert!(!first.contains_key("login_hint"));
        let again = query(&known("oaiapp_1"));
        assert_eq!(again["client_id"], "oaiapp_1");
        assert_eq!(again["login_hint"], "ana@example.com");
        assert!(!again.contains_key("agent_name_hint"));
        assert_eq!(again["redirect_uri"], "http://127.0.0.1:5/auth/callback");
        assert!(!again.contains_key("prompt"));
        let declined = Registration {
            needs_consent: true,
            ..known("oaiapp_1")
        };
        assert_eq!(query(&declined)["prompt"], "consent");
    }

    #[test]
    fn an_unsigned_or_forged_identity_is_refused() {
        let part = |v: Value| URL_SAFE_NO_PAD.encode(v.to_string());
        let claims =
            json!({ "iss": ISSUER, "aud": "c", "nonce": "n", "exp": 9_999_999_999i64, "sub": "u" });
        let keys = json!({ "keys": [{ "kid": "k", "kty": "RSA", "n": "AQAB", "e": "AQAB" }] });
        for alg in ["none", "HS256", "RS256"] {
            let head = part(json!({ "alg": alg, "kid": "k" }));
            let token = format!("{head}.{}.c2ln", part(claims.clone()));
            assert!(
                check_identity(&token, &keys, ISSUER, "c", "n", 0).is_none(),
                "{alg}"
            );
        }
    }

    #[tokio::test]
    async fn the_callback_ignores_strangers_and_returns_the_code() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/auth/callback", listener.local_addr().unwrap());
        let visit = tokio::spawn(async move {
            let get = |query: &str| http().unwrap().get(format!("{base}?{query}")).send();
            assert_eq!(get("code=x&state=wrong").await.unwrap().status(), 404);
            get("code=good&state=right&client_id=oaiapp_1")
                .await
                .unwrap()
                .status()
        });
        let callback = wait_for_callback(&listener, "right").await.unwrap();
        assert_eq!(callback.code, "good");
        assert_eq!(callback.client_id.as_deref(), Some("oaiapp_1"));
        assert_eq!(visit.await.unwrap(), 200);
    }

    /// One test for the whole session, because the keychain entry is shared.
    #[tokio::test]
    async fn refresh_tokens_rotate_and_only_a_refusal_signs_out() {
        use wiremock::matchers::{body_string_contains, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        let answer = |access: &str, refresh: &str| {
            // Already due for renewal, so every call refreshes.
            ResponseTemplate::new(200).set_body_json(json!({
                "access_token": access, "refresh_token": refresh, "expires_in": 60
            }))
        };
        for (sent, reply) in [
            ("refresh_token=r1", answer("a1", "r2")),
            ("refresh_token=r2", answer("a2", "r3")),
            ("refresh_token=r3", ResponseTemplate::new(503)),
            // A proxy's or bot check's own page says nothing about the token.
            ("refresh_token=r3", ResponseTemplate::new(403)),
        ] {
            Mock::given(method("POST"))
                .and(path("/api/accounts/oauth/token"))
                .and(body_string_contains(sent))
                .respond_with(reply)
                .up_to_n_times(1)
                .mount(&server)
                .await;
        }
        Mock::given(method("POST"))
            .respond_with(
                ResponseTemplate::new(400).set_body_json(json!({ "error": "invalid_grant" })),
            )
            .mount(&server)
            .await;
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let mut all = Registrations::default();
        all.remember(known("oaiapp_2"));
        all.remember(known("oaiapp_1"));
        all.save(&db).await.unwrap();
        crate::secrets::store(SECRET, "r1").unwrap();
        let session = Session::at(&server.uri());

        let (one, two) = tokio::join!(session.access_token(&db), session.access_token(&db));
        assert_eq!((one.unwrap(), two.unwrap()), ("a1".into(), "a2".into()));
        for _ in 0..2 {
            let outage = session.access_token(&db).await.unwrap_err();
            assert!(outage.is_retryable(), "an outage keeps the sign-in");
        }
        assert_eq!(crate::secrets::load(SECRET).unwrap().as_deref(), Some("r3"));
        let refused = session.access_token(&db).await.unwrap_err();
        assert!(!refused.is_retryable());
        assert_eq!(crate::secrets::load(SECRET).unwrap(), None);
        let kept = Registrations::load(&db).await.unwrap();
        assert_eq!(kept.known.len(), 2, "both kept for the next sign-in");
        assert_eq!(kept.current().unwrap().client_id, "oaiapp_1");
    }

    #[tokio::test]
    async fn a_first_id_survives_a_sign_in_that_fails_later() {
        let mut all = Registrations::default();
        let pending = Registration {
            client_id: "oaiapp_9".into(),
            ..Default::default()
        };
        all.remember(known("oaiapp_1"));
        all.remember(pending.clone());
        assert_eq!(all.current(), Some(&pending));
        assert_eq!(
            all.emails(),
            ["ana@example.com"],
            "unfinished ones are not offered"
        );
    }
}
