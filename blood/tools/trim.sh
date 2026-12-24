#!/bin/sh
# usage: tools/trim.sh DATABASE... : Blood keeps every object it ever compiled, up to 6 GB more per hour of work. Above 3 GB
# this deletes those older than an hour. Blood compiles again what it misses. Not while a `blood` command uses the database.
set -eu
for db in "$@"; do
    [ -d "$db/k2-objects" ] || continue
    [ "$(du -sk "$db/k2-objects" | cut -f1)" -lt 3145728 ] || find "$db/k2-objects" -type f -mmin +60 -delete
done
