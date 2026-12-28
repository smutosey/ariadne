//! Authorization Code + PKCE for the bundled loopback Keycloak realm.
use super::*;
use axum::extract::Query;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header, jwk::JwkSet};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const ISSUER: &str = "http://localhost:8180/realms/ariadne";
const BACK: &str = "http://keycloak:8080/realms/ariadne/protocol/openid-connect";
const CLIENT: &str = "ariadne";
const CALLBACK: &str = "http://127.0.0.1:8787/api/oidc/callback";
const FLOW: Duration = Duration::from_secs(300);
const DENIED: &str = "denied";

struct Attempt {
    browser: String,
    nonce: String,
    verifier: String,
    created: Instant,
}

pub(super) struct Provider {
    http: reqwest::Client,
    attempts: Mutex<HashMap<String, Attempt>>,
}

impl Provider {
    pub(super) fn configured() -> Result<Option<Self>, String> {
        match std::env::var("ARIADNE_OIDC") {
            Err(std::env::VarError::NotPresent) => return Ok(None),
            Ok(name) if name == "keycloak" => (),
            _ => return Err("Unsupported OIDC configuration".into()),
        }
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| "OIDC client unavailable")?;
        Ok(Some(Self {
            http,
            attempts: Mutex::default(),
        }))
    }

    fn consume(&self, state: &str, browser: &str) -> Result<Attempt, Error> {
        let mut pending = self.attempts.lock().map_err(|_| DENIED)?;
        if !pending
            .get(state)
            .is_some_and(|a| a.browser == browser && a.created.elapsed() < FLOW)
        {
            return Err(DENIED.into());
        }
        pending.remove(state).ok_or_else(|| DENIED.into())
    }

    async fn exchange(&self, attempt: Attempt, code: &str) -> Result<Claims, Error> {
        #[derive(Deserialize)]
        struct Tokens {
            id_token: String,
        }
        let tokens: Tokens = self
            .http
            .post(format!("{BACK}/token"))
            .form(&[
                ("grant_type", "authorization_code"),
                ("client_id", CLIENT),
                ("redirect_uri", CALLBACK),
                ("code", code),
                ("code_verifier", &attempt.verifier),
            ])
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|_| DENIED)?
            .json()
            .await
            .map_err(|_| DENIED)?;
        let header = decode_header(&tokens.id_token).map_err(|_| DENIED)?;
        let keys: JwkSet = self
            .http
            .get(format!("{BACK}/certs"))
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|_| DENIED)?
            .json()
            .await
            .map_err(|_| DENIED)?;
        let key = keys.find(&header.kid.ok_or(DENIED)?).ok_or(DENIED)?;
        let key = DecodingKey::from_jwk(key).map_err(|_| DENIED)?;
        let mut checks = Validation::new(Algorithm::RS256);
        checks.set_issuer(&[ISSUER]);
        checks.set_audience(&[CLIENT]);
        checks.set_required_spec_claims(&["iss", "aud", "sub", "exp"]);
        checks.validate_nbf = true;
        checks.leeway = 0;
        let claims = decode::<Claims>(&tokens.id_token, &key, &checks)
            .map_err(|_| DENIED)?
            .claims;
        if claims.nonce != attempt.nonce || claims.azp != CLIENT || claims.sub.is_empty() {
            return Err(DENIED.into());
        }
        Ok(claims)
    }
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    azp: String,
    nonce: String,
    exp: u64,
    preferred_username: String,
    #[serde(default)]
    ariadne_groups: Vec<String>,
}

async fn enabled(State(app): State<Shared>) -> Json<Value> {
    Json(json!({"enabled": app.oidc.is_some()}))
}

