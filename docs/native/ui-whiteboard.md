# Spec: the server's whiteboard (GEL-284, v0.32)

One board per server. Every member opens it, from the overview and from a
voice channel's header; both show the same board. It is kept until someone
with `manage_server` clears it. Routes and frames: protocol-rest-auth §4.10,
protocol-gateway §6.7.

---

## 1. Elements

An element is `{id, author_id, z, revision, kind, data}`. `id` is a UUID the
client makes. Coordinates are whole numbers ("board units", 1 unit = 1 CSS px
at 100 %) from -100000 to 100000; y grows downwards.

| `kind` | `data` | Drawn as |
|---|---|---|
| `pen` | `{color, size, points: [x0, y0, x1, y1, …]}`, 1 to 1000 points | a line through the points, round caps and joins; one point is a dot |
| `note` | `{color, x, y, text}`, 1 to 500 characters, lines allowed | a box from its top left corner, §1.1 |
| `rect` | `{color, size, x, y, w, h}`, `w`, `h` ≥ 1 | the outline, stroke centred on the edge, round joins |
| `arrow` | `{color, size, x, y, x2, y2}` | a line from `x, y` to `x2, y2` with an open head at the end: two lines of `10 + 2 × stroke` units, 30° to either side of the shaft |

- `size`: `s`, `m`, `l`, a stroke of 2, 5 and 12 units.
- `color`: `text` (`--lr-text`), `accent` (`--lr-accent`), `red`, `amber`,
  `green`, `blue`, `violet` (`--lr-role-*`). Every reader sees it in their own
  theme.
- Elements are drawn by ascending `z`, so a later one covers an earlier one.
- A client that meets a `kind` or a value it does not know leaves the element
  out and keeps the rest.

### 1.1 A note

200 units wide. Background `--lr-elevated`, border 1 `--lr-border-strong`,
radius 6, a 4 unit bar in its colour along the left edge. Text 14/20 in
`--lr-text`, inset 14 left, 10 right, 8 top and bottom; it wraps in the box,
long words break. The height follows the text.

## 2. The page

Route `/s/{server}/whiteboard`, in place of the channel, with the rail, the
channel list and the call bar around it. The member list is not shown.

- **Header**, 52 high as a channel's: the icon, "Whiteboard", at the right
  "Leeren" / "Clear" for `manage_server` (asks first), and a close button that
  goes back to where the board was opened from, else to the overview.
- **Board**: the rest of the page, background `--lr-bg`.
- **Tool bar**, a floating group at the bottom centre (`--lr-elevated`, border,
  shadow as other floating bars): the tools, the colours, the three sizes (for
  pen, rectangle and arrow), undo. It wraps on narrow widths.
- **Zoom**, bottom right: −, the value in percent (sets 100 %), +, and "Alles
  zeigen" / "Show all".
- Entry points: a button "Whiteboard" in the bar of the overview and in the
  header of a voice channel.

## 3. Tools

| Tool | Key | Does |
|---|---|---|
| Verschieben / Move | V | drags the view; dragging an own note moves the note |
| Stift / Pen | P | draws; a stroke that reaches 1000 points goes on as a new element from its last point |
| Notiz / Note | N | click: a new note there, being written. Double click or Enter on an own note edits it |
| Rechteck / Rectangle | R | drag |
| Pfeil / Arrow | A | drag |
| Radierer / Eraser | E | removes whole elements it touches: one's own, with `manage_server` everyone's |

- Undo: button and Ctrl/⌘+Z. The last 50 own steps of the open board: undoing
  a new element removes it, undoing an erase puts it back in its old place
  (same `id`), undoing a move or an edit restores what was there. One drag of
  the eraser is one step. Erasing someone else's element cannot be undone. A
  step whose element is gone meanwhile is skipped. "Leeren" empties the list.
