ALTER TABLE leagues ADD COLUMN status text NOT NULL DEFAULT 'setup';
ALTER TABLE leagues ADD CONSTRAINT ck_leagues_status CHECK (status IN ('setup', 'preparation', 'season'));

ALTER TABLE clubs ADD COLUMN source_league text;
ALTER TABLE clubs ADD COLUMN source_team text;
ALTER TABLE clubs ADD CONSTRAINT ck_clubs_source CHECK ((source_league IS NULL) = (source_team IS NULL));

CREATE UNIQUE INDEX uq_clubs_league_source ON clubs (league_id, source_league, source_team)
    WHERE source_team IS NOT NULL;
