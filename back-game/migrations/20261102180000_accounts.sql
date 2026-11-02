CREATE TABLE users (
    id            uuid        PRIMARY KEY DEFAULT uuidv7(),
    email         text        NOT NULL,
    display_name  text        NOT NULL,
    password_hash text        NOT NULL,
    role          text        NOT NULL DEFAULT 'player',
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT uq_users_email UNIQUE (email),
    CONSTRAINT ck_users_email CHECK (email = lower(btrim(email)) AND length(email) BETWEEN 3 AND 254),
    CONSTRAINT ck_users_display_name CHECK (display_name = btrim(display_name) AND char_length(display_name) BETWEEN 2 AND 30),
    CONSTRAINT ck_users_role CHECK (role IN ('player', 'admin'))
);

CREATE TABLE invites (
    id         uuid        PRIMARY KEY DEFAULT uuidv7(),
    token_hash bytea       NOT NULL,
    role       text        NOT NULL DEFAULT 'player',
    created_by uuid,
    used_by    uuid,
    expires_at timestamptz NOT NULL,
    used_at    timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT uq_invites_token_hash UNIQUE (token_hash),
    CONSTRAINT fk_invites_created_by FOREIGN KEY (created_by) REFERENCES users (id),
    CONSTRAINT fk_invites_used_by FOREIGN KEY (used_by) REFERENCES users (id),
    CONSTRAINT ck_invites_token_hash CHECK (octet_length(token_hash) = 32),
    CONSTRAINT ck_invites_role CHECK (role IN ('player', 'admin')),
    CONSTRAINT ck_invites_usage CHECK ((used_at IS NULL) = (used_by IS NULL))
);

CREATE INDEX idx_invites_created_by ON invites (created_by);
CREATE INDEX idx_invites_used_by ON invites (used_by);

CREATE TABLE sessions (
    id           uuid        PRIMARY KEY DEFAULT uuidv7(),
    token_hash   bytea       NOT NULL,
    user_id      uuid        NOT NULL,
    expires_at   timestamptz NOT NULL,
    last_seen_at timestamptz NOT NULL DEFAULT now(),
    created_at   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT uq_sessions_token_hash UNIQUE (token_hash),
    CONSTRAINT fk_sessions_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT ck_sessions_token_hash CHECK (octet_length(token_hash) = 32)
);

CREATE INDEX idx_sessions_user_id ON sessions (user_id);
