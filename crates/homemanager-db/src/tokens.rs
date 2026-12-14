//! `Authorization: Bearer kt_…` tokens for kronos-auth, backed by the [`StateStore`].

use std::sync::Arc;

use async_trait::async_trait;
use kronos_auth::{ApiTokenIdentity, ApiTokenVerifier, hash_api_token};

use crate::StateStore;

/// Verifies API tokens against `api_tokens` (memory or PostgreSQL).
pub struct StoreTokenVerifier(pub Arc<dyn StateStore>);

#[async_trait]
impl ApiTokenVerifier for StoreTokenVerifier {
    async fn verify(&self, token: &str) -> anyhow::Result<Option<ApiTokenIdentity>> {
        Ok(self
            .0
            .verify_api_token_hash(&hash_api_token(token))
            .await?
            .map(|t| ApiTokenIdentity {
                subject: t.subject,
                username: t.username,
                display_name: t.display_name,
                groups: t.groups,
                scopes: t.scopes,
            }))
    }
}
