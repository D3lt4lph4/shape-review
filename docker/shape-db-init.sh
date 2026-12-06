#!/bin/sh
# Gives shape its database on the stack's PostgreSQL server: the role `shape`, with the password
# SHAPE_DB_PASSWORD, and the database `shape` it owns. Run by the service shape-db-init of
# docker-compose.yml before shape starts, at every `up`: what exists already is kept, and the
# password is set again, so that a new one in .env takes effect. Connects as the server's
# superuser (PGHOST, PGUSER, PGPASSWORD, PGDATABASE).
set -eu
: "${SHAPE_DB_PASSWORD:?SHAPE_DB_PASSWORD is not set}"
tries=0
until pg_isready -q; do
  tries=$((tries + 1))
  if [ "$tries" -ge 60 ]; then
    echo "the database server did not answer within 60 s" >&2
    exit 1
  fi
  sleep 1
done
# The password is read by psql from the environment, never put on a command line.
psql -v ON_ERROR_STOP=1 -q <<'SQL'
\getenv shape_password SHAPE_DB_PASSWORD
SELECT 'CREATE ROLE shape LOGIN' WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'shape')
\gexec
ALTER ROLE shape WITH LOGIN PASSWORD :'shape_password';
SELECT 'CREATE DATABASE shape OWNER shape'
  WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = 'shape')
\gexec
SQL
echo "shape's role and database are ready"
