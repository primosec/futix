ALTER TABLE matches ADD COLUMN home_chances smallint;
ALTER TABLE matches ADD COLUMN away_chances smallint;
ALTER TABLE matches ADD COLUMN home_shots_on_target smallint;
ALTER TABLE matches ADD COLUMN away_shots_on_target smallint;
ALTER TABLE matches ADD COLUMN home_possession smallint;
ALTER TABLE matches ADD CONSTRAINT ck_matches_stats CHECK (
    (home_chances IS NULL) = (away_chances IS NULL)
    AND (home_chances IS NULL) = (home_shots_on_target IS NULL)
    AND (home_chances IS NULL) = (away_shots_on_target IS NULL)
    AND (home_chances IS NULL) = (home_possession IS NULL)
    AND (home_chances IS NULL OR played_at IS NOT NULL)
    AND home_chances BETWEEN 0 AND 99 AND away_chances BETWEEN 0 AND 99
    AND home_shots_on_target BETWEEN 0 AND 99 AND away_shots_on_target BETWEEN 0 AND 99
    AND home_possession BETWEEN 0 AND 100
);

CREATE INDEX idx_matches_home_played ON matches (home_club_id, kickoff_at DESC) WHERE played_at IS NOT NULL;
CREATE INDEX idx_matches_away_played ON matches (away_club_id, kickoff_at DESC) WHERE played_at IS NOT NULL;

CREATE TABLE match_events (
    match_id        uuid     NOT NULL,
    seq             smallint NOT NULL,
    league_id       uuid     NOT NULL,
    minute          smallint NOT NULL,
    side            text     NOT NULL,
    kind            text     NOT NULL,
    player_id       uuid,
    other_player_id uuid,
    reason          text,
    tactic          text,
    matches_out     smallint,
    CONSTRAINT pk_match_events PRIMARY KEY (match_id, seq),
    CONSTRAINT fk_match_events_match FOREIGN KEY (match_id) REFERENCES matches (id) ON DELETE CASCADE,
    CONSTRAINT fk_match_events_player FOREIGN KEY (league_id, player_id)
        REFERENCES players (league_id, id) ON DELETE CASCADE,
    CONSTRAINT fk_match_events_other FOREIGN KEY (league_id, other_player_id)
        REFERENCES players (league_id, id) ON DELETE CASCADE,
    CONSTRAINT ck_match_events_seq CHECK (seq >= 1),
    CONSTRAINT ck_match_events_minute CHECK (minute BETWEEN 0 AND 120),
    CONSTRAINT ck_match_events_side CHECK (side IN ('home', 'away')),
    CONSTRAINT ck_match_events_shape CHECK (
        (
            kind = 'goal' AND player_id IS NOT NULL
            AND reason IS NULL AND tactic IS NULL AND matches_out IS NULL
        )
        OR (
            kind = 'injury' AND player_id IS NOT NULL AND other_player_id IS NULL
            AND reason IS NULL AND tactic IS NULL AND matches_out >= 1
        )
        OR (
            kind = 'substitution' AND player_id IS NOT NULL AND other_player_id IS NOT NULL
            AND reason IN ('injury', 'order', 'fatigue') AND tactic IS NULL AND matches_out IS NULL
        )
        OR (
            kind = 'tactic' AND player_id IS NULL AND other_player_id IS NULL AND reason IS NULL
            AND tactic IN ('equilibrado', 'retranca', 'contra-ataque', 'posse-de-bola', 'pressao-alta', 'ataque-total')
            AND matches_out IS NULL
        )
    )
);

CREATE INDEX idx_match_events_player ON match_events (league_id, player_id);
CREATE INDEX idx_match_events_other ON match_events (league_id, other_player_id);
