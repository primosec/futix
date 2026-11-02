\set ON_ERROR_STOP on
\getenv test_password GAMEFUT_TEST_PASSWORD

SELECT 'CREATE ROLE gamefut_test LOGIN CREATEDB'
WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'gamefut_test') \gexec

ALTER ROLE gamefut_test WITH LOGIN CREATEDB NOSUPERUSER NOCREATEROLE NOREPLICATION PASSWORD :'test_password';

SELECT 'CREATE DATABASE gamefut_test OWNER gamefut_test TEMPLATE template0 ENCODING ''UTF8'' LOCALE ''C'''
WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'gamefut_test') \gexec

REVOKE ALL ON DATABASE gamefut_test FROM PUBLIC;
