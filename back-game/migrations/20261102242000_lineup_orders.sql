CREATE TABLE lineup_orders (
    club_id   uuid     NOT NULL,
    seq       smallint NOT NULL,
    league_id uuid     NOT NULL,
    minute    smallint NOT NULL,
    score     text     NOT NULL,
    off_id    uuid,
    on_id     uuid,
    tactic    text,
    CONSTRAINT pk_lineup_orders PRIMARY KEY (club_id, seq),
    CONSTRAINT fk_lineup_orders_lineup FOREIGN KEY (club_id) REFERENCES lineups (club_id) ON DELETE CASCADE,
    CONSTRAINT ck_lineup_orders_seq CHECK (seq BETWEEN 1 AND 5),
    CONSTRAINT ck_lineup_orders_minute CHECK (minute BETWEEN 1 AND 89),
    CONSTRAINT ck_lineup_orders_score CHECK (score IN ('any', 'winning', 'drawing', 'losing')),
    CONSTRAINT ck_lineup_orders_swap CHECK ((off_id IS NULL) = (on_id IS NULL) AND off_id <> on_id),
    CONSTRAINT ck_lineup_orders_tactic CHECK (
        tactic IS NULL
        OR tactic IN ('equilibrado', 'retranca', 'contra-ataque', 'posse-de-bola', 'pressao-alta', 'ataque-total')
    ),
    CONSTRAINT ck_lineup_orders_action CHECK (off_id IS NOT NULL OR tactic IS NOT NULL)
);

CREATE INDEX idx_lineup_orders_league ON lineup_orders (league_id);
