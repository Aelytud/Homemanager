//! Personal API tokens (`Authorization: Bearer kt_…`), verified by kronos-auth through
//! [`homemanager_db::StoreTokenVerifier`].

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use chrono::{Duration, Utc};
use kronos_auth::{AuthMethod, Principal, generate_api_token};
use kronos_http::ApiError;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use homemanager_core::model::ApiTokenRecord;
use homemanager_core::rbac::{PERM_TOKENS_MANAGE, catalog};

use crate::state::AppState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTokenBody {
    pub name: String,
    #[serde(default)]
    pub scopes: Option<Vec<String>>,
    #[serde(default)]
    pub expires_in_days: Option<i64>,
}

pub async fn list_tokens(
    user: Principal,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_TOKENS_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let tokens = state
        .store
        .list_api_tokens(&user.subject)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(json!({ "tokens": tokens })))
}

/// Creates a token for the signed-in user; the plaintext is returned exactly once.
pub async fn create_token(
    user: Principal,
    State(state): State<AppState>,
    Json(body): Json<CreateTokenBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    user.require_permission(PERM_TOKENS_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    // A token must not mint further tokens (it would outlive its own revocation).
    if user.method == AuthMethod::ApiToken {
        return Err(ApiError::forbidden("API tokens cannot create tokens"));
    }
    let name = body.name.trim();
    if name.is_empty() || name.len() > 64 {
        return Err(
            ApiError::validation("name must be 1 to 64 characters").field("name", "invalid")
        );
    }

    let expires_at = match body.expires_in_days {
        Some(days) => {
            if !(1..=3650).contains(&days) {
                return Err(
                    ApiError::validation("expiresInDays must be between 1 and 3650")
                        .field("expiresInDays", "out of range"),
                );
            }
            Some(Utc::now() + Duration::days(days))
        }
        None => None,
    };

    let scopes = match body.scopes {
        Some(raw) => {
            let cat = catalog();
            let mut clean = BTreeSet::new();
            for item in raw {
                let key = item.trim();
                if key.is_empty() {
                    continue;
                }
                if !cat.is_valid(key) {
                    return Err(
                        ApiError::validation(format!("unknown permission scope '{key}'"))
                            .field("scopes", "unknown permission"),
                    );
                }
                if !user.is_admin() && !user.has_permission(key) {
                    return Err(ApiError::forbidden(format!(
                        "cannot delegate permission '{key}' that you do not hold"
                    )));
                }
                clean.insert(key.to_string());
            }
            if clean.is_empty() {
                return Err(
                    ApiError::validation("scopes must contain at least one permission")
                        .field("scopes", "empty"),
                );
            }
            Some(clean.into_iter().collect::<Vec<_>>())
        }
        None => None,
    };

    let (token, hash) = generate_api_token();
    let record = ApiTokenRecord {
        id: Uuid::new_v4(),
        subject: user.subject.clone(),
        username: user.username.clone(),
        display_name: user.display_name.clone(),
        groups: user.groups.clone(),
        name: name.to_string(),
        token_prefix: token.chars().take(10).collect(),
        scopes,
        expires_at,
        last_used_at: None,
        created_at: Utc::now(),
    };
    state
        .store
        .create_api_token(&record, &hash)
        .await
        .map_err(ApiError::internal)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "token": token, "record": record })),
    ))
}

pub async fn delete_token(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    user.require_permission(PERM_TOKENS_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let removed = state
        .store
        .revoke_api_token(id, &user.subject)
        .await
        .map_err(ApiError::internal)?;
    if removed {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("token not found"))
    }
}
