#!/bin/sh
# usage: tools/trim.sh DATABASE... : Blood keeps every object and every test program it ever compiled, up to 6 GB more per hour
# of work, and builds again what it misses. Above 1.5 GB this deletes the test programs, which costs the next run a second or
# two, and above 2 GB the objects that are older than an hour. Not while a `blood` command uses the database.
set -eu
kb() { du -sk "$1" | cut -f1; }
for db in "$@"; do
    [ ! -d "$db/k2-tests" ] || [ "$(kb "$db/k2-tests")" -lt 1572864 ] || rm -rf "$db/k2-tests"
    [ -d "$db/k2-objects" ] || continue
    [ "$(kb "$db/k2-objects")" -lt 2097152 ] || find "$db/k2-objects" -type f -mmin +60 -delete
    [ "$(kb "$db/k2-objects")" -lt 4194304 ] || find "$db/k2-objects" -type f -mmin +20 -delete
done
