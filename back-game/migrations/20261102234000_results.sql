ALTER TABLE seasons ADD COLUMN days_played smallint NOT NULL DEFAULT 0;
ALTER TABLE seasons ADD CONSTRAINT ck_seasons_days_played CHECK (days_played >= 0);

ALTER TABLE season_clubs ADD COLUMN cup_seed smallint;
ALTER TABLE season_clubs ADD CONSTRAINT ck_season_clubs_cup_seed CHECK (
    cup_seed IS NULL OR (cup_seed BETWEEN 1 AND 8 AND division = 1)
);
CREATE UNIQUE INDEX uq_season_clubs_cup_seed ON season_clubs (season_id, cup_seed)
    WHERE cup_seed IS NOT NULL;

ALTER TABLE matches ADD COLUMN home_goals smallint;
ALTER TABLE matches ADD COLUMN away_goals smallint;
ALTER TABLE matches ADD COLUMN home_penalties smallint;
ALTER TABLE matches ADD COLUMN away_penalties smallint;
ALTER TABLE matches ADD COLUMN played_at timestamptz;
ALTER TABLE matches ADD CONSTRAINT ck_matches_result CHECK (
    (played_at IS NULL) = (home_goals IS NULL)
    AND (home_goals IS NULL) = (away_goals IS NULL)
    AND (played_at IS NULL OR home_club_id IS NOT NULL)
    AND (home_penalties IS NULL) = (away_penalties IS NULL)
    AND (
        home_penalties IS NULL
        OR (
            played_at IS NOT NULL AND competition = 'cup'
            AND home_goals = away_goals AND home_penalties <> away_penalties
        )
    )
    AND (
        played_at IS NULL OR competition = 'league'
        OR home_goals <> away_goals OR home_penalties IS NOT NULL
    )
    AND home_goals BETWEEN 0 AND 99 AND away_goals BETWEEN 0 AND 99
    AND home_penalties BETWEEN 0 AND 99 AND away_penalties BETWEEN 0 AND 99
);

CREATE INDEX idx_matches_season_kickoff ON matches (season_id, kickoff_at);
