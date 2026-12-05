DROP INDEX idx_ledger_entries_match;

CREATE INDEX idx_auction_lots_closed ON auction_lots (league_id, closed_at) WHERE status <> 'open';

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'gamefut_app') THEN
        REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON _sqlx_migrations FROM gamefut_app;
    END IF;
END
$$;
