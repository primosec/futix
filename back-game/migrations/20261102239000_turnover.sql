ALTER TABLE players ADD COLUMN retired_at timestamptz;
ALTER TABLE players ADD CONSTRAINT ck_players_retired CHECK (retired_at IS NULL OR club_id IS NULL);
CREATE INDEX idx_players_free ON players (league_id) WHERE club_id IS NULL AND retired_at IS NULL;

ALTER TABLE ledger_entries DROP CONSTRAINT ck_ledger_entries_kind;
ALTER TABLE ledger_entries ADD CONSTRAINT ck_ledger_entries_kind CHECK (
    kind IN (
        'fixed_budget', 'tickets', 'sponsorship', 'expenses', 'purchase', 'sale',
        'carry_over', 'league_prize', 'cup_prize'
    )
);
ALTER TABLE ledger_entries DROP CONSTRAINT ck_ledger_entries_amount;
ALTER TABLE ledger_entries ADD CONSTRAINT ck_ledger_entries_amount CHECK (
    (kind IN ('expenses', 'purchase') AND amount < 0)
    OR (kind = 'carry_over' AND amount <> 0)
    OR (kind NOT IN ('expenses', 'purchase', 'carry_over') AND amount > 0)
);
CREATE UNIQUE INDEX uq_ledger_entries_opening ON ledger_entries (season_id, club_id, kind)
    WHERE kind IN ('fixed_budget', 'carry_over', 'league_prize', 'cup_prize');

CREATE TABLE titles (
    id          uuid        PRIMARY KEY DEFAULT uuidv7(),
    league_id   uuid        NOT NULL,
    season_id   uuid        NOT NULL,
    competition text        NOT NULL,
    division    smallint    NOT NULL,
    club_id     uuid        NOT NULL,
    club_name   text        NOT NULL,
    coach_id    uuid,
    created_at  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT uq_titles_season UNIQUE (season_id, competition, division),
    CONSTRAINT fk_titles_season FOREIGN KEY (league_id, season_id)
        REFERENCES seasons (league_id, id) ON DELETE CASCADE,
    CONSTRAINT fk_titles_club FOREIGN KEY (league_id, club_id)
        REFERENCES clubs (league_id, id) ON DELETE CASCADE,
    CONSTRAINT fk_titles_coach FOREIGN KEY (coach_id) REFERENCES users (id),
    CONSTRAINT ck_titles_competition CHECK (competition IN ('league', 'cup')),
    CONSTRAINT ck_titles_division CHECK (division IN (1, 2) AND (competition = 'league' OR division = 1)),
    CONSTRAINT ck_titles_club_name CHECK (char_length(club_name) BETWEEN 1 AND 80)
);

CREATE INDEX idx_titles_league ON titles (league_id, season_id);
CREATE INDEX idx_titles_coach ON titles (coach_id) WHERE coach_id IS NOT NULL;
