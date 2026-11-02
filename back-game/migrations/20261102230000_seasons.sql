UPDATE leagues
SET status = 'setup', preparation_started_at = NULL, season_starts_at = NULL
WHERE status <> 'setup';

ALTER TABLE leagues DROP CONSTRAINT ck_leagues_schedule;
ALTER TABLE leagues DROP COLUMN season_starts_at;
ALTER TABLE leagues ADD CONSTRAINT ck_leagues_preparation CHECK (
    (status = 'setup') = (preparation_started_at IS NULL)
);

CREATE TABLE seasons (
    id         uuid        PRIMARY KEY DEFAULT uuidv7(),
    league_id  uuid        NOT NULL,
    number     smallint    NOT NULL,
    starts_on  date        NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT uq_seasons_league_number UNIQUE (league_id, number),
    CONSTRAINT uq_seasons_league_id UNIQUE (league_id, id),
    CONSTRAINT fk_seasons_league FOREIGN KEY (league_id) REFERENCES leagues (id) ON DELETE CASCADE,
    CONSTRAINT ck_seasons_number CHECK (number >= 1),
    CONSTRAINT ck_seasons_monday CHECK (extract(isodow FROM starts_on) = 1)
);

CREATE TABLE season_clubs (
    league_id uuid     NOT NULL,
    season_id uuid     NOT NULL,
    club_id   uuid     NOT NULL,
    division  smallint NOT NULL,
    draw_rank smallint NOT NULL,
    CONSTRAINT pk_season_clubs PRIMARY KEY (season_id, club_id),
    CONSTRAINT uq_season_clubs_division UNIQUE (season_id, division, club_id),
    CONSTRAINT uq_season_clubs_draw UNIQUE (season_id, division, draw_rank),
    CONSTRAINT fk_season_clubs_season FOREIGN KEY (league_id, season_id)
        REFERENCES seasons (league_id, id) ON DELETE CASCADE,
    CONSTRAINT fk_season_clubs_club FOREIGN KEY (league_id, club_id) REFERENCES clubs (league_id, id),
    CONSTRAINT ck_season_clubs_division CHECK (division IN (1, 2)),
    CONSTRAINT ck_season_clubs_draw CHECK (draw_rank BETWEEN 1 AND 20)
);

CREATE INDEX idx_season_clubs_club ON season_clubs (league_id, club_id);

CREATE TABLE matches (
    id           uuid        PRIMARY KEY DEFAULT uuidv7(),
    league_id    uuid        NOT NULL,
    season_id    uuid        NOT NULL,
    competition  text        NOT NULL,
    division     smallint    NOT NULL,
    round        smallint    NOT NULL,
    slot         smallint    NOT NULL,
    kickoff_at   timestamptz NOT NULL,
    home_club_id uuid,
    away_club_id uuid,
    created_at   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT uq_matches_slot UNIQUE (season_id, competition, division, round, slot),
    CONSTRAINT fk_matches_season FOREIGN KEY (league_id, season_id)
        REFERENCES seasons (league_id, id) ON DELETE CASCADE,
    CONSTRAINT fk_matches_home FOREIGN KEY (season_id, division, home_club_id)
        REFERENCES season_clubs (season_id, division, club_id),
    CONSTRAINT fk_matches_away FOREIGN KEY (season_id, division, away_club_id)
        REFERENCES season_clubs (season_id, division, club_id),
    CONSTRAINT ck_matches_competition CHECK (competition IN ('league', 'cup')),
    CONSTRAINT ck_matches_division CHECK (division IN (1, 2) AND (competition = 'league' OR division = 1)),
    CONSTRAINT ck_matches_order CHECK (round >= 1 AND slot >= 1),
    CONSTRAINT ck_matches_sides CHECK (
        (home_club_id IS NULL) = (away_club_id IS NULL)
        AND home_club_id <> away_club_id
        AND (competition = 'cup' OR home_club_id IS NOT NULL)
    )
);

CREATE INDEX idx_matches_home ON matches (season_id, home_club_id);
CREATE INDEX idx_matches_away ON matches (season_id, away_club_id);
