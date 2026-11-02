ALTER TABLE clubs ADD COLUMN balance bigint NOT NULL DEFAULT 0;

ALTER TABLE season_clubs ADD COLUMN fixed_budget bigint;
ALTER TABLE season_clubs ADD COLUMN final_position smallint;
ALTER TABLE season_clubs ADD COLUMN league_prize bigint;
ALTER TABLE season_clubs ADD COLUMN cup_prize bigint;
ALTER TABLE season_clubs ADD CONSTRAINT ck_season_clubs_money CHECK (
    fixed_budget > 0 AND final_position BETWEEN 1 AND 20 AND league_prize >= 0 AND cup_prize >= 0
    AND (final_position IS NULL) = (league_prize IS NULL)
    AND (league_prize IS NULL) = (cup_prize IS NULL)
);

CREATE TABLE ledger_entries (
    id         uuid        PRIMARY KEY DEFAULT uuidv7(),
    league_id  uuid        NOT NULL,
    season_id  uuid        NOT NULL,
    club_id    uuid        NOT NULL,
    kind       text        NOT NULL,
    amount     bigint      NOT NULL,
    match_id   uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT fk_ledger_entries_season FOREIGN KEY (league_id, season_id)
        REFERENCES seasons (league_id, id) ON DELETE CASCADE,
    CONSTRAINT fk_ledger_entries_club FOREIGN KEY (league_id, club_id)
        REFERENCES clubs (league_id, id) ON DELETE CASCADE,
    CONSTRAINT fk_ledger_entries_match FOREIGN KEY (match_id) REFERENCES matches (id) ON DELETE CASCADE,
    CONSTRAINT uq_ledger_entries_match UNIQUE (match_id, club_id, kind),
    CONSTRAINT ck_ledger_entries_kind CHECK (
        kind IN ('fixed_budget', 'tickets', 'sponsorship', 'expenses')
    ),
    CONSTRAINT ck_ledger_entries_amount CHECK (
        (kind = 'expenses' AND amount < 0) OR (kind <> 'expenses' AND amount > 0)
    ),
    CONSTRAINT ck_ledger_entries_match CHECK (
        (kind IN ('tickets', 'sponsorship')) = (match_id IS NOT NULL)
    )
);

CREATE INDEX idx_ledger_entries_club ON ledger_entries (league_id, club_id, season_id, created_at);
CREATE INDEX idx_ledger_entries_match ON ledger_entries (match_id);
