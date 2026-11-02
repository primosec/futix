ALTER TABLE leagues ADD COLUMN preparation_started_at timestamptz;
ALTER TABLE leagues ADD COLUMN season_starts_at timestamptz;

ALTER TABLE leagues ADD CONSTRAINT ck_leagues_schedule CHECK (
    (status = 'setup') = (preparation_started_at IS NULL)
    AND (preparation_started_at IS NULL) = (season_starts_at IS NULL)
    AND season_starts_at > preparation_started_at
);
