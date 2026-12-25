# The same load on both servers

Measured on 25 December 2026: today's server in Rust (v0.34, commit `2086e0c1a`) and the server in Blood, with the same people, servers,
channels and texts, one after the other, both built for release. Numbers are the median of three runs unless a line says otherwise.

## In short

| | Blood | Rust |
|---|---|---|
| Memory with 1,000 people connected and idle | 323 MB | 594 MB in three processes, and MinIO |
| Processor for these 1,000, idle | 1.4 % of a core | 58 % of a core |
| 50 messages a second to 500 readers: the last reader has it after | 8 ms | 523 ms |
| … and what that costs | 0.4 cores | 6.8 cores |
| 50 messages a second to 500 readers: confirmed after | 5.3 ms | 5.4 ms |
| Messages a second that reach 500 readers within 100 ms | 800 | fewer than 10 |
| Messages a second that reach 5 readers within 100 ms | 1,000 | 750 |
| All 1,000 back after a restart | 1.6 s | 4.3 s |
| Next older page among 100,000 messages | 0.3 ms | 5.4 ms |
| Search with more than 1,000 hits among them | 17 to 21 ms, and nobody else is served meanwhile | 13 to 16 ms |

The Blood server needs less and delivers faster where many people read. The Rust server confirms about as fast at every rate it was
given, is a little faster at a search with many hits, and does not stand still during one.

**Most of this comes from how the servers are built, not from the language.** The Rust server asks Postgres again for each reader
whether they may still read, before each delivery. The Blood server keeps rights in its own memory. A Rust server that did the same would be
measured very differently.

## What was compared, and how

- A Mac with an M5 Pro (18 cores, 64 GB, macOS 27.2). Both servers and the load generator ran in Docker on Colima, in a Linux
  machine with 12 arm64 processors and 12 GB, in containers on one network. On the Mac itself the Rust server would have reached its
  databases through a forwarded port that costs it more than the database does.
- Blood: one process with everything in it. It holds the files of the web client in its memory, about 88 MB of the numbers here.
- Rust: `gelabber-api`, Postgres 19, Redis and MinIO, with the settings of `deploy/compose/compose.yaml`. `VACUUM ANALYZE` ran after the
  people were made, because a server that has been running for a day has these statistics. **Not counted:** the media server
  (22 MB idle, measured on the Mac), nginx with the web client, Caddy and coturn.
- **MinIO's image exists only for x64 and is emulated here.** It is counted by itself: 143 MB and 0.2 % of a core, idle. On an x64
  computer it may need another amount.
- Each reader is connected as the web client is: to all of their servers, and to the channels of the one that is open.
- Rate limits were out of the way through the servers' own settings. Rust: `API_RATE_AUTH_PER_MIN`, `API_RATE_API_PER_MIN`,
  `API_RATE_MSG_PER_MIN`, `API_RATE_WS_FRAMES_PER_MIN`, `API_RATE_WS_PRESENCE_PER_MIN` and `API_RATE_WS_SIG_PER_MIN`, all 0. Blood, by its
  operator: `MessagesPerMinute` 6000 (the most it takes, for each person), `ChangesPerMinute`, `FramesPerMinute` and `SignInsPerMinute` 100000,
  `FramesBurst` 10000. Its limit of 60 searches a minute for each person has no setting, so more people searched.
- Processor time and memory come from each container's cgroup: memory is `anon` and `shmem`, without files that Linux keeps for it.
- The load generator (`tools/load/src`) needed at most 0.8 cores. In the runs that count, on a quiet computer, it was never more than 27 ms
  late with a message.

"Confirmed" is the time from sending until the writer has the answer; "last reader" until the last of the readers has the message.
100 % of a processor is one core.

## Memory and processor time

Idle, everybody connected and in a channel:

| People | Blood | Rust: api + Postgres + Redis | Blood, processor | Rust, processor |
|---|---|---|---|---|
| 6 | 136 MB | 141 + 129 + 7 = 277 MB | 0.9 % | 3.2 % |
| 100 | 176 MB | 162 + 193 + 7 = 362 MB | 0.9 % | 6.1 % |
| 1,000 | 323 MB | 367 + 215 + 12 = 594 MB | 1.4 % | 17 + 38 + 3 = 58 % |

