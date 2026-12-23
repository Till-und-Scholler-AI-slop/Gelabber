#!/bin/sh
# usage: deploy/backup.sh AGE_RECIPIENT [FOLDER] : one encrypted file with the database, the uploads and the
# legal texts, while the server runs. No readable copy touches a disk: the server puts its database into
# memory, and everything goes from there through `age`. A file with .part at its end is not whole.
set -eu
to=${1:?usage: deploy/backup.sh AGE_RECIPIENT [FOLDER]}
mkdir -p "${2:-backups}"; folder=$(cd "${2:-backups}" && pwd)
cd "$(dirname "$0")"
command -v age >/dev/null || { echo "age is missing: https://age-encryption.org" >&2; exit 1; }
printf '' | age -r "$to" >/dev/null || { echo "age does not accept this recipient" >&2; exit 1; }
umask 077
name=$folder/gelabber-$(date -u +%Y-%m-%dT%H%M%SZ).tar.age
pipe=$(mktemp -d)
in_server() { docker compose exec -T server "$@"; }
clean() { rm -rf "$pipe"; in_server sh -c 'rm -rf /run/gelabber/*' || :; }
trap 'code=$?; clean; [ "$code" = 0 ] || echo "The backup failed. The server runs on." >&2' EXIT
# The uploads never change, so they are read where they are; only the database is copied.
in_server sh -euc 'cd /run/gelabber; rm -rf ./*; ln -s /data/files files; [ ! -d /data/legal ] || ln -s /data/legal legal; gelabber backup /run/gelabber'
# Not a pipe: sh does not tell when the first program of a pipe fails, and age seals what it got.
mkfifo "$pipe/tar"
age -r "$to" -o "$name.part" < "$pipe/tar" & sealing=$!
# Somebody may delete an upload in this moment; then it is not needed.
in_server tar --ignore-failed-read --exclude '*.part' -chf - -C /run/gelabber . > "$pipe/tar"
wait "$sealing"
mv "$name.part" "$name"
echo "$name"
