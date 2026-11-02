ALTER TABLE auction_lots ADD COLUMN seller_club_id uuid;
ALTER TABLE auction_lots ADD CONSTRAINT fk_auction_lots_seller
    FOREIGN KEY (league_id, seller_club_id) REFERENCES clubs (league_id, id);
ALTER TABLE auction_lots ADD CONSTRAINT ck_auction_lots_seller CHECK (seller_club_id <> leader_club_id);
CREATE INDEX idx_auction_lots_seller ON auction_lots (league_id, seller_club_id) WHERE status = 'open';

CREATE TABLE transfer_offers (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    league_id      uuid        NOT NULL,
    season_id      uuid        NOT NULL,
    player_id      uuid        NOT NULL,
    buyer_club_id  uuid        NOT NULL,
    seller_club_id uuid        NOT NULL,
    amount         bigint      NOT NULL,
    status         text        NOT NULL DEFAULT 'pending',
    created_at     timestamptz NOT NULL DEFAULT now(),
    expires_at     timestamptz NOT NULL,
    decided_at     timestamptz,
    CONSTRAINT fk_transfer_offers_season FOREIGN KEY (league_id, season_id)
        REFERENCES seasons (league_id, id) ON DELETE CASCADE,
    CONSTRAINT fk_transfer_offers_player FOREIGN KEY (league_id, player_id)
        REFERENCES players (league_id, id) ON DELETE CASCADE,
    CONSTRAINT fk_transfer_offers_buyer FOREIGN KEY (league_id, buyer_club_id)
        REFERENCES clubs (league_id, id),
    CONSTRAINT fk_transfer_offers_seller FOREIGN KEY (league_id, seller_club_id)
        REFERENCES clubs (league_id, id),
    CONSTRAINT ck_transfer_offers_amount CHECK (amount > 0),
    CONSTRAINT ck_transfer_offers_clubs CHECK (buyer_club_id <> seller_club_id),
    CONSTRAINT ck_transfer_offers_status CHECK (
        status IN ('pending', 'accepted', 'rejected', 'cancelled', 'expired')
    ),
    CONSTRAINT ck_transfer_offers_decided CHECK ((status = 'pending') = (decided_at IS NULL))
);

CREATE UNIQUE INDEX uq_transfer_offers_pending ON transfer_offers (player_id, buyer_club_id)
    WHERE status = 'pending';
CREATE INDEX idx_transfer_offers_buyer ON transfer_offers (league_id, buyer_club_id)
    WHERE status = 'pending';
CREATE INDEX idx_transfer_offers_seller ON transfer_offers (league_id, seller_club_id, created_at);
CREATE INDEX idx_transfer_offers_expiry ON transfer_offers (league_id, expires_at)
    WHERE status = 'pending';

ALTER TABLE ledger_entries ADD COLUMN offer_id uuid;
ALTER TABLE ledger_entries ADD CONSTRAINT fk_ledger_entries_offer
    FOREIGN KEY (offer_id) REFERENCES transfer_offers (id) ON DELETE CASCADE;
ALTER TABLE ledger_entries DROP CONSTRAINT ck_ledger_entries_kind;
ALTER TABLE ledger_entries ADD CONSTRAINT ck_ledger_entries_kind CHECK (
    kind IN ('fixed_budget', 'tickets', 'sponsorship', 'expenses', 'purchase', 'sale')
);
ALTER TABLE ledger_entries DROP CONSTRAINT ck_ledger_entries_lot;
ALTER TABLE ledger_entries ADD CONSTRAINT ck_ledger_entries_trade CHECK (
    (kind IN ('purchase', 'sale')) = ((lot_id IS NOT NULL) <> (offer_id IS NOT NULL))
    AND (lot_id IS NULL OR offer_id IS NULL)
);
CREATE UNIQUE INDEX uq_ledger_entries_offer ON ledger_entries (offer_id, club_id, kind)
    WHERE offer_id IS NOT NULL;
