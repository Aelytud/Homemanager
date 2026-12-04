use std::net::SocketAddr;

use axum::Json;
use axum::extract::{ConnectInfo, Extension, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Redirect};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::Utc;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use homemanager_core::config::AuthMode;
use homemanager_core::model::UserRecord;

use crate::auth::{
    AuthUser, clear_session_cookie_header, constant_time_eq, extract_cookie, generate_api_token,
    issue_jwt, map_role_from_groups, open_json, seal_json, session_cookie_header,
    validate_logout_origin, verify_password,
};
use crate::error::ApiError;
use crate::state::AppState;

const OIDC_TX_COOKIE: &str = "homemanager_oidc_tx";

#[derive(Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct CreateTokenRequest {
    pub name: String,
}

#[derive(Deserialize)]
pub struct OidcCallbackQuery {
    pub code: String,
    pub state: String,
}

#[derive(Serialize, Deserialize)]
struct OidcTx {
    state: String,
    nonce: String,
    pkce_verifier: String,
    exp: i64,
}

fn random_url_token(bytes_len: usize) -> String {
    let mut buf = vec![0u8; bytes_len];
    rand::thread_rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

fn pkce_challenge_s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

pub async fn login(
    State(state): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    Json(req): Json<LoginRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let ip_key = peer
        .map(|Extension(ConnectInfo(addr))| addr.ip().to_string())
        .unwrap_or_else(|| "direct".to_string());
    let rate_key = format!("{ip_key}:{}", req.username.trim().to_ascii_lowercase());
    if !state.check_login_rate_limit(&rate_key).await {
        return Err(ApiError::too_many_requests(
            "Too many login attempts. Please wait a minute.",
        ));
    }

    let user = state
        .store
        .get_user_by_username(&req.username)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::unauthorized("Wrong username or password. Try again."))?;

    let valid = user
        .password_hash
        .as_deref()
        .is_some_and(|h| verify_password(&req.password, h));
    if !valid {
        return Err(ApiError::unauthorized(
            "Wrong username or password. Try again.",
        ));
    }

    let cfg = state.config.snapshot().await.main.auth;
    let token = issue_jwt(&user, &cfg).map_err(|e| ApiError::internal(e.to_string()))?;

    let mut headers = HeaderMap::new();
    let cookie = session_cookie_header(&token, &cfg);
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        headers.insert(header::SET_COOKIE, val);
    }

    Ok((
        headers,
        Json(json!({
            "token": token,
            "user": {
                "id": user.id,
                "username": user.username,
                "display_name": user.display_name,
                "email": user.email,
                "role": user.role
            }
        })),
    ))
}

pub async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    validate_logout_origin(&headers)?;
    let cfg = state.config.snapshot().await.main.auth;
    let mut resp_headers = HeaderMap::new();
    let clear = clear_session_cookie_header(&cfg);
    if let Ok(val) = HeaderValue::from_str(&clear) {
        resp_headers.insert(header::SET_COOKIE, val);
    }
    Ok((resp_headers, Json(json!({ "ok": true }))))
}

pub async fn me(auth: AuthUser) -> Json<Value> {
    Json(json!({
        "user": {
            "id": auth.user.id,
            "username": auth.user.username,
            "display_name": auth.user.display_name,
            "email": auth.user.email,
            "role": auth.user.role
        }
    }))
}

pub async fn list_tokens(
    auth: AuthUser,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let tokens = state
        .store
        .list_api_tokens(auth.user.id)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(json!({ "tokens": tokens })))
}

pub async fn create_token(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<CreateTokenRequest>,
) -> Result<Json<Value>, ApiError> {
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("token name is required"));
    }
    let (raw, prefix, hash) = generate_api_token();
    let rec = homemanager_core::model::ApiTokenRecord {
        id: Uuid::new_v4(),
        user_id: auth.user.id,
        name: req.name.trim().to_string(),
        token_prefix: prefix,
        last_used_at: None,
        created_at: Utc::now(),
    };
    state
        .store
        .create_api_token(&rec, &hash)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(json!({
        "token": raw,
        "record": rec
    })))
}

pub async fn delete_token(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let deleted = state
        .store
        .revoke_api_token(id, auth.user.id)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(json!({ "deleted": deleted })))
}

pub async fn oidc_config(State(state): State<AppState>) -> Json<Value> {
    let auth = state.config.snapshot().await.main.auth;
    Json(json!({
        "mode": auth.mode,
        "allow_dev_hints": auth.mode == AuthMode::Dev,
        "enabled": auth.oidc.enabled,
        "provider_name": auth.oidc.provider_name,
        "issuer_url": auth.oidc.issuer_url,
        "redirect_uri": auth.oidc.redirect_uri
    }))
}

