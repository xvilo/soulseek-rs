-- One row per start of seekd. `last_seen` moves every 30 seconds, so after a
-- crash it still says roughly when seekd went away.
CREATE TABLE uptime (
    id BIGSERIAL PRIMARY KEY,
    started_at TIMESTAMPTZ NOT NULL,
    last_seen TIMESTAMPTZ NOT NULL,
    stopped_at TIMESTAMPTZ
);

-- The times seekd was logged in to the Soulseek server. The time between two
-- of them is when chat may be missing.
CREATE TABLE server_links (
    id BIGSERIAL PRIMARY KEY,
    run_id BIGINT NOT NULL REFERENCES uptime (id) ON DELETE CASCADE,
    connected_at TIMESTAMPTZ NOT NULL,
    last_seen TIMESTAMPTZ NOT NULL,
    disconnected_at TIMESTAMPTZ
);

CREATE INDEX server_links_by_time ON server_links (connected_at);

CREATE TABLE chat_messages (
    id BIGSERIAL PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('room', 'private')),
    -- The room, or the other user of a private chat.
    target TEXT NOT NULL,
    username TEXT NOT NULL,
    text TEXT NOT NULL,
    time TIMESTAMPTZ NOT NULL,
    incoming BOOLEAN NOT NULL
);

CREATE INDEX chat_messages_by_conversation ON chat_messages (kind, target, time DESC, id DESC);

CREATE TABLE joined_rooms (
    name TEXT PRIMARY KEY,
    joined_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- The Soulseek login, encrypted with a key derived from the secret key.
CREATE TABLE account (
    id SMALLINT PRIMARY KEY CHECK (id = 1),
    nonce BYTEA NOT NULL,
    ciphertext BYTEA NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
