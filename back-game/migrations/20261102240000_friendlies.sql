CREATE TABLE friendlies (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    league_id      uuid        NOT NULL,
    season_id      uuid        NOT NULL,
    home_club_id   uuid        NOT NULL,
    away_club_id   uuid        NOT NULL,
    played_on      date        NOT NULL,
    played_at      timestamptz NOT NULL,
    home_formation text        NOT NULL,
    home_tactic    text        NOT NULL,
    away_formation text        NOT NULL,
    away_tactic    text        NOT NULL,
    home_goals     smallint    NOT NULL,
    away_goals     smallint    NOT NULL,
    CONSTRAINT uq_friendlies_day UNIQUE (season_id, home_club_id, played_on),
    CONSTRAINT fk_friendlies_season FOREIGN KEY (league_id, season_id)
        REFERENCES seasons (league_id, id) ON DELETE CASCADE,
    CONSTRAINT fk_friendlies_home FOREIGN KEY (league_id, home_club_id)
        REFERENCES clubs (league_id, id) ON DELETE CASCADE,
    CONSTRAINT fk_friendlies_away FOREIGN KEY (league_id, away_club_id)
        REFERENCES clubs (league_id, id) ON DELETE CASCADE,
    CONSTRAINT ck_friendlies_clubs CHECK (home_club_id <> away_club_id),
    CONSTRAINT ck_friendlies_formations CHECK (
        home_formation IN ('4-4-2', '4-3-3', '4-2-3-1', '4-1-4-1', '4-3-1-2', '3-5-2', '3-4-3', '5-3-2', '5-4-1')
        AND away_formation IN ('4-4-2', '4-3-3', '4-2-3-1', '4-1-4-1', '4-3-1-2', '3-5-2', '3-4-3', '5-3-2', '5-4-1')
    ),
    CONSTRAINT ck_friendlies_tactics CHECK (
        home_tactic IN ('equilibrado', 'retranca', 'contra-ataque', 'posse-de-bola', 'pressao-alta', 'ataque-total')
        AND away_tactic IN ('equilibrado', 'retranca', 'contra-ataque', 'posse-de-bola', 'pressao-alta', 'ataque-total')
    ),
    CONSTRAINT ck_friendlies_goals CHECK (home_goals BETWEEN 0 AND 99 AND away_goals BETWEEN 0 AND 99)
);

CREATE INDEX idx_friendlies_home ON friendlies (league_id, home_club_id, played_at);
CREATE INDEX idx_friendlies_away ON friendlies (league_id, away_club_id, played_at);
