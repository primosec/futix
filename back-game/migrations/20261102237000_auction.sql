ALTER TABLE players ADD CONSTRAINT uq_players_league_id UNIQUE (league_id, id);

CREATE TABLE auction_days (
    season_id uuid     NOT NULL,
    day       date     NOT NULL,
    lots      smallint NOT NULL,
    CONSTRAINT pk_auction_days PRIMARY KEY (season_id, day),
    CONSTRAINT fk_auction_days_season FOREIGN KEY (season_id) REFERENCES seasons (id) ON DELETE CASCADE,
    CONSTRAINT ck_auction_days_lots CHECK (lots >= 0)
);

CREATE TABLE auction_lots (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    league_id      uuid        NOT NULL,
    season_id      uuid        NOT NULL,
    player_id      uuid        NOT NULL,
    origin         text        NOT NULL,
    starting_bid   bigint      NOT NULL,
    increment      bigint      NOT NULL,
    opens_at       timestamptz NOT NULL,
    closes_at      timestamptz NOT NULL,
    leader_club_id uuid,
    leader_amount  bigint,
    status         text        NOT NULL DEFAULT 'open',
    closed_at      timestamptz,
    CONSTRAINT fk_auction_lots_season FOREIGN KEY (league_id, season_id)
        REFERENCES seasons (league_id, id) ON DELETE CASCADE,
    CONSTRAINT fk_auction_lots_player FOREIGN KEY (league_id, player_id)
        REFERENCES players (league_id, id) ON DELETE CASCADE,
    CONSTRAINT fk_auction_lots_leader FOREIGN KEY (league_id, leader_club_id)
        REFERENCES clubs (league_id, id),
    CONSTRAINT ck_auction_lots_origin CHECK (origin IN ('domestic', 'foreign')),
    CONSTRAINT ck_auction_lots_status CHECK (status IN ('open', 'sold', 'unsold')),
    CONSTRAINT ck_auction_lots_prices CHECK (
        starting_bid > 0 AND increment > 0 AND closes_at > opens_at
    ),
    CONSTRAINT ck_auction_lots_leader CHECK (
        (leader_club_id IS NULL) = (leader_amount IS NULL) AND leader_amount >= starting_bid
    ),
    CONSTRAINT ck_auction_lots_closing CHECK (
        (status = 'open') = (closed_at IS NULL)
        AND (status <> 'sold' OR leader_club_id IS NOT NULL)
        AND (status <> 'unsold' OR leader_club_id IS NULL)
    )
);

CREATE UNIQUE INDEX uq_auction_lots_open_player ON auction_lots (player_id) WHERE status = 'open';
CREATE INDEX idx_auction_lots_open ON auction_lots (league_id, closes_at) WHERE status = 'open';
CREATE INDEX idx_auction_lots_season ON auction_lots (season_id, closes_at);

CREATE TABLE auction_bids (
    id        uuid        PRIMARY KEY DEFAULT uuidv7(),
    lot_id    uuid        NOT NULL,
    league_id uuid        NOT NULL,
    club_id   uuid        NOT NULL,
    amount    bigint      NOT NULL,
    by_ai     boolean     NOT NULL,
    placed_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT fk_auction_bids_lot FOREIGN KEY (lot_id) REFERENCES auction_lots (id) ON DELETE CASCADE,
    CONSTRAINT fk_auction_bids_club FOREIGN KEY (league_id, club_id) REFERENCES clubs (league_id, id),
    CONSTRAINT ck_auction_bids_amount CHECK (amount > 0)
);

CREATE INDEX idx_auction_bids_lot ON auction_bids (lot_id, placed_at);
CREATE INDEX idx_auction_bids_club ON auction_bids (league_id, club_id);

ALTER TABLE ledger_entries ADD COLUMN lot_id uuid;
ALTER TABLE ledger_entries ADD CONSTRAINT fk_ledger_entries_lot
    FOREIGN KEY (lot_id) REFERENCES auction_lots (id) ON DELETE CASCADE;
ALTER TABLE ledger_entries DROP CONSTRAINT ck_ledger_entries_kind;
ALTER TABLE ledger_entries ADD CONSTRAINT ck_ledger_entries_kind CHECK (
    kind IN ('fixed_budget', 'tickets', 'sponsorship', 'expenses', 'purchase')
);
ALTER TABLE ledger_entries DROP CONSTRAINT ck_ledger_entries_amount;
ALTER TABLE ledger_entries ADD CONSTRAINT ck_ledger_entries_amount CHECK (
    (kind IN ('expenses', 'purchase') AND amount < 0)
    OR (kind NOT IN ('expenses', 'purchase') AND amount > 0)
);
ALTER TABLE ledger_entries ADD CONSTRAINT ck_ledger_entries_lot CHECK (
    (kind = 'purchase') = (lot_id IS NOT NULL)
);
CREATE UNIQUE INDEX uq_ledger_entries_lot ON ledger_entries (lot_id, club_id, kind)
    WHERE lot_id IS NOT NULL;