The Rust api's memory for 1,000 people was 243 to 368 MB over the day. Both numbers include what checking the passwords of all these people
left behind: right after a restart, with all 1,000 back, Blood had 171 to 194 MB.

Idle, the Rust server spends its time on asking the database for each connection, at each heartbeat, whether its rights still hold.

At a steady rate (median / 95 % / 99 %, in ms; processor of all processes without MinIO):

| People, readers, messages a second | | Blood | Rust |
|---|---|---|---|
| 6, 6, 20 | confirmed | 2.8 / 3.5 / 5.9 | 7.0 / 13 / 17 |
| | last reader | 2.8 / 3.6 / 5.9 | 11 / 20 / 23 |
| | processor | 5 % | 53 % |
| 100, 5, 20 | confirmed | 2.7 / 3.6 / 5.3 | 8.7 / 14 / 17 |
| | last reader | 2.8 / 3.6 / 5.3 | 13 / 17 / 21 |
| | processor | 5 % | 47 % |
| 100, 50, 20 | confirmed | 3.0 / 4.3 / 7.4 | 5.6 / 7.2 / 7.5 |
| | last reader | 3.3 / 4.4 / 7.8 | 17 / 19 / 22 |
| | processor | 6 % | 150 % |
| 1,000, 5, 50 | confirmed | 3.0 / 3.8 / 7.5 | 4.4 / 5.8 / 8.8 |
| | last reader | 3.0 / 3.9 / 7.5 | 7.1 / 8.8 / 11 |
| | processor | 13 % | 87 % |
| 1,000, 50, 50 | confirmed | 3.8 / 4.7 / 10 | 3.2 / 3.6 / 4.6 |
| | last reader | 4.3 / 5.1 / 11 | 11 / 12 / 13 |
| | processor | 19 % | 290 % |
| 1,000, 500, 50 | confirmed | 5.3 / 8.7 / 11 | 5.4 / 6.1 / 6.4 |
| | last reader | 8.4 / 10 / 13 | 523 / 600 / 703 |
| | processor | 39 % | 680 % |

## The most messages a second

1,000 people connected; each step six seconds long. "Fast" means that of 100 messages 99 were with their last reader within 100 ms.

| Readers | | Blood | Rust |
|---|---|---|---|
| 5 | fast up to | 1,000 (99 % in 13 to 20 ms) | 750 (15 to 17 ms) |
| | more than that | 1,300 to 1,400 get through | about 640 get through |
| 50 | fast up to | 500 in every run, 750 in one of three | 100 (14 ms) |
| | more than that | about 1,050 get through | 250 to 500 with half after 0.3 s and 99 % after 0.7 s; asked for 750, about 300 |
| 500 | fast up to | 800 (41 to 55 ms), that is 400,000 deliveries a second | not at 10, the lowest step: half after 75 ms, 99 % after 110 to 560 ms |
| | more than that | about 1,060 get through | up to 200 with half after 0.4 to 0.7 s; asked for 400, about 150 |

**What limits Blood: one thread.** Everything that touches the database or a connection runs on it. Above the limit, samples of that thread
showed it computing in 58 % of cases and waiting for the disk in 35 %: each command is a transaction with a disk sync of its own. Sure: the
samples and the processor time (57 to 77 % of a core) agree.

**What limits Rust: the same question to Postgres for each reader.** `deliver` (`backend/api/src/gateway/conn.rs`) opens a transaction for each
connection and each bundle of messages and calls `reconcile_access` (`gateway/hub.rs`), which reads memberships and the rights to all open
channels again. One message to 500 readers is 500 of these. Postgres then needs about five cores and the api nearly two. That this
is where the time goes is sure: these queries lead the samples of `pg_stat_activity`, and the code says the same. That the ceiling itself is the
gateway's 10 connections (`API_DB_GATEWAY_CONNECTIONS`) and not the 12 processors is likely, because 4 processors were free, but no run with
another setting proves it. The writer does not feel any of it: the server confirms first and delivers later.