async fn start(State(app): State<Shared>, headers: HeaderMap) -> Result<Response, Error> {
    request(&headers)?;
    let provider = app.oidc.as_ref().ok_or("not found")?;
    let state = random_id();
    let attempt = Attempt {
        browser: random_id(),
        nonce: random_id(),
        verifier: random_id(),
        created: Instant::now(),
    };
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(attempt.verifier.as_bytes()));
    let mut url = reqwest::Url::parse(&format!("{ISSUER}/protocol/openid-connect/auth"))
        .map_err(|_| DENIED)?;
    url.query_pairs_mut().extend_pairs([
        ("client_id", CLIENT),
        ("response_type", "code"),
        ("scope", "openid profile"),
        ("redirect_uri", CALLBACK),
        ("state", &state),
        ("nonce", &attempt.nonce),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("prompt", "login"),
    ]);
    let cookie = format!(
        "ariadne_flow={}; HttpOnly; SameSite=Lax; Path=/api/oidc/callback; Max-Age=300",
        attempt.browser
    );
    let mut pending = provider.attempts.lock().map_err(|_| DENIED)?;
    pending.retain(|_, a| a.created.elapsed() < FLOW);
    if pending.len() >= 128 {
        return Err("too many attempts".into());
    }
    pending.insert(state, attempt);
    Ok((
        [
            (header::SET_COOKIE, cookie),
            (header::CACHE_CONTROL, "no-store".into()),
        ],
        Json(json!({"url":url.as_str()})),
    )
        .into_response())
}

#[derive(Deserialize)]
struct Callback {
    state: String,
    code: Option<String>,
    iss: Option<String>,
}

async fn finish(app: &App, headers: &HeaderMap, input: Callback) -> Result<String, Error> {
    let provider = app.oidc.as_ref().ok_or(DENIED)?;
    let browser = headers
        .get(header::COOKIE)
        .and_then(|h| h.to_str().ok())
        .and_then(|c| {
            c.split(';')
                .find_map(|s| s.trim().strip_prefix("ariadne_flow="))
        })
        .ok_or(DENIED)?;
    let attempt = provider.consume(&input.state, browser)?;
    if input.iss.as_deref() != Some(ISSUER) {
        return Err(DENIED.into());
    }
    let claims = provider
        .exchange(attempt, &input.code.ok_or(DENIED)?)
        .await?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| DENIED)?
        .as_secs();
    let seconds = claims.exp.saturating_sub(now).min(900);
    if seconds == 0 {
        return Err(DENIED.into());
    }
    let token = app
        .auth
        .federated(
            &claims.sub,
            claims.preferred_username,
            &claims.ariadne_groups,
            Duration::from_secs(seconds),
        )
        .await?;
    app.auth.logout(headers);
    Ok(format!(
        "ariadne={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={seconds}"
    ))
}

async fn callback(
    State(app): State<Shared>,
    headers: HeaderMap,
    Query(input): Query<Callback>,
) -> Response {
    let result = finish(&app, &headers, input).await;
    let mut response = if let Ok(cookie) = result {
        ([(header::SET_COOKIE, cookie)], Redirect::to("/workspace")).into_response()
    } else {
        Redirect::to("/workspace?oidc=denied").into_response()
    };
    let headers = response.headers_mut();
    headers.append(
        header::SET_COOKIE,
        axum::http::HeaderValue::from_static(
            "ariadne_flow=; HttpOnly; SameSite=Lax; Path=/api/oidc/callback; Max-Age=0",
        ),
    );
    headers.insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        axum::http::HeaderValue::from_static("no-referrer"),
    );
    response
}

pub(super) fn router() -> Router<Shared> {
    Router::new()
        .route("/api/oidc", get(enabled))
        .route("/api/oidc/start", post(start))
        .route("/api/oidc/callback", get(callback))
}

#[test]
fn state_is_short_lived_bound_to_browser_and_single_use() {
    let provider = Provider {
        http: reqwest::Client::new(),
        attempts: Mutex::default(),
    };
    for (state, age) in [("active", Duration::ZERO), ("expired", FLOW)] {
        provider.attempts.lock().unwrap().insert(
            state.into(),
            Attempt {
                browser: "one".into(),
                nonce: random_id(),
                verifier: random_id(),
                created: Instant::now() - age,
            },
        );
    }
    assert!(provider.consume("active", "two").is_err());
    assert!(provider.consume("expired", "one").is_err());
    assert!(provider.consume("active", "one").is_ok());
    assert!(provider.consume("active", "one").is_err());
}