- Pan: the move tool, a middle button drag, Space + drag, the wheel (Shift:
  sideways), two fingers. Zoom: Ctrl/⌘ + wheel or pinch around the pointer,
  the zoom buttons, `+` and `-`; 25 to 400 %.
- The board opens with everything on it in view above the bars, at most at
  100 %; an empty one with 0, 0 in the middle of the page. While more of it is
  coming (§4.2) the view takes that in too, until someone presses, moves or
  zooms the board. "Alles zeigen" starts that again.
- Points of a stroke are at least 2 screen px apart.
- Keyboard: "Notiz" with Enter or Space puts a note into the middle of the
  view and writes it. Every note can be focused with Tab in the order of `z`
  and is read as "Notiz von {name}: {text}". On an own one the arrow keys move
  it by 10 units, with Shift by 50, Enter edits, Delete removes. Ctrl+Enter or
  Escape ends the writing; a note left empty is not made, or goes.
- Without the right to write (no `send_messages`, a timeout, rules to accept,
  a waiting period) only the move tool shows, with the reason the composer
  gives in that case.

## 4. Live

- Own changes show at once and are sent as they end (a stroke when the pointer
  lifts). One that the server refuses goes again, with a toast that says why.
- At 5000 elements (`limit`) drawing stops: the tools are off, a notice over the
  tool bar says "Das Whiteboard ist voll. Lösche etwas, um weiterzuzeichnen." /
  "The whiteboard is full. Delete something to go on drawing." Moving, erasing
  and undo go on.
- Cursors of others: an arrow and a pill with their name as shown in the
  server, in a colour from their id (`red`, `amber`, `green`, `blue`, `violet`:
  the first byte of the id modulo 5). A cursor goes with its frame without
  coordinates, or after 30 s without a new one.
- Own cursor: sent while the pointer is over the board, at most every 120 ms,
  the last place always.

### 4.1 The copy of the board

A client keeps `have` (every change up to this revision is in), `floor` and
the elements by id. `n` is a frame's revision.

1. It sends `{"op":"wb","s":…,"on":true}` when the page opens and again after
   every reconnect or `resync`, and `on: false` when the page closes.
2. The answer `{"op":"wb","s":…,"n":N,"on":true}` starts the read: `GET
   /whiteboard?since=have`, again while `more`. Then `have` is `revision`.
3. A page whose `floor` is above the own `floor` while `have` is below it: what
   the client holds is out of date. It drops all elements and takes over the
   `floor`; a page asked with `since=0` is then used as it is, after any other
   it reads again from `since=0`. If `have` is not below it, the client only
   takes over the `floor`.
4. A frame whose `n` is not above both `have` and `floor` is ignored: its
   change is in, or went with a reset. Another one with `set` or `del` is
   applied unless the element is already there with the same or a higher
   `revision` (a removed one counts with the revision of its removal). `have`
   advances over all revisions that came without a hole. A hole that stays for
   300 ms is read as in 2.
5. A frame with `reset` drops everything up to `n`, sets `have` to 0 and
   `floor` to `n`, and reads as in 2.
6. Answers to own requests are applied as in 4 but do not move `have`.

### 4.2 A board of many pages

Both apps show the first page of a read at once. The desktop app shows each
later page as it comes; the web app shows what came since when the board has
twice as many elements or after 2 s.

- While more is coming, a small turning ring stands at the top left, from 400 ms
  on, without words; screen readers hear "Der Rest des Whiteboards wird geladen
  …" / "Loading the rest of the whiteboard…".
- "Leeren" waits for the whole board.
- New elements wait while the board may be full. Each element still to come has
  a revision of its own above `have`, so there is room once the elements held
  plus the newest revision heard of minus `have` are below `limit`.
- A page that fails is asked for again after 3 s. Only when the first one fails
  the page says that the board did not load.
- In the web app, a board that is read from `since=0` again (§4.1, 3) keeps
  showing what it held until that read is done, without what was removed
  meanwhile. After a `reset` nothing stays.
