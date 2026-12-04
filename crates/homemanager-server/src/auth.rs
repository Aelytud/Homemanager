use std::net::{IpAddr, SocketAddr};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::Argon2;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use axum::http::{HeaderMap, header};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{Duration, Utc};
use ipnet::IpNet;
use jsonwebtoken::{DecodingKey, EncodingKey, Header, Validation, decode, encode};
use rand::RngCore;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use homemanager_core::config::{AuthConfig, AuthMode, TrustedProxyConfig};
use homemanager_core::model::UserRecord;
use homemanager_db::StateStore;

use crate::error::ApiError;
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub username: String,
    pub role: String,
    pub exp: usize,
}

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub user: UserRecord,
}

impl AuthUser {
    pub fn require_admin(&self) -> Result<(), ApiError> {
        if self.user.role.eq_ignore_ascii_case("admin") {
            Ok(())
        } else {
            Err(ApiError::forbidden("administrator role required"))
        }
    }
}

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow::anyhow!("password hash failed: {e}"))?
        .to_string();
    Ok(hash)
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub fn hash_token_sha256(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn generate_api_token() -> (String, String, String) {
    let mut bytes = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut bytes);
    let raw = format!("hlc_{}", hex::encode(bytes));
    let prefix = raw.chars().take(12).collect::<String>();
    let hash = hash_token_sha256(&raw);
    (raw, prefix, hash)
}

pub fn resolve_jwt_secret(cfg: &AuthConfig) -> String {
    std::env::var("HOMEMANAGER_JWT_SECRET")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| cfg.jwt_secret.clone())
}

pub fn issue_jwt(user: &UserRecord, cfg: &AuthConfig) -> anyhow::Result<String> {
    let ttl_hours = cfg.session_ttl_hours.max(1);
    let exp = (Utc::now() + Duration::hours(ttl_hours)).timestamp() as usize;
    let claims = Claims {
        sub: user.id.to_string(),
        username: user.username.clone(),
        role: user.role.clone(),
        exp,
    };
    let secret = resolve_jwt_secret(cfg);
    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )?;
    Ok(token)
}

pub fn verify_jwt(token: &str, cfg: &AuthConfig) -> Option<Claims> {
    let secret = resolve_jwt_secret(cfg);
    decode::<Claims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &Validation::default(),
    )
    .ok()
    .map(|d| d.claims)
}

pub fn session_cookie_header(token: &str, cfg: &AuthConfig) -> String {
    let max_age = (cfg.session_ttl_hours.max(1) * 3600).max(60);
    let secure = if cfg.cookie_secure { "; Secure" } else { "" };
    format!(
        "homemanager_session={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}"
    )
}

pub fn clear_session_cookie_header(cfg: &AuthConfig) -> String {
    let secure = if cfg.cookie_secure { "; Secure" } else { "" };
    format!("homemanager_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}")
}

pub fn seal_json<T: Serialize>(key: &[u8; 32], value: &T) -> anyhow::Result<String> {
    let cipher =
        Aes256Gcm::new_from_slice(key).map_err(|e| anyhow::anyhow!("cipher init error: {e}"))?;
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from(nonce_bytes);
    let plaintext = serde_json::to_vec(value)?;
    let ciphertext = cipher
        .encrypt(&nonce, plaintext.as_ref())
        .map_err(|e| anyhow::anyhow!("encrypt failed: {e}"))?;
    let mut combined = Vec::with_capacity(12 + ciphertext.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ciphertext);
    Ok(URL_SAFE_NO_PAD.encode(combined))
}

pub fn open_json<T: DeserializeOwned>(key: &[u8; 32], token: &str) -> Option<T> {
    let raw = URL_SAFE_NO_PAD.decode(token).ok()?;
    if raw.len() <= 12 {
        return None;
    }
    let (nonce_bytes, ciphertext) = raw.split_at(12);
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    let nonce_arr: [u8; 12] = nonce_bytes.try_into().ok()?;
    let nonce = Nonce::from(nonce_arr);
    let plaintext = cipher.decrypt(&nonce, ciphertext).ok()?;
    serde_json::from_slice(&plaintext).ok()
}

pub fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let cookie_hdr = headers.get(header::COOKIE)?.to_str().ok()?;
    let prefix = format!("{name}=");
    for part in cookie_hdr.split(';') {
        if let Some(val) = part.trim().strip_prefix(&prefix) {
            return Some(val.to_string());
        }
    }
    None
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

pub fn validate_logout_origin(headers: &HeaderMap) -> Result<(), ApiError> {
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        if host_matches_url(origin, host) {
            return Ok(());
        }
        return Err(ApiError::forbidden("cross-origin logout rejected"));
    }
    if let Some(referer) = headers.get(header::REFERER).and_then(|v| v.to_str().ok()) {
        if host_matches_url(referer, host) {
            return Ok(());
        }
        return Err(ApiError::forbidden("cross-origin logout rejected"));
    }
    Err(ApiError::forbidden(
        "missing Origin or Referer header on logout",
    ))
}

fn host_matches_url(raw_url: &str, expected_host: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(raw_url) else {
        return false;
    };
    let Some(url_host) = parsed.host_str() else {
        return false;
    };
    let expected_host_only = expected_host
        .split(':')
        .next()
        .unwrap_or(expected_host)
        .trim_start_matches('[')
        .trim_end_matches(']');
    if let Some(port) = parsed.port() {
        format!("{url_host}:{port}").eq_ignore_ascii_case(expected_host)
            || url_host.eq_ignore_ascii_case(expected_host_only)
    } else {
        url_host.eq_ignore_ascii_case(expected_host_only)
    }
}

