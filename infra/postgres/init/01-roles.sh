#!/usr/bin/env bash
# Cria o banco do jogo e dois papéis separados:
#   gamefut_migrator: dono do schema, roda as migrations (DDL).
#   gamefut_app:      usado pela aplicação, só lê e escreve dados (DML).
# O Postgres só executa este script na primeira subida, quando o volume está vazio.

: "${GAMEFUT_MIGRATOR_PASSWORD:?GAMEFUT_MIGRATOR_PASSWORD não definida}"
: "${GAMEFUT_APP_PASSWORD:?GAMEFUT_APP_PASSWORD não definida}"

psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" \
  -v migrator_password="$GAMEFUT_MIGRATOR_PASSWORD" \
  -v app_password="$GAMEFUT_APP_PASSWORD" <<'EOSQL'
CREATE ROLE gamefut_migrator LOGIN PASSWORD :'migrator_password';
CREATE ROLE gamefut_app LOGIN PASSWORD :'app_password';

ALTER ROLE gamefut_migrator SET lock_timeout = '5s';
ALTER ROLE gamefut_app SET statement_timeout = '5s';
ALTER ROLE gamefut_app SET lock_timeout = '2s';
ALTER ROLE gamefut_app SET idle_in_transaction_session_timeout = '15s';

CREATE DATABASE gamefut OWNER gamefut_migrator;
REVOKE ALL ON DATABASE gamefut FROM PUBLIC;
GRANT CONNECT ON DATABASE gamefut TO gamefut_app;

\connect gamefut

REVOKE CREATE ON SCHEMA public FROM PUBLIC;
ALTER SCHEMA public OWNER TO gamefut_migrator;
GRANT USAGE ON SCHEMA public TO gamefut_app;

ALTER DEFAULT PRIVILEGES FOR ROLE gamefut_migrator IN SCHEMA public
  GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO gamefut_app;
ALTER DEFAULT PRIVILEGES FOR ROLE gamefut_migrator IN SCHEMA public
  GRANT USAGE, SELECT ON SEQUENCES TO gamefut_app;
EOSQL
