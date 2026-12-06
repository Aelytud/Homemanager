-- Sign-in moved to kronos-auth (Authentik OIDC, forward auth, auth.local.users): the users
-- table is gone and API tokens belong to the principal's subject. Tokens of the old format
-- cannot be verified anymore and are dropped; users create new ones under Settings.

DROP TABLE IF EXISTS api_tokens;
DROP TABLE IF EXISTS users;

CREATE TABLE api_tokens (
  id UUID PRIMARY KEY,
  subject TEXT NOT NULL,
  username TEXT NOT NULL,
  display_name TEXT,
  groups TEXT[] NOT NULL DEFAULT '{}',
  name TEXT NOT NULL,
  token_prefix TEXT NOT NULL,
  token_hash TEXT NOT NULL UNIQUE,
  last_used_at TIMESTAMPTZ,
  created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_api_tokens_subject ON api_tokens (subject);