Not explained:

- Blood's processor time does not grow evenly: 44 % at 250 messages a second and 50 % at 1,000, and it confirms faster at 1,000. A
  processor that sleeps less between messages would look like this. It was not examined.
- One step (Blood, 50 readers, 750 a second, run 2) got 498 a second through with the thread busy only 28 % of the time, on a quiet
  computer. The thread waited for something outside of it, probably the disk. It happened once.

## 1,000 people come back after a restart

| | Blood | Rust |
|---|---|---|
| Stops in | 1.6 s | 0.2 s |
| Answers again after | 0.5 s | 0.15 s |
| From then: half are back | 0.8 s | 3.0 s |
| … all are back | 1.6 s | 4.3 s (3.9 to 5.2) |
| … and have loaded their first page | 1.6 s | 5.3 s (4.8 to 6.1) |

Postgres limits the Rust server here too, with four cores in use. Its client spreads the loading over a second on purpose, which is in that number.
Connecting 1,000 people who have just signed in took Blood 1.7 s and Rust 16.5 s, with Postgres at five cores: each arrival is told to
everybody on the same server, and each of these deliveries asks for rights again.

## 100,000 messages in a channel, and 40 servers

In ms, median / 95 %. Other programs used 3 to 6 cores during all of these runs (see below).

| | Blood | Rust |
|---|---|---|
| Next older page | 0.31 / 0.45 | 5.4 / 14 |
| Jump to a message in the middle | 0.33 / 0.51 | 2.9 / 3.7 |
| Search for two words, more than 1,000 hits | 21 / 23 | 16 / 17 |
| Search for one word, more than 1,000 hits | 17 / 18 | 13 / 16 |
| Search for a rare word, 10 hits | 0.4 / 0.6 | 4.2 / 5.3 |
| Sign in | 21 / 25 | 25 / 29 |
| First page for somebody on 40 servers | 2.4 / 2.8 | 183 / 199 |
| Writing the 100,000 messages, 32 people at once (one run) | 841 a second | 406 a second |

- Signing in takes about as long on both because both work through the same password hash (argon2id, 19 MiB, two passes).
- Blood reads pages in its own process; the Rust server asks Postgres for them, which is another process behind a network.
- The first page on 40 servers counts until all lists are there and all 40 servers are followed. The Rust client follows them one after the
  other on its connection, and the server checks the rights again for each: 41 times about 4.5 ms is the time measured. This is read from
  the code and fits the number; it was not measured step by step. Blood sends everything in one answer of 130 KB.
- Both stop counting hits at 1,000. Blood reads each message that has the word, about 20 µs each, on the thread that does everything
  else. **For these 20 ms it serves nobody.** Postgres searches in a process of its own.

## Calls, Blood only

On the Mac itself, over real sockets with made-up voices and pictures (`tools/calls-load.sh`): five people talk, two have a camera on and
one is Live; everybody else listens. Three runs each, quiet computer.

| People | Voice, median / 95 % | Pictures, median / 95 % | Voice made up | Pictures that froze | Processor of the server | Memory |
|---|---|---|---|---|---|---|
| 5 | 71 / 75 ms | 78 / 80 ms | 0 of 1,000 | 0 | 7 % | 11 MB |
| 25 | 71 to 75 / 75 to 84 ms | 78 / 80 ms | at most 1 of 1,000 | 0 | 22 % | 23 MB |
| 50 | 71 to 76 / 75 to 84 ms | 78 / 80 ms | at most 1 of 1,000 | 0 | 27 % | 38 MB |

- The delay is from one person's microphone to another's ear, with the waiting on purpose that evens out a network. It has no sound
  device and no real network in it.
- This is the relay in a program of its own (`calls.main`), not the whole server. Only the five who talk received pictures: the others are
  silent listeners, so this does not show what 50 viewers of a Live cost.
