ALTER TABLE users ADD COLUMN last_seen_at timestamptz;
UPDATE users u
SET last_seen_at = (SELECT max(s.last_seen_at) FROM sessions s WHERE s.user_id = u.id);

CREATE TABLE lineups (
    league_id         uuid        NOT NULL,
    club_id           uuid        PRIMARY KEY,
    formation         text        NOT NULL,
    tactic            text        NOT NULL,
    starters          uuid[]      NOT NULL,
    bench             uuid[]      NOT NULL DEFAULT '{}',
    fatigue_threshold smallint    NOT NULL DEFAULT 50,
    updated_at        timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT fk_lineups_club FOREIGN KEY (league_id, club_id)
        REFERENCES clubs (league_id, id) ON DELETE CASCADE,
    CONSTRAINT ck_lineups_formation CHECK (
        formation IN ('4-4-2', '4-3-3', '4-2-3-1', '4-1-4-1', '4-3-1-2', '3-5-2', '3-4-3', '5-3-2', '5-4-1')
    ),
    CONSTRAINT ck_lineups_tactic CHECK (
        tactic IN ('equilibrado', 'retranca', 'contra-ataque', 'posse-de-bola', 'pressao-alta', 'ataque-total')
    ),
    CONSTRAINT ck_lineups_players CHECK (
        cardinality(starters) = 11 AND cardinality(bench) <= 7
    ),
    CONSTRAINT ck_lineups_fatigue CHECK (fatigue_threshold BETWEEN 30 AND 80)
);

CREATE TABLE match_lineups (
    match_id   uuid     NOT NULL,
    side       text     NOT NULL,
    league_id  uuid     NOT NULL,
    club_id    uuid     NOT NULL,
    formation  text     NOT NULL,
    tactic     text     NOT NULL,
    starters   uuid[]   NOT NULL,
    bench      uuid[]   NOT NULL,
    picked_by  text     NOT NULL,
    CONSTRAINT pk_match_lineups PRIMARY KEY (match_id, side),
    CONSTRAINT fk_match_lineups_match FOREIGN KEY (match_id) REFERENCES matches (id) ON DELETE CASCADE,
    CONSTRAINT fk_match_lineups_club FOREIGN KEY (league_id, club_id) REFERENCES clubs (league_id, id),
    CONSTRAINT ck_match_lineups_side CHECK (side IN ('home', 'away')),
    CONSTRAINT ck_match_lineups_players CHECK (cardinality(starters) = 11 AND cardinality(bench) <= 7),
    CONSTRAINT ck_match_lineups_picked_by CHECK (picked_by IN ('coach', 'ai'))
);

CREATE INDEX idx_match_lineups_club ON match_lineups (league_id, club_id);
