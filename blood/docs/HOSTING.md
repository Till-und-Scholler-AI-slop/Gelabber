# Hosting Gelabber

One machine with Docker is enough. Two containers run on it: the server, which holds everything, and Caddy, which
fetches the certificate for HTTPS. There is no database server, no file store and no cache to look after: the data is
one folder with a database file, the uploads and your legal texts.

## Install

```sh
git clone https://github.com/Till-und-Scholler-AI-slop/Gelabber
cd Gelabber/blood/deploy && cp env.example .env
docker compose up -d
```

`docker buildx version` has to answer: without that plugin the build stops with "COPY failed". Docker's own packages bring it,
Debian's need `apt install docker-buildx`. Where there is none, run `../tools/image.sh` before the last line.

An x64 processor needs AVX2: Intel from 2013, AMD from 2015, and in a virtual machine a processor type that hands it on, such as
`host` in Proxmox, whose usual type does not. `grep -c avx2 /proc/cpuinfo` must not say 0; without it the log says `blood crash:
SIGILL`. An arm64 processor needs ARMv8.2, as a Raspberry Pi 5 has it.

The first start builds the server from the source. That takes 5 minutes on 12 processors and up to 4.7 GB of memory, more than
running it: for a smaller machine build on another one, and bring the image over with `docker save gelabber | ssh SERVER docker
load`. Without changes to `.env`, Gelabber then
answers at <http://localhost>, and only on this machine.

For a server that others reach:

1. Point a name such as `chat.example.org` at the machine, and open the ports 80 and 443 in its firewall, and the UDP port
   4433 for calls.
2. Set `GELABBER_PUBLIC=https://chat.example.org` and `GELABBER_BIND=0.0.0.0` in `.env`.
3. Set `GELABBER_OPERATORS` to the address of your account. Whoever has that account runs the server.
4. `docker compose up -d`, open the address, and register with that address.

Set up mail (`GELABBER_MAIL`) before you invite people. Without it nobody can get back into an account whose password
is lost, and nobody gets the mail that confirms an address. With mail on, an operator's address has to be confirmed too.

The server itself runs with 512 MB of memory and one processor. When other things run on the machine, set `GELABBER_MEMORY=512m`
in `.env`, so that it can never take more. A picture that needs more memory than there is, from about 29 million points with that
limit, is still taken in: it only gets no smaller versions, so everybody loads it whole. It cannot become a profile picture or be
cut, and the app says so. Photos of cameras are JPEG files that need a tenth of it, and stay below that.

## Settings

`.env` holds what the server needs before it starts: addresses and secrets. `env.example` lists all of them with what
happens when they are missing. After a change: `docker compose up -d`. A value that cannot work stops the start, and
`docker compose logs server` says which one and what to write instead.

Everything else has a page in the app, under Operator area > Configuration, and applies at once: who may register, how
large an upload may be, how long things are kept, the first page for visitors, the imprint.

## Your own proxy

With a web server on the machine already, leave our Caddy out. In `.env`:

```sh
COMPOSE_FILE=compose.yaml:compose.proxy.yaml
GELABBER_PUBLIC=https://chat.example.org
```

The server then listens on `127.0.0.1:8080`, or on what `GELABBER_PORT` says. Your proxy has to hand on the `Host`
header, WebSocket connections, and the client's address in `X-Forwarded-For`. In Caddy that is one line:

```
chat.example.org {
	reverse_proxy 127.0.0.1:8080
}
```

The server believes `X-Forwarded-For` only from private addresses. Name your proxy in `GELABBER_PROXIES` when it has a
public one. Limits against abuse count by the client's address: when the log says that a proxy hides its clients,
everybody shares one limit.

Calls do not pass the proxy: their sound and pictures come in on the UDP port 4433 (`GELABBER_CALLS_PORT`). Set
`GELABBER_BIND=0.0.0.0` and open that port, or everybody's calls take the slower way through the website's port. When
the name in `GELABBER_PUBLIC` leads to another machine, such as a CDN, set `GELABBER_CALLS_PUBLIC` to the address of
this one.

## Legal texts

The imprint is made from the fields on the configuration page. Your own texts go into the data folder as
`legal/imprint.de.html`, `legal/privacy.de.html` and `legal/terms.de.html`, and the same with `.en.html`:

```sh
docker compose exec server mkdir -p /data/legal
docker compose exec -T server sh -c 'cat > /data/legal/privacy.de.html' < privacy.html
```

Each file is a piece of HTML that starts with its text, such as `<h2>Who we are</h2><p>…</p>`: the page around it, with
the title, comes from Gelabber. A page appears within a minute after its file and goes with it, as long as "Public pages"
is on under Operator area > Configuration. With one language only, readers of the other one see that text too.