pub async fn oidc_login(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    let auth_cfg = state.config.snapshot().await.main.auth;
    let oidc = &auth_cfg.oidc;
    if !oidc.enabled {
        return Err(ApiError::bad_request(
            "OIDC is disabled in config/homemanager.yaml",
        ));
    }
    let disc_url = format!(
        "{}/.well-known/openid-configuration",
        oidc.issuer_url.trim_end_matches('/')
    );
    let disc: Value = state
        .http_client
        .get(&disc_url)
        .send()
        .await
        .map_err(|e| ApiError::bad_gateway(e.to_string()))?
        .json()
        .await
        .map_err(|e| ApiError::bad_gateway(e.to_string()))?;

    let auth_ep = disc
        .get("authorization_endpoint")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ApiError::bad_gateway("missing authorization_endpoint"))?;

    let state_tok = random_url_token(24);
    let nonce = random_url_token(24);
    let pkce_verifier = random_url_token(32);
    let pkce_challenge = pkce_challenge_s256(&pkce_verifier);

    let tx = OidcTx {
        state: state_tok.clone(),
        nonce: nonce.clone(),
        pkce_verifier,
        exp: (Utc::now() + chrono::Duration::minutes(5)).timestamp(),
    };
    let sealed =
        seal_json(&state.cookie_key, &tx).map_err(|e| ApiError::internal(e.to_string()))?;

    let mut auth_url = reqwest::Url::parse(auth_ep)
        .map_err(|e| ApiError::bad_gateway(format!("invalid authorization_endpoint: {e}")))?;
    auth_url
        .query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &oidc.client_id)
        .append_pair("redirect_uri", &oidc.redirect_uri)
        .append_pair("scope", "openid profile email groups")
        .append_pair("state", &state_tok)
        .append_pair("nonce", &nonce)
        .append_pair("code_challenge", &pkce_challenge)
        .append_pair("code_challenge_method", "S256");

    let secure = if auth_cfg.cookie_secure {
        "; Secure"
    } else {
        ""
    };
    let cookie =
        format!("{OIDC_TX_COOKIE}={sealed}; Path=/; HttpOnly; SameSite=Lax; Max-Age=300{secure}");
    let mut headers = HeaderMap::new();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        headers.insert(header::SET_COOKIE, val);
    }

    Ok((headers, Redirect::temporary(auth_url.as_str())))
}

pub async fn oidc_callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<OidcCallbackQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let auth_cfg = state.config.snapshot().await.main.auth;
    let oidc = &auth_cfg.oidc;
    if !oidc.enabled {
        return Err(ApiError::bad_request("OIDC is disabled"));
    }

    let sealed_tx = extract_cookie(&headers, OIDC_TX_COOKIE)
        .ok_or_else(|| ApiError::unauthorized("missing OIDC state cookie"))?;
    let tx: OidcTx = open_json(&state.cookie_key, &sealed_tx)
        .ok_or_else(|| ApiError::unauthorized("invalid OIDC state cookie"))?;
    if Utc::now().timestamp() > tx.exp {
        return Err(ApiError::unauthorized("OIDC login session expired"));
    }
    if !constant_time_eq(&tx.state, &q.state) {
        return Err(ApiError::unauthorized("OIDC state mismatch"));
    }

    let disc_url = format!(
        "{}/.well-known/openid-configuration",
        oidc.issuer_url.trim_end_matches('/')
    );
    let disc: Value = state
        .http_client
        .get(&disc_url)
        .send()
        .await
        .map_err(|e| ApiError::bad_gateway(e.to_string()))?
        .json()
        .await
        .map_err(|e| ApiError::bad_gateway(e.to_string()))?;

    let token_ep = disc
        .get("token_endpoint")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ApiError::bad_gateway("missing token_endpoint"))?;
    let userinfo_ep = disc
        .get("userinfo_endpoint")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ApiError::bad_gateway("missing userinfo_endpoint"))?;

    let tok_res: Value = state
        .http_client
        .post(token_ep)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", q.code.as_str()),
            ("redirect_uri", oidc.redirect_uri.as_str()),
            ("client_id", oidc.client_id.as_str()),
            ("client_secret", oidc.client_secret.as_str()),
            ("code_verifier", tx.pkce_verifier.as_str()),
        ])
        .send()
        .await
        .map_err(|e| ApiError::bad_gateway(e.to_string()))?
        .json()
        .await
        .map_err(|e| ApiError::bad_gateway(e.to_string()))?;

    let access_token = tok_res
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ApiError::unauthorized("OIDC token exchange failed"))?;

    let profile: Value = state
        .http_client
        .get(userinfo_ep)
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| ApiError::bad_gateway(e.to_string()))?
        .json()
        .await
        .map_err(|e| ApiError::bad_gateway(e.to_string()))?;

    let sub = profile
        .get("sub")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ApiError::bad_gateway("missing sub claim"))?;
    let username = profile
        .get("preferred_username")
        .and_then(|v| v.as_str())
        .unwrap_or(sub)
        .to_string();
    let display_name = profile
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(&username)
        .to_string();
    let email = profile
        .get("email")
        .and_then(|v| v.as_str())
        .map(String::from);

    let groups: Vec<String> = profile
        .get("groups")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let role = map_role_from_groups(&groups, &auth_cfg.admin_groups);

    let user = match state
        .store
        .get_user_by_oidc_subject(sub)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
    {
        Some(mut existing) => {
            existing.display_name = display_name;
            existing.email = email.or(existing.email);
            existing.role = role;
            state
                .store
                .upsert_user(&existing)
                .await
                .map_err(|e| ApiError::internal(e.to_string()))?;
            existing
        }
        None => {
            let created = UserRecord {
                id: Uuid::new_v4(),
                username,
                display_name,
                email,
                password_hash: None,
                role,
                oidc_subject: Some(sub.to_string()),
                created_at: Utc::now(),
            };
            state
                .store
                .upsert_user(&created)
                .await
                .map_err(|e| ApiError::internal(e.to_string()))?;
            created
        }
    };

    let jwt = issue_jwt(&user, &auth_cfg).map_err(|e| ApiError::internal(e.to_string()))?;

    let mut resp_headers = HeaderMap::new();
    let session_cookie = session_cookie_header(&jwt, &auth_cfg);
    if let Ok(val) = HeaderValue::from_str(&session_cookie) {
        resp_headers.append(header::SET_COOKIE, val);
    }
    let secure = if auth_cfg.cookie_secure {
        "; Secure"
    } else {
        ""
    };
    let clear_tx = format!("{OIDC_TX_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}");
    if let Ok(val) = HeaderValue::from_str(&clear_tx) {
        resp_headers.append(header::SET_COOKIE, val);
    }

    Ok((resp_headers, Redirect::temporary("/")))
}
