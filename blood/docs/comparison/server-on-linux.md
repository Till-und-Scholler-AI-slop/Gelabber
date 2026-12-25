# The server on Linux: size, start and memory

Measured on 25 December 2026 with the image `gelabber:latest` that `tools/image.sh` builds, in Docker 29 on Colima: a Linux
machine with 12 arm64 processors and 24 GB of memory on a Mac. Other builds ran on the same computer all the time, so times
are longer than on a quiet one. Memory and sizes do not depend on that.

It is one container: the database, the uploads, the queue of jobs and the relay for calls are inside the server. Caddy
for HTTPS comes on top, with an image of its own; it is not in these numbers.

## Size

| | |
|---|---|
| The image on disk | 236 MB |
| … to download, packed | 58 MB |
| Debian with the certificates | 115 MB |
| The web client | 41 MB |
| The server's program | 22 MB |

From `docker images`, `docker save gelabber | gzip | wc -c` and `docker history`. The rest of the 236 MB is the
same files a second time, packed, because Docker 29 keeps both and counts both.

## Build

4 minutes 43 seconds from nothing, with up to 4.7 GB of memory (`memory.peak` of the build's containers).

## Start

From `docker run` until `/ready` answers, asked every 20 ms, with 512 MB and one processor:

| | Quiet moment | Computer busy |
|---|---|---|
| First start: it makes the database with all tables | 1.9 to 2.1 s | 3.0 s |
| Later starts | 0.8 s | 1.2 s |
| After `docker kill`, with 700 messages | | 6.0 s |

`docker stop` took 0.6 to 1.8 s, with status 0. Everything that the server had confirmed was there afterwards, once: 366
messages after the stop and 694 after the kill, written by six people while it happened.

## Memory

Read from the container: `anon` in `memory.stat` is what the program holds itself, `memory.current` counts the files that Linux
keeps in memory for it as well and gives back when somebody else needs the room, `memory.peak` is the most there ever was.

HOUR

## With 512 MB and one processor

- A call of two browsers with camera and Live, a forum, 110 messages, a bot and a restart in the middle (`MEMORY=512m CPUS=1
  tools/image-live.sh udp`): at most 102 MB.
- Four pictures of 66 million points at once: at most 109 MB. They are too large to be opened with this
  limit, so they stay as they are, without smaller versions.
- Nine pictures of 27 million points at once (JPEG, PNG and WebP): at most 335 MB. They are opened one after the other.

Without a limit the server takes up to half of the machine's memory for pictures, at most 2 GB, and gives it back. One picture
of 66 million points then takes, on top of the 95 MB at rest:

| JPEG | PNG, lossy WebP | GIF | JPEG that comes in steps | PNG in steps | Lossless WebP |
|---|---|---|---|---|---|
| 29 MB | 277 MB | 345 MB | 403 MB | 463 MB | 526 MB |

## How to measure again

`node tools/image-use.mjs 512m 1` for start, stop and pictures; the same with `MINUTES=60` in front for the memory in use;
`tools/image-live.sh udp` for the call.