pub fn map_role_from_groups(groups: &[String], admin_groups: &[String]) -> String {
    if groups.iter().any(|g| {
        admin_groups
            .iter()
            .any(|admin| g.trim().eq_ignore_ascii_case(admin.trim()))
    }) {
        "admin".to_string()
    } else {
        "viewer".to_string()
    }
}

pub async fn bootstrap_admin(store: &dyn StateStore, cfg: &AuthConfig) -> anyhow::Result<()> {
    if store.count_users().await? > 0 {
        return Ok(());
    }
    let username = std::env::var("HOMEMANAGER_ADMIN_USER")
        .unwrap_or_else(|_| cfg.bootstrap_admin_username.clone());
    let password = std::env::var("HOMEMANAGER_ADMIN_PASSWORD")
        .unwrap_or_else(|_| cfg.bootstrap_admin_password.clone());
    let hash = hash_password(&password)?;
    let admin = UserRecord {
        id: Uuid::new_v4(),
        username,
        display_name: "Administrator".to_string(),
        email: Some(cfg.bootstrap_admin_email.clone()),
        password_hash: Some(hash),
        role: "admin".to_string(),
        oidc_subject: None,
        created_at: Utc::now(),
    };
    store.upsert_user(&admin).await?;
    Ok(())
}

pub fn extract_token_from_parts(parts: &Parts) -> Option<String> {
    if let Some(auth_hdr) = parts
        .headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        && let Some(tok) = auth_hdr.strip_prefix("Bearer ")
    {
        return Some(tok.trim().to_string());
    }
    extract_cookie(&parts.headers, "homemanager_session")
}

fn verify_peer_in_cidrs(peer: IpAddr, cidrs: &[String]) -> bool {
    cidrs
        .iter()
        .filter_map(|c| c.parse::<IpNet>().ok())
        .any(|net| net.contains(&peer))
}

async fn authenticate_trusted_proxy(
    parts: &Parts,
    state: &AppState,
    cfg: &AuthConfig,
    proxy: &TrustedProxyConfig,
) -> Result<AuthUser, ApiError> {
    let peer = parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip())
        .ok_or_else(|| ApiError::unauthorized("trusted proxy requires peer address"))?;

    if !verify_peer_in_cidrs(peer, &proxy.cidrs) {
        return Err(ApiError::forbidden(
            "proxy peer IP is outside trusted CIDRs",
        ));
    }

    if let Some(expected_secret) = proxy.shared_secret.as_deref().filter(|s| !s.is_empty()) {
        let provided = parts
            .headers
            .get(proxy.shared_secret_header.as_str())
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| ApiError::unauthorized("missing proxy shared secret header"))?;
        if !constant_time_eq(provided, expected_secret) {
            return Err(ApiError::forbidden("invalid proxy shared secret"));
        }
    }

    let username = parts
        .headers
        .get(proxy.username_header.as_str())
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::unauthorized("missing trusted proxy identity header"))?
        .to_string();

    let email = parts
        .headers
        .get(proxy.email_header.as_str())
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let display_name = parts
        .headers
        .get(proxy.name_header.as_str())
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&username)
        .to_string();

    let groups: Vec<String> = parts
        .headers
        .get(proxy.groups_header.as_str())
        .and_then(|v| v.to_str().ok())
        .map(|s| {
            s.split([',', '|'])
                .map(|g| g.trim().to_string())
                .filter(|g| !g.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let role = map_role_from_groups(&groups, &cfg.admin_groups);
    let user = match state
        .store
        .get_user_by_username(&username)
        .await
        .map_err(|_| ApiError::internal("user lookup failed"))?
    {
        Some(mut existing) => {
            existing.display_name = display_name;
            existing.email = email.or(existing.email);
            existing.role = role;
            state
                .store
                .upsert_user(&existing)
                .await
                .map_err(|_| ApiError::internal("user update failed"))?;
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
                oidc_subject: None,
                created_at: Utc::now(),
            };
            state
                .store
                .upsert_user(&created)
                .await
                .map_err(|_| ApiError::internal("user provisioning failed"))?;
            created
        }
    };

    Ok(AuthUser { user })
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let cfg = state.config.snapshot().await.main.auth;

        if let Some(token) = extract_token_from_parts(parts) {
            if token.starts_with("hlc_") {
                let hash = hash_token_sha256(&token);
                let user = state
                    .store
                    .verify_api_token_hash(&hash)
                    .await
                    .map_err(|_| ApiError::internal("token lookup failed"))?
                    .ok_or_else(|| ApiError::unauthorized("invalid API token"))?;
                return Ok(AuthUser { user });
            }

            let claims = verify_jwt(&token, &cfg)
                .ok_or_else(|| ApiError::unauthorized("invalid or expired session"))?;
            let user = state
                .store
                .get_user_by_username(&claims.username)
                .await
                .map_err(|_| ApiError::internal("user lookup failed"))?
                .ok_or_else(|| ApiError::unauthorized("user no longer exists"))?;

            return Ok(AuthUser { user });
        }

        if cfg.mode == AuthMode::TrustedProxy || cfg.trusted_proxy.enabled {
            return authenticate_trusted_proxy(parts, state, &cfg, &cfg.trusted_proxy).await;
        }

        if cfg.mode == AuthMode::Dev {
            let username = std::env::var("HOMEMANAGER_ADMIN_USER")
                .unwrap_or_else(|_| cfg.bootstrap_admin_username.clone());
            if let Some(user) = state
                .store
                .get_user_by_username(&username)
                .await
                .map_err(|_| ApiError::internal("dev user lookup failed"))?
            {
                return Ok(AuthUser { user });
            }
        }

        Err(ApiError::unauthorized("authentication required"))
    }
}
