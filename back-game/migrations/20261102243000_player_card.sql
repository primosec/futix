ALTER TABLE catalog_players ADD COLUMN detailed smallint[] NOT NULL DEFAULT '{}';
ALTER TABLE catalog_players ADD COLUMN goalkeeping smallint[] NOT NULL DEFAULT '{}';
ALTER TABLE catalog_players ADD COLUMN weak_foot smallint;
ALTER TABLE catalog_players ADD COLUMN skill_moves smallint;
ALTER TABLE catalog_players ADD COLUMN preferred_foot text;
ALTER TABLE catalog_players ADD COLUMN height_cm smallint;
ALTER TABLE catalog_players ADD COLUMN weight_kg smallint;
ALTER TABLE catalog_players ADD COLUMN play_styles text[] NOT NULL DEFAULT '{}';
ALTER TABLE catalog_players ADD CONSTRAINT ck_catalog_players_card CHECK (
    cardinality(detailed) IN (0, 29)
    AND cardinality(goalkeeping) IN (0, 5)
    AND 1 <= ALL (detailed) AND 99 >= ALL (detailed)
    AND 1 <= ALL (goalkeeping) AND 99 >= ALL (goalkeeping)
    AND weak_foot BETWEEN 1 AND 5
    AND skill_moves BETWEEN 1 AND 5
    AND preferred_foot IN ('right', 'left')
    AND height_cm BETWEEN 140 AND 230
    AND weight_kg BETWEEN 40 AND 150
    AND cardinality(play_styles) <= 20
);
