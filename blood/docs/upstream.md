# Findings for the Blood project

Not reported yet. Each was found on 0.0.20. Most were not tried again on 0.0.21.

| Where | What | Our way around |
|---|---|---|
| `pkg/quic` | one datagram that is too large blocks all later ones | fixed in our copy |
| `pkg/http.h3` | no WebTransport (extended CONNECT) | added in our copy |
| `pkg/quic` | the first retransmission of a handshake waits ngtcp2's default of 1 s, and `TransportConfig` could not change it: on our simulated bad network, connecting took over 3 s in 1 of 65 runs | `TransportConfig.initial_rtt_ms` in our copy |
| `pkg/quic` | a time before the last one (`on_time(now - 1)`) aborts the process inside ngtcp2, without a Blood error | callers keep their clock steady |
| compiler | `assert a == b` for two long `Vec` prints both whole, without the place where they differ | join the differences to a text and compare that with `""` |
| `pkg/ui` | does not compile on Linux as a normal dependency ("GNU-style inline assembly is disabled") | workspace member |
| `pkg/ui` | colour emoji are grey in text runs; 256 pictures per window; no text role for a custom editor | own pictures; patches |
| `pkg/ui` | on Linux, an icon of the kind `Emoji` is drawn as text of one colour, and the colour fonts hold no outlines, so every emoji is an empty box | `gab_desk_emoji` in `host/outside/c/gab_desk_linux.c` draws it from the font, and the window shows it as a picture |
| `pkg/ui` | on Windows, an icon of the kind `Emoji` has one colour | none yet |
| `pkg/ui` | on Linux, the Wayland app id and the X11 class come from the title of the first window, so a launcher entry never matches; the title bar of an X11 window does not learn the theme of `set_theme`; and it calls `wl_proxy_marshal_flags`, which wayland before 1.20 lacks | `third/patches/ui.patch`; `packaging/linux/old-wayland.h` |
| `pkg/ui/app` | in the turn that opens a window, `on_change` reaches the update before the window has a handle to measure text with | `host/window/run.blood` sends the size once more |
| compiler | a `linear struct` that holds only channels cannot be borrowed by a `fork` ("parallel callbacks can only read captures"), each channel alone can | the channels are single parameters |
| compiler | a closure with `needs { ui.WindowHost }` given to a function that forks is refused, also when it runs outside of the `fork` | the `scope` stands in the caller |
| packages | a package that depends on `tls` directly refuses the grants `via ["http", "tls"]` of the workspace: a member with both cannot be written | the grants are gone, each `Dep` names its `caps` |
| compiler | a generic struct that contains itself passes `blood check` and does not link | no such type |
| packages | a workspace member named `http.h3` together with the first-party `http` is refused, although the two share no name | the member is called `h3` |
| `blood map --deps --json` | gives the 25 largest uses only, and neither `skipped` nor anything else says so | `--limit 1000000` in `tools/deps.py` |
| `pkg/bsqlite` | `UPDATE` and `DELETE` do not use every index that a `SELECT` with the same `WHERE` uses, and read the whole table. `CREATE TABLE k(user INTEGER NOT NULL, key TEXT NOT NULL, at_ms INTEGER NOT NULL, PRIMARY KEY(user, key)) WITHOUT ROWID; CREATE INDEX age ON k(at_ms);` with 20,000 rows: `DELETE FROM k WHERE at_ms < 0` read 288 pages, the `SELECT` fewer than 70 | ids first (`store.ids`); `srv/app/scan_tests.blood` finds the rest |
| `pkg/bsqlite` | `ORDER BY` the primary key wins over an index that starts with the column of the `WHERE` and gives the same order. `CREATE TABLE n(id INTEGER PRIMARY KEY, user INTEGER NOT NULL, text TEXT NOT NULL); CREATE INDEX n_user ON n(user, id);` with 2,000 rows of 700 bytes: `SELECT id, text FROM n WHERE user = 1 ORDER BY id DESC LIMIT 100` read 404 pages, with `INDEXED BY n_user` fewer than 70 | `INDEXED BY` |
| compiler | `catch` cannot name all variants of a failure enum at once (`e: sql.Error` is refused), so code that treats them alike lists all 13 | the list, in `srv/app/app.blood` and in the tests' `ask` |
| `blood test` | `std.url.parse` does not run in the VM, so nothing that reads an address can be searched with `--fuzz`: `test "t" (seed: u64, mut t: std.Tape) { assert (try std.url.parse("https://a.b")).is_ok() \|\| t.pick(3) < 4 }` is refused with "host effects require native execution" | `verify.property`, which runs natively |
| compiler | a character that is not ASCII, `c == 'ä'`, is refused with "not_built_yet: construct: malformed", which does not say what is wrong | a named number |
| `pkg/bsqlite` | a `LIMIT` does not stop a search with a condition outside its index: `SELECT id, text FROM messages WHERE room = ? AND pos < ? AND alone = 0 ORDER BY pos DESC LIMIT 50` with an index on `(room, pos)` and 6,600 messages in the room read 2,041 pages, without `alone = 0` fewer than 70 | the condition is applied in Blood, `before` in `srv/post/read.blood` |
| `pkg/bsqlite` | `DELETE` of a row reads the whole of a table that refers to it by its `INTEGER PRIMARY KEY ... REFERENCES ... ON DELETE CASCADE` | such rows are deleted by name |
| `pkg/bsqlite` | `ORDER BY` over a range of the key of a `WITHOUT ROWID` table does not stop at `LIMIT`: with 60,000 rows in `found(room, entry, message, PRIMARY KEY(room, entry, message))`, `SELECT entry FROM found WHERE room = 1 AND entry > 'wort1' AND entry < 'wort~' ORDER BY entry LIMIT 1` read 116 pages, the same without `ORDER BY` 19, and both give the same row | no `ORDER BY` in `srv/search`, and ids with a minus where the newest comes first; its tests notice another order |
| `pkg/bsqlite` | `ON CONFLICT ... DO UPDATE` inside a trigger is refused as a syntax error; SQLite takes it: `CREATE TABLE f(id INTEGER PRIMARY KEY, room INTEGER); CREATE TABLE w(room INTEGER PRIMARY KEY, n INTEGER NOT NULL); CREATE TRIGGER b AFTER INSERT ON f BEGIN INSERT INTO w(room, n) VALUES(NEW.room, 1) ON CONFLICT(room) DO UPDATE SET n = n + 1; END` | `INSERT OR IGNORE`, then `UPDATE` |
| `pkg/bsqlite` | an index that has every column of a query is not enough to answer it: each row is read from the table too, so `SELECT room, SUM(size) FROM files INDEXED BY i GROUP BY room` with `i ON files(room, size)` reads more pages than without the index | sums kept by triggers (`weights` in `srv/operator`) |
