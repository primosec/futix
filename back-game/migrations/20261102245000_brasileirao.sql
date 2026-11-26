ALTER TABLE catalog_players ADD COLUMN source text NOT NULL DEFAULT 'ea';
UPDATE catalog_players SET source = 'editor' WHERE ea_id IS NULL;
ALTER TABLE catalog_players ADD CONSTRAINT ck_catalog_players_source_kind CHECK (
    source IN ('ea', 'brasileirao', 'editor') AND (source = 'editor') = (ea_id IS NULL)
);

CREATE TABLE catalog_teams (
    league text NOT NULL,
    team   text NOT NULL,
    source text NOT NULL,
    CONSTRAINT pk_catalog_teams PRIMARY KEY (league, team),
    CONSTRAINT ck_catalog_teams_names CHECK (
        char_length(league) BETWEEN 1 AND 60 AND char_length(team) BETWEEN 1 AND 60
    ),
    CONSTRAINT ck_catalog_teams_source CHECK (source IN ('brasileirao'))
);