- One generator is late from about 15 people on, so 25 and 50 people came from three and six programs. None was late in these runs.
- **Rust is not compared.** Its media server has integration tests and no load tool, and one that speaks WebRTC would have to be written first.

## The desktop program at rest, Blood only

Without a visible window, sound or camera (`tools/load/desk.py`, which runs the program on a pretended machine). Three runs, quiet computer:

| | Processor | Memory |
|---|---|---|
| At the sign-in | 0.3 % | 139 MB |
| In a channel with 50 messages | 0.8 % | 154 MB |
| Alone in a call | 5.2 % | 235 MB, once 168 MB |

This is the program's own work without what macOS needs to show a window. Today's desktop program was not built or measured.

## Repaired on the way

- **A search with the oldest first left hits out.** With a little over 1,000 hits left it found 11 of 32. It now finds all of them.
- **A search for two words read each message that has one of them.** It now compares the two lists of the index first. With 30,000 messages,
  before and after twice each on a quiet computer: 44 ms before and 17 ms after. One word took 15.5 ms both times.

Described only, because they change more than a repair should:

- **Several commands in one disk sync.** At the limit the thread waits for the disk in about a third of the time, so this can win at most
  about half as many messages again. One failed command must then not take the others with it.
- **Search on a thread of its own**, with its own connection to the database. A search would not become faster, but nobody would wait for it.

## Which runs had other work on the computer

`others_cpu_percent` in each line of the results is what the Mac did besides Docker. Everything below 1.5 cores counts as quiet here.

| Runs | Other work |
|---|---|
| 1,000 people, runs 1 and 2 of both | quiet |
| 1,000 people, run 3, Blood | quiet, except 50 readers at 250 (1.7 cores) and the last steps: 5 readers at 2,000 (5.1 cores), 50 at 750 and 1,000 (2.2), 500 at 800 (2.0) |
| 1,000 people, run 3, Rust | 2 to 6 cores at 5 readers from 500, 50 readers at 25 and 250, 500 readers at 25, and at the restart |
| 6 and 100 people, run 1 | Blood up to 4 cores, Rust quiet but for the connecting |
| 6 and 100 people, run 2 | Blood 5 to 9.5 cores, Rust 2.4 to 8.4 |
| 6 and 100 people, run 3 | quiet but for the connecting |
| 100,000 messages and 40 servers, all runs | Blood 2.7 to 4.6 cores, Rust 3.9 to 5.8, once 12.8 at the sign-in |
| Search before and after, calls, desktop | quiet |

The Rust server suffers more from it because it needs six cores where Blood needs one. That is why "the most messages a second" goes by the
quiet runs. The differences between the servers are many times larger than what the other work changed, with one exception: the search with
many hits, where Rust is faster by 4 to 5 ms although it had more work beside it.

Runs that something disturbed were repeated, and the repeat counts. The first series does not count for Rust at all: the generator had
connected each reader to more channels than the web client does.

## Not measured

- An x64 computer, a real network between people and server, and a disk that syncs more slowly than this one (0.06 ms). Blood writes one
  message after the other, so a slow disk lowers its limit directly.
- Calls and the desktop program of the Rust version, and a desktop program with a real window.
- Uploads and pictures under load, and more than 1,000 people.
- Whether the Rust server gets faster with more connections to Postgres.

## How to measure again

```sh
tools/image.sh                                      # the Blood server and its web client for Linux
tools/load/linux.sh ~/load-linux ~/rust-checkout    # the generator, the Rust api and the Blood program
export LINUX=~/load-linux LOAD_OUT=~/load.jsonl
tools/load/series.sh 1 2 3                          # memory, steady rate, the most, restart: about 15 minutes for each number
tools/load/series.sh history                        # 100,000 messages and 40 servers
tools/load/table.py ~/load.jsonl

tools/build.sh calls.main
CROWDS="10 10" tools/calls-load.sh --people 5 --talking 5 --cameras 2 --live 1 --seconds 12
tools/build.sh gelabber.main && tools/build.sh tools.ride.main && tools/load/desk.py 15
```

`tools/load/run.py` measures single parts and says which there are.
