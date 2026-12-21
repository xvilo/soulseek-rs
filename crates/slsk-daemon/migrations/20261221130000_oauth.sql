-- Apps that registered themselves for the MCP endpoint (RFC 7591). Anyone
-- can register, so a client means nothing until someone approves it; ones
-- never approved are removed after a day. An approved one stays, so it can
-- ask again after being revoked.
CREATE TABLE oauth_clients (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    redirect_uris TEXT[] NOT NULL,
    approved BOOLEAN NOT NULL DEFAULT false,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- An authorization request waiting on the consent screen.
CREATE TABLE oauth_requests (
    id TEXT PRIMARY KEY,
    client_id TEXT NOT NULL REFERENCES oauth_clients (id) ON DELETE CASCADE,
    redirect_uri TEXT NOT NULL,
    scopes TEXT[] NOT NULL,
    state TEXT,
    code_challenge TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL
);

-- What someone allowed an app, made when the app swaps its code for tokens.
-- Revoking deletes it, and with it every token issued under it.
CREATE TABLE oauth_grants (
    id BIGSERIAL PRIMARY KEY,
    client_id TEXT NOT NULL REFERENCES oauth_clients (id) ON DELETE CASCADE,
    scopes TEXT[] NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at TIMESTAMPTZ
);

-- Codes and tokens are kept as SHA-256 hashes, so the table alone lets no
-- one in.
CREATE TABLE oauth_codes (
    hash BYTEA PRIMARY KEY,
    client_id TEXT NOT NULL REFERENCES oauth_clients (id) ON DELETE CASCADE,
    scopes TEXT[] NOT NULL,
    redirect_uri TEXT NOT NULL,
    code_challenge TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE oauth_tokens (
    hash BYTEA PRIMARY KEY,
    grant_id BIGINT NOT NULL REFERENCES oauth_grants (id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('access', 'refresh')),
    expires_at TIMESTAMPTZ NOT NULL,
    -- Set when a refresh token is swapped for a new one. Using it again
    -- means it leaked, and revokes the grant.
    used_at TIMESTAMPTZ
);

CREATE INDEX oauth_tokens_by_grant ON oauth_tokens (grant_id);
