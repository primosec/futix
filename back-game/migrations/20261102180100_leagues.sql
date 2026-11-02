CREATE TABLE leagues (
    id         uuid        PRIMARY KEY DEFAULT uuidv7(),
    code       text        NOT NULL,
    name       text        NOT NULL,
    mode       text        NOT NULL,
    owner_id   uuid        NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT uq_leagues_code UNIQUE (code),
    CONSTRAINT fk_leagues_owner FOREIGN KEY (owner_id) REFERENCES users (id),
    CONSTRAINT ck_leagues_code CHECK (code ~ '^[A-HJ-NP-Z2-9]{8}$'),
    CONSTRAINT ck_leagues_name CHECK (name = btrim(name) AND char_length(name) BETWEEN 3 AND 40),
    CONSTRAINT ck_leagues_mode CHECK (mode IN ('real', 'base'))
);

CREATE INDEX idx_leagues_owner_id ON leagues (owner_id);

CREATE TABLE league_members (
    league_id uuid        NOT NULL,
    user_id   uuid        NOT NULL,
    joined_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT pk_league_members PRIMARY KEY (league_id, user_id),
    CONSTRAINT fk_league_members_league FOREIGN KEY (league_id) REFERENCES leagues (id) ON DELETE CASCADE,
    CONSTRAINT fk_league_members_user FOREIGN KEY (user_id) REFERENCES users (id)
);

CREATE INDEX idx_league_members_user_id ON league_members (user_id);