## Notices while the app is closed

Browsers and phones can show notices while Gelabber is closed. That needs a key, made once:

```sh
docker compose run --rm server gelabber push-key
```

Write the line it prints into `.env`, and in `GELABBER_PUSH_CONTACT` an address where the push services reach you, such as
`mailto:you@example.org`. Each person then switches it on in their settings. Another key ends all subscriptions; the devices
sign up again when the app is next opened. The server contacts only the services of Chrome, Firefox, Edge and Safari;
`GELABBER_PUSH_HOSTS` names others. They see when a device gets something, not what it says.

## Backups

The server copies its data once a day while it runs, into the volume `backups`, and keeps the last 14
(`GELABBER_BACKUPS_KEEP`). The folder holds one database for each day, one folder `files` for all of them, because
an upload never changes, and your legal texts as they are now in `legal`. When a backup fails, the operator area and the log say so, and the server tries again after
an hour.

These copies are on the same disk, so they help after a mistake and not after a broken disk. Put them on another one
with `GELABBER_BACKUPS_AT=/mnt/other/gelabber`; that folder has to belong to user 1000. Or make an encrypted file and
take it elsewhere:

```sh
./backup.sh age1… /mnt/other
```

It needs [age](https://age-encryption.org). `age-keygen` makes a key; keep the private half away from the server.
Nothing readable touches a disk on the way.

No backup holds the file `secret`, because it opens the second factors in the database. Keep a copy of it in another
place, such as a password manager. Without it, a server on a new machine cannot check anybody's second factor.

```sh
docker compose exec server cat /data/secret
```

On the new machine put it back as `/data/secret` before the first start.

For a backup at a moment of your choice: `docker compose exec server gelabber backup /backups`.

## Restore

Into an empty installation, or over a broken one. This replaces what is there.

```sh
docker compose stop
docker compose run --rm --no-deps server sh -c 'ls /backups'
docker compose run --rm --no-deps server sh -euc '
    rm -rf /data/gelabber.db* /data/files /data/legal
    cp /backups/gelabber-2026-01-31T040000.db /data/gelabber.db
    cp -R /backups/files /data/files
    [ ! -d /backups/legal ] || cp -R /backups/legal /data/legal'
docker compose up -d
```

The second command shows the names of the databases; take one of them for the `cp`.

From an encrypted file:

```sh
docker compose stop
age -d -i key.txt gelabber-2026-01-31T040000Z.tar.age |
    docker compose run --rm --no-deps -T server sh -euc '
        rm -rf /data/gelabber.db* /data/files /data/legal
        tar -xf - -C /data
        mv /data/gelabber-*.db /data/gelabber.db'
docker compose up -d
```

Try this once on another machine before you need it.

## Update

```sh
git pull
docker compose build
docker compose exec server gelabber backup /backups
docker compose up -d
```

The server brings its database to the new version when it starts. An older server refuses a newer database, so going
back means restoring the backup from before.

To run an image from a registry instead of your own build, name it as `GELABBER_IMAGE` in `.env`. With its digest behind
it, `GELABBER_IMAGE=registry.example/gelabber@sha256:…`, it stays exactly that one until you change the line; then
`docker compose pull` takes the place of `git pull` and the build.

## Numbers over time

Not needed, and off until you want it: Prometheus collects the numbers of the server and of the machine every 15
seconds and keeps them for 15 days, Grafana shows them. In `.env`:

```sh
COMPOSE_FILE=compose.yaml:compose.monitoring.yaml
GELABBER_GRAFANA_PASSWORD=a password of your own
```

The dashboard is at <http://127.0.0.1:3000>, on this machine only: calls and their traffic, requests, limits, processor,
memory, free disk, the size of the database and of the uploads. Whoever reaches the port may look at it without signing
in, and only `admin` with the password changes it. With `compose.proxy.yaml`, add it to the same line.

## When something is wrong

- `docker compose ps` says whether the server is healthy. It counts as healthy when its database and its folder for
  uploads work, which is what `/ready` answers.
- When the disk is full, the server runs on, but messages and uploads fail, `/ready` answers 503, and the operator area
  says so. Make room: `docker system df` shows what Docker holds, and `GELABBER_BACKUPS_KEEP` says how many backups stay.
  The server goes on by itself.
- `docker compose logs server` has one line of JSON for each request, with a reference of 16 digits. When the server
  fails, the person who sees the error sees such a reference too: search the log for it.
- The operator area lists what needs attention, and has the numbers of the last days.
- `/metrics` has the numbers for Prometheus. It answers only inside the network of the containers, never through a proxy.

Found a security hole? Please report it privately: [SECURITY.md](../../SECURITY.md) says how.
