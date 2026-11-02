CREATE TABLE catalog_players (
    id                    uuid        PRIMARY KEY DEFAULT uuidv7(),
    ea_id                 integer     NOT NULL,
    name                  text        NOT NULL,
    age                   smallint    NOT NULL,
    primary_position      text        NOT NULL,
    alternative_positions text[]      NOT NULL DEFAULT '{}',
    velocidade            smallint    NOT NULL,
    finalizacao           smallint    NOT NULL,
    passe                 smallint    NOT NULL,
    drible                smallint    NOT NULL,
    defesa                smallint    NOT NULL,
    fisico                smallint    NOT NULL,
    goleiro               smallint    NOT NULL,
    overall               smallint    NOT NULL,
    ea_overall            smallint    NOT NULL,
    nation                text        NOT NULL,
    league                text        NOT NULL,
    team                  text        NOT NULL,
    imported_at           timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT uq_catalog_players_ea_id UNIQUE (ea_id),
    CONSTRAINT ck_catalog_players_name CHECK (char_length(name) BETWEEN 1 AND 80),
    CONSTRAINT ck_catalog_players_age CHECK (age BETWEEN 15 AND 50),
    CONSTRAINT ck_catalog_players_primary_position CHECK (
        primary_position IN ('GOL', 'LD', 'LE', 'ZAG', 'VOL', 'MC', 'MD', 'ME', 'MEI', 'PD', 'PE', 'ATA')
    ),
    CONSTRAINT ck_catalog_players_alternative_positions CHECK (
        alternative_positions <@ ARRAY['GOL', 'LD', 'LE', 'ZAG', 'VOL', 'MC', 'MD', 'ME', 'MEI', 'PD', 'PE', 'ATA']::text[]
    ),
    CONSTRAINT ck_catalog_players_ratings CHECK (
        velocidade BETWEEN 1 AND 99 AND finalizacao BETWEEN 1 AND 99 AND passe BETWEEN 1 AND 99
        AND drible BETWEEN 1 AND 99 AND defesa BETWEEN 1 AND 99 AND fisico BETWEEN 1 AND 99
        AND goleiro BETWEEN 1 AND 99 AND overall BETWEEN 1 AND 99 AND ea_overall BETWEEN 1 AND 99
    )
);

CREATE INDEX idx_catalog_players_league_team ON catalog_players (league, team);
