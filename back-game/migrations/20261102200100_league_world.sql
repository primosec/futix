ALTER TABLE leagues ADD COLUMN source_league text NOT NULL;

CREATE TABLE clubs (
    id         uuid        PRIMARY KEY DEFAULT uuidv7(),
    league_id  uuid        NOT NULL,
    name       text        NOT NULL,
    division   smallint    NOT NULL,
    coach_id   uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT uq_clubs_league_id UNIQUE (league_id, id),
    CONSTRAINT uq_clubs_league_name UNIQUE (league_id, name),
    CONSTRAINT fk_clubs_league FOREIGN KEY (league_id) REFERENCES leagues (id) ON DELETE CASCADE,
    CONSTRAINT fk_clubs_coach FOREIGN KEY (league_id, coach_id) REFERENCES league_members (league_id, user_id),
    CONSTRAINT ck_clubs_name CHECK (char_length(name) BETWEEN 1 AND 80),
    CONSTRAINT ck_clubs_division CHECK (division IN (1, 2))
);

CREATE UNIQUE INDEX uq_clubs_league_coach ON clubs (league_id, coach_id) WHERE coach_id IS NOT NULL;

CREATE TABLE players (
    id                    uuid        PRIMARY KEY DEFAULT uuidv7(),
    league_id             uuid        NOT NULL,
    club_id               uuid,
    catalog_player_id     uuid,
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
    condition             smallint    NOT NULL DEFAULT 100,
    injured_for           smallint    NOT NULL DEFAULT 0,
    ceiling               smallint    NOT NULL,
    xp                    integer     NOT NULL DEFAULT 0,
    idle_matches          smallint    NOT NULL DEFAULT 0,
    academy_seasons       smallint    NOT NULL DEFAULT 0,
    created_at            timestamptz NOT NULL DEFAULT now(),
    updated_at            timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT fk_players_league FOREIGN KEY (league_id) REFERENCES leagues (id) ON DELETE CASCADE,
    CONSTRAINT fk_players_club FOREIGN KEY (league_id, club_id) REFERENCES clubs (league_id, id),
    CONSTRAINT fk_players_catalog FOREIGN KEY (catalog_player_id) REFERENCES catalog_players (id),
    CONSTRAINT uq_players_league_catalog UNIQUE (league_id, catalog_player_id),
    CONSTRAINT ck_players_name CHECK (char_length(name) BETWEEN 1 AND 80),
    CONSTRAINT ck_players_age CHECK (age BETWEEN 15 AND 50),
    CONSTRAINT ck_players_primary_position CHECK (
        primary_position IN ('GOL', 'LD', 'LE', 'ZAG', 'VOL', 'MC', 'MD', 'ME', 'MEI', 'PD', 'PE', 'ATA')
    ),
    CONSTRAINT ck_players_alternative_positions CHECK (
        alternative_positions <@ ARRAY['GOL', 'LD', 'LE', 'ZAG', 'VOL', 'MC', 'MD', 'ME', 'MEI', 'PD', 'PE', 'ATA']::text[]
    ),
    CONSTRAINT ck_players_ratings CHECK (
        velocidade BETWEEN 1 AND 99 AND finalizacao BETWEEN 1 AND 99 AND passe BETWEEN 1 AND 99
        AND drible BETWEEN 1 AND 99 AND defesa BETWEEN 1 AND 99 AND fisico BETWEEN 1 AND 99
        AND goleiro BETWEEN 1 AND 99 AND ceiling BETWEEN 1 AND 99
    ),
    CONSTRAINT ck_players_condition CHECK (condition BETWEEN 0 AND 100),
    CONSTRAINT ck_players_counters CHECK (
        injured_for >= 0 AND xp >= 0 AND idle_matches >= 0 AND academy_seasons >= 0
    )
);

CREATE INDEX idx_players_league_club ON players (league_id, club_id);
CREATE INDEX idx_players_catalog_player_id ON players (catalog_player_id);
