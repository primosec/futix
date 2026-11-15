ALTER TABLE catalog_players ALTER COLUMN ea_id DROP NOT NULL;
ALTER TABLE catalog_players ALTER COLUMN ea_overall DROP NOT NULL;
ALTER TABLE catalog_players ADD COLUMN ceiling smallint;
ALTER TABLE catalog_players ADD COLUMN edited_at timestamptz;
ALTER TABLE catalog_players ADD COLUMN edited_by uuid;
ALTER TABLE catalog_players ADD CONSTRAINT fk_catalog_players_edited_by
    FOREIGN KEY (edited_by) REFERENCES users (id) ON DELETE SET NULL;
ALTER TABLE catalog_players ADD CONSTRAINT ck_catalog_players_source CHECK (
    (ea_id IS NULL) = (ea_overall IS NULL) AND (ea_id IS NOT NULL OR edited_at IS NOT NULL)
);
ALTER TABLE catalog_players ADD CONSTRAINT ck_catalog_players_ceiling CHECK (ceiling BETWEEN overall AND 99);
ALTER TABLE catalog_players ADD CONSTRAINT ck_catalog_players_origin CHECK (
    char_length(nation) BETWEEN 1 AND 60
    AND char_length(league) BETWEEN 1 AND 60
    AND char_length(team) BETWEEN 1 AND 60
);

CREATE INDEX idx_catalog_players_name ON catalog_players (name, id);
