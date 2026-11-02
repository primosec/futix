\set ON_ERROR_STOP on

CREATE ROLE gamefut_migrator LOGIN;
CREATE ROLE gamefut_app LOGIN;

\echo 'Senha do papel gamefut_migrator:'
\password gamefut_migrator
\echo 'Senha do papel gamefut_app:'
\password gamefut_app

ALTER ROLE gamefut_migrator SET lock_timeout = '5s';
ALTER ROLE gamefut_app SET statement_timeout = '5s';
ALTER ROLE gamefut_app SET lock_timeout = '2s';
ALTER ROLE gamefut_app SET idle_in_transaction_session_timeout = '15s';

CREATE DATABASE gamefut
  OWNER gamefut_migrator
  TEMPLATE template0
  ENCODING 'UTF8'
  LOCALE 'C'
  LOCALE_PROVIDER icu
  ICU_LOCALE 'pt-BR';

ALTER DATABASE gamefut SET timezone TO 'UTC';
REVOKE ALL ON DATABASE gamefut FROM PUBLIC;
GRANT CONNECT ON DATABASE gamefut TO gamefut_app;

ALTER SYSTEM SET listen_addresses = 'localhost';

\connect gamefut

REVOKE CREATE ON SCHEMA public FROM PUBLIC;
ALTER SCHEMA public OWNER TO gamefut_migrator;
GRANT USAGE ON SCHEMA public TO gamefut_app;

ALTER DEFAULT PRIVILEGES FOR ROLE gamefut_migrator IN SCHEMA public
  GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO gamefut_app;
ALTER DEFAULT PRIVILEGES FOR ROLE gamefut_migrator IN SCHEMA public
  GRANT USAGE, SELECT ON SEQUENCES TO gamefut_app;

\echo 'Pronto. Reinicie o servico para o listen_addresses valer.'
