\set ON_ERROR_STOP on
\getenv app_password GAMEFUT_APP_PASSWORD
\getenv migrator_password GAMEFUT_MIGRATOR_PASSWORD

ALTER ROLE gamefut_app PASSWORD :'app_password';
ALTER ROLE gamefut_migrator PASSWORD :'migrator_password';
