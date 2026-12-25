# The look

Everybody who builds a screen follows this document, so that the screens come out as one app. It keeps the identity the
owners decided (`PRODUCT.md`, Brand Commitments): server rail, sidebar, optional pane on the right, call bar; dark by
default with an amber accent; themes; German and English. Inside that it changes structure, states, density and phone
use.

Rules that hold everywhere:

- A view says what a thing **is** and names a part from section 2. It never sets a colour, a size or a distance itself.
  A value that is not a token here is a bug in the screen or a gap in this document; tell the owner of `kit` instead of
  inventing one.
- The browser (DOM and CSS) and the desktop (`pkg/ui`) draw the same parts. So a part uses only what both can do: a
  fill, one border of one colour and width on all sides, a radius, one soft shadow straight down, opacity, a fade and a
  short rise. A line on one side is a box of its own, 1 high or wide. No blur behind things, no gradient unless the
  theme has one, no shadow in a colour.
- Nothing shows on hover alone. What the pointer reveals, the keyboard and a finger reach too.
- Colour never carries a meaning alone. Each state below also has a shape, an icon or a word.
- Mockups, dark and light, as pages in `look/` and pictures in `look/shots/`: `signin`, `conversation`, `call`,
  `settings`, `server-settings`, `search`, `phone-conversation`, `phone-call`. They are drawn with `look/tokens.css` and
  `look/parts.css`, which hold exactly the values below, and are opened with `?theme=light` for light. `look/shots.mjs`
  takes the pictures again.

## 1 Tokens

`kit` holds the tokens as one value that changes at run time. Names are the same in Blood, in CSS (`--lr-<name>`) and
here. Sizes are points: CSS px on the web, logical points on the desktop, both times the interface size the person chose
(100 %, 112.5 %, 125 %).

### 1.1 Colours by meaning

`node look/derive.mjs` computes the values of this table from the eight colours of a theme and fails when a pair is
under its WCAG 2 ratio.

| Token | Dark | Light | For | Lowest contrast (dark / light) |
|---|---|---|---|---|
| `bg` | `#17191a` | `#f8f5f0` | the conversation and every page |  |
| `panel` | `#1d2021` | `#f4f0e9` | sidebar, side pane, user panel, call bar |  |
| `rail` | `#131617` | `#eee9e1` | server rail |  |
| `field` | `#272b2d` | `#ece7df` | fields, code, chips, skeletons, the track of a switch that is off |  |
| `raised` | `#2a2c2d` | `#fcfbf9` | menus, popovers, dialogs, toasts, tooltips, cards |  |
| `hover` | `#2e3131` | `#e3e0da` | a row or quiet button under the pointer |  |
| `pressed` | `#3a3d3e` | `#d7d4ce` | the same while pressed |  |
| `selected` | `#443b2a` | `#f2e3c9` | the current row, tab or choice |  |
| `tint-accent` | `#312c21` | `#f6ecda` | a message that mentions you, a notice |  |
| `tint-danger` | `#311e1e` | `#f0dfda` | an error notice, a call control that is off |  |
| `tint-live` | `#332522` | `#f5e3d8` | the Live notice |  |
| `text` | `#eef0ee` | `#252829` | names, message text, values | 9.6 on selected / 11.3 on hover (needs 4.5) |
| `muted` | `#a4abb1` | `#565d64` | times, hints, placeholders, rows that are not current, icons | 4.7 on selected / 5.1 on hover (needs 4.5) |
| `disabled` | `#5e6266` | `#a7a9aa` | text and icon of a disabled control (no ratio asked) |  |
| `accent`, `on-accent` | `#f3b752`, `#111111` | `#e8a638`, `#111111` | main button, switch that is on, unread badge, selected mark; and the text or icon on it | on-accent 10.5 / 8.9 (needs 4.5). `accent` is never alone: it holds text or an icon |
| `accent-text` | `#f3b752` | `#745623` | links, mentions, the current tab's text, accent icons | 6.1 on selected / 5.4 on selected (needs 4.5) |
| `focus` | `#f3b752` | `#ac7c2d` | the focus ring | 7.8 on raised / 3.0 on field (needs 3) |
| `danger`, `on-danger` | `#8f302d`, `#ffffff` | `#b33b38`, `#ffffff` | the button that destroys or leaves; and the text on it | on-danger 8.0 / 5.8 (needs 4.5) |
| `danger-text` | `#f39b98` | `#a12b29` | error text, destructive menu items, muted microphone | 6.2 on hover / 5.5 on hover (needs 4.5) |
| `success-text` | `#85d69b` | `#24683c` | "saved", "connected", a passed check | 8.1 on raised / 5.9 on panel (needs 4.5) |
| `warning-text` | `#d8a657` | `#75561d` | a warning that blocks nothing | 6.4 on raised / 6.0 on panel (needs 4.5) |
| `live`, `on-live` | `#ff7b5c`, `#111111` | `#db5b24`, `#111111` | the LIVE chip, the ring of a tile that is live; and the text on it | live 6.4 / 3.3 on panel (needs 3); on-live 7.4 / 5.0 (needs 4.5) |
| `live-text` | `#ff8264` | `#96421e` | "live" as text or icon | 6.0 on tint-live / 5.4 on tint-live (needs 4.5) |
| `online` | `#85d69b` | `#287a45` | presence online, speaking ring, voice level | 9.4 on panel / 4.4 on rail (needs 3) |
| `idle` | `#d8a657` | `#a27e44` | presence away | 7.4 on panel / 3.3 on panel (needs 3) |
| `busy` | `#e5625e` | `#c0392f` | presence do not disturb | 4.9 on panel / 4.8 on panel (needs 3) |
| `offline` | `#81878b` | `#808488` | presence offline (a ring) | 4.5 on panel / 3.3 on panel (needs 3) |
| `line` | `#2c3032` | `#dcd6cc` | separators between panes and rows (decoration, no ratio) |  |
| `outline` | `#737677` | `#86837e` | the edge of a field, checkbox, quiet button and off switch | 3.1 on raised / 3.1 on field (needs 3) |
| `media`, `on-media` | `#0b0c0d`, `#ffffff` | `#0b0c0d`, `#ffffff` | behind video and pictures, in both modes; names and icons on it | 19.6 (needs 4.5) |
| `scrim` | `rgba(9,12,13,.72)` | `rgba(37,40,41,.45)` | behind a dialog or a sheet |  |
| `tile-1`…`tile-8` | `#634336` `#635636` `#4e6336` `#366349` `#365d63` `#364963` `#433663` `#633653` | `#ead2c8` `#eae0c8` `#daeac8` `#c8ead6` `#c8e5ea` `#c8d6ea` `#d2c8ea` `#eac8dd` | behind the letters of a person or server without a picture | text ≥ 4.5 |

There are two levels of text, `text` and `muted`, and no third. A role colour or a server's accent is a colour somebody
chose: before it is drawn as text it goes through `ensure` (below) against the surface it stands on.

### 1.2 How a theme derives from eight colours

A theme is `background, panel, surface, rail, text, muted, accent, border`, a mode (dark or light) and a style (clear,
soft, terminal). That is the file format of today's 17 presets and of people's own themes, and it stays. Everything else
is computed, in this order:

```
mix(a, b, t)        each sRGB channel a·(1−t) + b·t, rounded.   ink(c)  #ffffff or #111111, whichever has more contrast on c
ensure(c, on, r)    c if it has ratio r on every colour in `on`; else c moved towards white or #111111 (whichever
                    reads better on `on`) in steps of 1 % until it has

bg = background   panel = panel   rail = rail   field = surface   line = border
raised      dark: mix(panel, text, .06)      light: mix(background, #ffffff, .6)
hover       mix(panel, text, .08)            pressed  mix(panel, text, .14)
selected    mix(panel, accent, .18)          tint-accent  mix(background, accent, .12)
tint-danger mix(background, danger, dark .22 / light .12)    tint-live  mix(background, live, .12)
plain = [bg, panel, rail, field, raised]     all = plain + hover, pressed, selected, the three tints
text        ensure(text, all, 4.5)           muted    ensure(muted, all, 4.5)       disabled  mix(muted, background, .5)
on-accent   ink(accent)      accent-text  ensure(accent, all, 4.5)      focus  ensure(accent, plain, 3)
outline     ensure(mix(border, text, .35), plain, 3)
fixed starts, dark / light, each then through ensure on `all` at 4.5 (text) or on `plain` at 3 (fills):
  danger #8f302d / #b33b38 (kept as it is)   danger-text #f39b98 / #a12b29
  success-text, online #85d69b / #287a45     warning-text #d8a657 / #8a6420   idle #d8a657 / #a27e44
  live, live-text #ff7b5c / #db5b24          busy #e5625e / #c0392f           offline mix(muted, background, .25)
tile-n      hsl(hue n, dark .30 .30 / light .45 .85), mixed 5 % at a time towards background until `text` has 4.5; hues 18 42 88 145 188 214 258 322
```

A high-contrast theme asks 7 where the table says 4.5 and 4.5 where it says 3. The saturation setting scales every
colour before `ensure` runs. A theme with a gradient keeps `bg` or `panel` as the first colour and both ends count as
surfaces for `ensure`. `look/derive.mjs` is this rule as a program; the Blood version in `kit` must give the same values
(test it against `look/tokens.css`).

### 1.3 Type

One family: Inter (variable on the web; instances 400, 500, 600, 700 on the desktop). Code uses the system's monospace
on the web and a shipped file on the desktop, at 0.9 of the size around it. The terminal style sets the monospace
everywhere. Line heights are multiples of 2 so both back ends put text on the same rows.

| Token | Size / line | Weight | For |
|---|---|---|---|
| `caps` | 11 / 16 | 600, upper case, spaced 0.06 em | headings of groups inside a list (categories, member groups), nothing else |
| `small` | 12 / 16 | 400 | times, hints under fields, counts; 700 inside a badge |
| `label` | 13 / 20 | 500 | buttons, tabs, menu items, field labels, tooltips, chips |
| `body` | 14 / 20 | 400 | rows, descriptions, dialog text, field text |
| `read` | 15 / 22 | 400 | message text and the composer |
| `head` | 16 / 24 | 600 | pane header, dialog title, section title |
| `title` | 20 / 28 | 600 | title of a page (a settings page, an empty state) |
| `display` | 28 / 36 | 700 | sign-in, set-up and error pages only |

Emphasis inside any of them is weight 600. A name that is unread is 600, read 400. Numbers that change (counters,
timers, levels) use tabular figures. A field on a touch device is at least 16 so that the phone does not zoom. Text that
can be long ends in "…" on one line or wraps; a view says which, and a cut text is whole in its tooltip.

### 1.4 Space, sizes, radius, border, elevation, motion

| Token | Value |
|---|---|
| `space-1 … space-8` | 2, 4, 8, 12, 16, 24, 32, 48. Inside a part 2–8, between parts 12–16, between groups 24–32, around a page 32–48 |
| `control-sm / md / lg` | 28 / 36 / 44 high. `md` is the default. Under a finger every target is at least 44 × 44, the visible part may stay smaller |
| `icon-sm / md / lg`, `avatar` | 16 (in rows and small controls) / 20 (buttons, headers) / 24 (rail, call bar). One outline set, 2 wide at 24, round ends, in `kit` as paths. Never a letter or an emoji as an icon. `avatar`: 16 (inline), 24 (person in a voice channel), 32 (rows), 40 (message), 80 (profile) |

| `row` by density | list row 28 / 32 / 36, person row 36 / 40 / 44 (compact / comfortable / roomy; comfortable is the default; text and avatars keep their size) |
| `rail`, `sidebar`, `side` | 64 wide with tiles of 44; 240 wide; 280 wide, drag 240–420, kept per device |
| `header`, `bar`, `page` | 48 high; 56 high (user panel and call bar); a page of forms is at most 720 wide, text at most 640 |
| `radius-sm / md / lg / xl / full` | clear 4 / 6 / 10 / 14, soft 6 / 10 / 14 / 20, terminal 1 / 2 / 2 / 3; full is half the height. sm: chips, badges, code, checkbox. md: buttons, fields, rows. lg: menus, popovers, cards, toasts, call tiles, pictures. xl: dialogs, sheets. Avatars are circles, server tiles `lg` |
| `border` | 1, inside the box. `line` between panes and around cards, `outline` around what can be pressed or filled in |
| `shadow-1`, `shadow-2` | 0 8 24 black at .32 (dark) / .12 (light): menus, popovers, tooltips, toasts. 0 16 48 black at .50 / .18: dialogs and sheets, always over `scrim` |
| `dur-fast / base / slow`, `ease` | 100 / 160 / 240 ms. fast: colour under pointer and press. base: menus, popovers, switches, tabs. slow: dialogs, sheets, panes. Leaving takes three quarters of entering. cubic-bezier(0.2, 0.8, 0.2, 1) to enter, (0.4, 0, 1, 1) to leave |

Elevation has three levels and no more: flat (panes, separated by `line`), `raised` with `shadow-1`, `raised` with
`shadow-2` over `scrim`. A card inside a card does not exist. Motion says that a state changed, nothing else. Something
that appears fades in and rises 4; something that leaves fades. Nothing bounces, nothing moves while a page loads. With
reduced motion every duration is 0 and nothing rises; a spinner stands still and the word beside it says what happens.

## 2 Parts

A part is a function in `kit`. If a screen needs something that is not here, it is built in `kit` and added here first.
All of them stand on the page `/parts` (`app/parts`), and section 9 of the handbook says how to use them.

### 2.1 States, for every part

| State | Look | Rule |
|---|---|---|
| hover | quiet parts: fill `hover`. Filled parts: the fill mixed 8 % towards its `on-` colour | pointer only; never the only way to find an action |
| focus | ring 2 wide in `focus`, 2 away from the part, same radius | only when the keyboard moved the focus; never switched off; never hidden by a neighbour |
| pressed | quiet: `pressed`. Filled: mixed 16 % | no change of size |
| selected | fill `selected`, text `text` at 600, plus the part's own mark | told to the screen reader as selected, current or checked |
| disabled | text and icon `disabled`, fill and border unchanged, no hover | stays in the tab order when a tooltip says why it is off; a thing a person may never use is not shown at all |
| busy | a spinner 16 takes the place of the icon, the label changes ("Speichern…"), width stays | the part ignores more presses; the screen reader hears the new label |
| error | border `danger-text`, an icon and a sentence in `danger-text` under the part | the sentence says what is wrong and what to do; focus goes to the first part in error |

Keys that are the same everywhere: Tab and Shift+Tab move between parts; arrow keys move inside a list, a menu, tabs and
a group of choices (the group is one Tab stop); Enter and Space press; Escape goes one step back (section 3.4); F6 moves
between rail, sidebar, conversation, side pane and call bar. Every part has a name for the screen reader; an icon
without words gets its name from `label` and shows the same words as its tooltip.

### 2.2 Button

Kinds: **main** (fill `accent`, text `on-accent`; one per screen or dialog, the thing people came to do), **quiet** (no
fill, border `outline`, text `text`; everything else), **bare** (no fill, no border, text `muted`, hover `hover`; in
toolbars and rows), **danger** (fill `danger`, text `on-danger`; only the last step of deleting or leaving, never beside
a second danger button). Sizes `sm`, `md`, `lg`; padding 12 left and right (8 for `sm`); `label` type; icon `md` (16 in
`sm`) 8 before the words. An icon button is square, bare, with a tooltip. Width follows the words; buttons in a row are
8 apart, the main one last (right, or bottom on a phone where it is full width). Keys: Enter, Space. Says: the label,
"button", and "dimmed" with the reason when disabled.

### 2.3 Field

Label above in `label` type, 4 apart; the box `control-md` high, fill `field`, border `outline`, radius `md`, padding
12, text `body`; a hint or the error below in `small`, 4 apart. Placeholder in `muted` and never the only label.
Variants: one line, several lines (grows to 8 lines, then scrolls), secret (with a bare eye button "Passwort zeigen"),
search (icon before, a bare "Leeren" button once there is text), number, date and time (typed, with a picker popover),
code (six boxes for a sign-in code, pasted as one). A counter "182 / 200" appears in `small` from 80 % of a limit and
turns `danger-text` over it. Focus: border becomes `focus` 2 wide, no outer ring. Read-only: no border, text can be
selected. Says: label, kind, value, "required", then hint or error.

### 2.4 Switch, checkbox, choice, slider, select

- **Switch**, a setting that works at once: track 36 × 20, off `field` with `outline`, on `accent`; knob 16, `text` when
  off and `on-accent` when on, with a check drawn in the track when on. The whole row (label left, switch right, hint
  below the label) is the target. Says "switch, on/off".
- **Checkbox**, one of several things to tick before a button applies them: 18 × 18, radius `sm`, `outline`; ticked:
  fill `accent` with a check in `on-accent`; "some of them": a dash.
- **Choice** (radio), one of up to five visible options: circle 18, a dot of 8 in `accent-text` when chosen. More than
  five, or little room: **select**, a field that opens a menu and shows the chosen row; it can be typed into to find a
  row.
- **Slider**: track 4 high in `outline`, the filled part `accent-text`, knob 16 in `text` with the target 44; the value
  stands beside it as a number with its unit. Keys: arrows one step, Shift with arrows ten, Home and End the ends. Says:
  label, value with unit.

### 2.5 Menu and popover

A menu is a list of actions on `raised` with `shadow-1`, radius `lg`, padding 4, 200–320 wide. An item is a row
`control-sm` high (44 under a finger), radius `md`, icon 16 then words in `label`, a shortcut or a chevron right in
`muted`. Groups are parted by a `line` with 4 above and below. Destructive items stand last, in `danger-text`. An item a
person may not use is not shown. A menu opens under its button or at the pointer, stays inside the window, and on a
phone becomes a sheet (2.6). The same menu opens from the "…" button, the right mouse button, a long press and the menu
key. Keys: arrows, Home, End, letters jump, Enter presses, Escape closes and returns the focus to where it was. Says
"menu", then each item with its position.

A popover is the same box with free content (a profile card, the emoji picker, a date picker), at most 420 wide; it
closes on Escape or a press outside, and never holds a second popover: the next step replaces its content and gets a
back button.

### 2.6 Dialog and sheet

A dialog interrupts: it is for a decision that cannot be undone, or a short form of at most five fields that makes one
thing. Everything longer is a page (section 3). On `scrim`, box `raised` with `shadow-2`, radius `xl`, 440 wide (560 for
a form with a preview), padding 24; title in `head`, then text in `body`, then the buttons right-aligned with 24 above:
quiet "Abbrechen" first, the main or danger button last, named by what it does ("Kanal löschen", never "OK"). Deleting
something with content names it in the title and says what goes with it. On a phone a dialog is a **sheet**: it rises
from the bottom, full width, radius `xl` at the top, buttons full width with the main one on top. Keys: focus starts on
the first field, or on "Abbrechen" when the dialog destroys; Tab stays inside; Escape and a press on the scrim cancel,
except while it is busy; unsaved text asks once. Says: "dialog", title, then the text.

### 2.7 List and row

Every list in the app is this part: channels, conversations, members, settings sections, search results, sessions,
roles. A row is `row` high, radius `md`, 8 from the pane's edges, padding 8: leading icon 16 or avatar, the name in
`body` (one line, cut with "…"), then on the right at most two things: a badge, a state icon, or bare buttons that show
on hover and focus and always under a finger. A second line in `small` `muted` makes the row a person row. A group
heading is `caps` `muted`, 16 above and 4 below, and folds when pressed (a chevron shows which way). States: current
`selected`; unread: name `text` 600 and a dot 6 in `accent` at the row's left edge; muted: name `disabled`. Reordering:
drag with the pointer, and always "Nach oben", "Nach unten" and "Verschieben nach…" in the row's menu. Long lists draw
only what is in sight; a list that still loads shows skeleton rows in its own row height. Keys: arrows, Home, End, Enter
opens, the menu key opens the menu, Right and Left fold and unfold a group. Says: name, kind ("text channel"),
"current", unread ("3 new, 1 mention"), position.

### 2.8 Tabs

Tabs change what one pane shows, without leaving the place: a row `control-md` high, each tab words in `label`, `muted`
at rest, `text` on hover, the current one `accent-text` with a line 2 high in `accent-text` under it; a `line` under the
whole row. A count stands after the words in `small`. When they do not fit they scroll sideways; never two rows.
Sections of settings are not tabs but a list in the sidebar (section 3). Keys: arrows change the tab at once, Home, End.
Says "tab, 2 of 4, selected".

### 2.9 Avatar and presence

A circle with the picture, or the first letter (two for a server) in `label` 600 on the `tile-n` that the id picks.
Presence sits at the lower right from size 24 up, 10 across (8 at size 24, 16 at 80), with a ring of 2 in the colour of
the surface behind. Each state has its own shape: online a filled circle in `online`; away a crescent in `idle`; do not
disturb a circle in `busy` with a bar across; offline a ring in `offline`. Speaking: a ring 2 wide in `online` around
the avatar, 2 away. Says: the name and the presence in words ("Lena, abwesend"); in a row that already says the name,
only the presence.

What a person chose for their look (`kit/art.blood`) shares the room of the avatar and never makes a row larger:

- **Frame of the picture**: a ring or a glow in their accent colour, a rainbow, or a line with two gold stars. Below 32
  every frame is a plain ring. It stands still, everywhere.
- **Name**: normal, italic, bold or light, in one of the first eight role colours. The colour of a role comes first.
- **Card**: a line, a double line or a gradient on its edge; at most a fifth of the accent colour as its ground, less
  where the text would fall below 4.5 to 1 and none in a theme with high contrast; shimmer, stars or confetti over the
  banner. That effect is the one motion that decorates: it plays once when the card opens, under 3 s, then rests as a
  still picture, which is all that reduced motion shows. It never covers the picture or text.

### 2.10 Badge, chip, tooltip, toast, notice

- **Badge**: a count on `accent` in `on-accent`, `small` 700, 18 high, at least 18 wide, radius full, "99+" above 99. A
  count means mentions or direct messages; plain unread is the dot of 2.7. The **LIVE** chip is the same shape on `live`
  in `on-live`. Says its number and what it counts.
- **Chip**: a small fact or filter, 24 high, fill `field`, `label` type, radius `sm`; a chip that can be removed has a
  bare "×" button with a name ("Rolle Moderator entfernen"). A chip that can be chosen has the
  `outline` of a control.
- **Tooltip**: `raised`, `shadow-1`, radius `md`, padding 4 × 8, `label` type, at most 240 wide, shows 500 ms after
  hover and at once on keyboard focus, never under a finger, never holds a control. It repeats the part's name, plus the
  shortcut in `muted`.
- **Toast**: tells what just happened when the place where it happened is gone ("Nachricht gelöscht", "Rückgängig").
  `raised`, `shadow-1`, radius `lg`, padding 12 × 16, `body` type, one button at most; bottom centre, 24 above the bar,
  on a phone above the composer; leaves after 5 s (10 s with a button), stays while hovered or focused; at most three.
  An error that needs an answer is never a toast. Says its text politely, errors at once.
- **Notice**: a state that lasts, inside the pane it belongs to, above the content: a row with an icon 16, a sentence in
  `body` and at most one button, on `tint-accent`, `tint-danger` or `tint-live`, radius `md` when it stands in a page,
  none when it spans a pane ("Keine Verbindung. Neuer Versuch in 5 s", "Erneut verbinden").

### 2.11 Message row

Avatar 40 at the left, 16 from the edge; then name in `body` 600 (in the role's colour after `ensure`), time in `small`
`muted`, and the text below in `read`; 16 to the right edge. Messages of one person within 7 minutes join: no avatar and
name, 2 apart, the time shows in the avatar's column on hover and focus. Groups are 16 apart. Text is at most 720 wide;
pictures and embeds at most 480. A reply shows one line above: a bare button with avatar 16, name and the start of the
answered text in `small` `muted`. Marks after the text in `small` `muted`: "(bearbeitet)", a pin icon. States: hover
`hover` across the pane; mentions you: fill `tint-accent`; being edited: the composer takes the row's place; sending:
text `muted`; failed: a line below in `danger-text` with "Erneut senden" and "Verwerfen"; deleted by a moderator or
blocked: one `muted` line that can be opened. Actions: a bar of at most four bare buttons (react, reply, the one most
likely for this row, "…") appears at the top right on hover and focus; the full list is the menu of 2.5; under a finger
a long press opens it as a sheet, and a swipe to the left replies. A day changes with a centred date in `small` on a
`line`; unread starts at a `line` in `accent-text` with "Neu". Keys: arrows move between messages when the feed has the
focus, Enter opens the menu, E edits, R replies, Delete asks to delete. Says: name, time in words, text, then marks and
reactions ("2 reactions: thumbs up 2").

### 2.12 Composer

One box at the bottom of the conversation, 16 from the edges and the bottom: fill `field`, border `outline`, radius
`lg`, at least `control-lg` high, text `read`, growing to half the pane. Left a bare "Anhängen" button, right "Emoji"
and "Senden" as an icon button: bare and `disabled` while there is nothing to send, the main button once there is. Above
the text, inside the same box and parted by a `line`: the reply or edit strip ("Antwort an Mira", "×"), then attachments
as tiles 96 high with name, size, a bar for progress and "×". Suggestions for "@", "#", ":" and "/" are a menu above the
box. Typing people stand in `small` `muted` in the 20 under the box, which is always kept free. When writing is not
allowed the box is replaced by one `muted` sentence that says why ("Du darfst in diesem Kanal nicht schreiben."). Keys:
Enter sends, Shift+Enter breaks the line (on a phone Enter breaks and the button sends), Up in an empty box edits your
last message, Escape leaves reply or edit, Tab takes a suggestion. Says: "Nachricht an #allgemein, edit text, several
lines".

### 2.13 Attachment, picture, embed, reaction

A picture is drawn at its own shape, at most 480 × 360, radius `lg`, on `field` until it loads; several form a grid of
up to 2 × 2 with "+3" on the last. Pressed, it opens the viewer (a page on `media`). A file is a card: `line`, radius
`lg`, padding 12, icon by kind, name in `body` 600, size in `small`, a bare download button. Sound and video have play,
a slider and the time. A link preview is a card with site, title, text and a picture at the right. A spoiler is covered
by `field` with the word "Spoiler" and opens on press. Failed or removed: the card stays with the reason in `muted` and,
if it helps, "Erneut laden". Says: kind, name, size; a picture says its description, or "Bild ohne Beschreibung".

**Reactions** stand under the message, 4 apart: chips 24 high (32 under a finger), radius full, fill `field`, emoji 16
and the count in `small`. Yours: fill `selected`, border `accent-text`, count 600. The last chip is a bare "+" that
opens the picker. Hover and long press show who reacted. Says "thumbs up, 2 reactions, you reacted, toggle button".

### 2.14 Call tile

A tile shows one person or one stream at 16:9, radius `lg`, on `media` (a stream) or on the person's `tile-n` with
avatar 80 (no picture). Bottom left a label on `media` at 60 % opacity: state icon 16 and the name in `label`
`on-media`. Top right, for streams, the LIVE chip and what is sent ("1080p 60"). States: speaking: border 2 in `online`;
muted: a struck microphone in `danger-text` before the name; deafened: struck headphones; live and not watched: a still
picture with the main button "Zuschauen"; loading: the label and a spinner; lost connection: icon and "Verbindung
unterbrochen" on the tile; pinned: a pin in the label. Hover and focus show bare buttons on `media` at the top right
("Anheften", "Vollbild", "…"); the menu holds volume (a slider), "Für mich stummschalten" and what a moderator may do.
Layout of tiles: section 3.3. Keys: arrows move between tiles, Enter pins, F full screen, the menu key opens the menu.
Says: name, "speaking", "muted", "live, 1080p", position.

### 2.15 Call bar and user panel

The bottom strip, `bar` high, on `panel` with a `line` above. Left, under the sidebar, the **user panel**: avatar 32
with presence, name in `body` 600, status in `small` `muted`, a bare settings button. Right, under conversation and side
pane, the **call bar**, only while in a call: at the left where the call is (a signal icon in `success-text` or
`warning-text`, "Sofa · Wohnzimmer" in `body`, the time in `small`; pressed, it opens the call); in the middle the
controls as buttons `control-md`: microphone, headphones, camera, "Live gehen", and more ("…"); at the right the danger
button "Verlassen". A control that is on is quiet; one that is off has fill `tint-danger`, a struck icon in
`danger-text` and says "aus". Each control with settings has a small chevron that opens its menu (device, quality).
Under 960 wide the words go and the icons stay; on a phone see 3.3. Keys: the shortcuts work everywhere (M, D by
default; push to talk as set). Says: "Mikrofon, switch, on", "Verlassen, button".

### 2.16 Empty, loading, error, forbidden

Every pane and page has all four and draws them with this one part, centred in the pane, at most 360 wide: an icon 24 in
`muted`, a title in `head`, one or two sentences in `body` `muted`, and at most one button.

- **Empty** says what will be here and offers the action that fills it ("Noch keine Nachrichten. Schreib die erste."
  with the composer below; "Keine Einladungen" with "Einladung erstellen"). A filter without results says so and offers
  "Filter zurücksetzen".
- **Loading**: under 300 ms nothing changes; then skeletons in the shape of what comes (rows, message groups), in
  `field`, without movement. A spinner is only for a single control or tile.
- **Error** says what did not work, in the person's words, and offers "Erneut versuchen". What was typed stays. Without
  a connection the old content stays readable under a notice.
- **Forbidden** says what is missing ("Du brauchst das Recht „Kanäle verwalten“.") and who can give it, with no button
  that leads nowhere. A thing that is secret looks like a thing that does not exist ("Diesen Kanal gibt es nicht oder du
  hast keinen Zugriff.").

## 3 Layout

### 3.1 The frame

```
┌──────┬────────────┬──────────────────────────────┬────────────┐
│ rail │ sidebar    │ header 48                    │ side       │
│ 64   │ 240        ├──────────────────────────────┤ 280        │
│      │            │ page                         │            │
│      ├────────────┼──────────────────────────────┴────────────┤
│      │ user 56    │ call bar 56, only in a call               │
└──────┴────────────┴───────────────────────────────────────────┘
```

Each region has one job, and a screen never gives it another:

- **Rail**: where you are, home or a server. It never changes with the page.
- **Sidebar**: the places inside that: channels, conversations, or the sections of settings.
- **Header**: names the open place (icon, name in `head`, topic in `body` `muted`) and holds its tools.
- **Page**: the content. A conversation, a stage, a form, a list.
- **Side pane**: one companion of the page at a time: members, pinned messages, files, search, inbox, a profile, or the
  chat of a voice channel. It has its own header (title in `head`, a close button), and opening one replaces the other.
  Which one is open is kept per kind of place and device.
- **Bar**: you, and your call.

Panes are parted by a `line`, never by a shadow. The page keeps at least 480; a stage keeps 480 beside its chat.

### 3.2 Wide, narrow, phone, and what gives way first

| Width | Shows | Change from the step above |
|---|---|---|
| wide, from 1120 | all regions | |
| narrow, 720 to 1119 | rail, sidebar, page | 1. the side pane leaves the row and lies over the right of the page (`shadow-2`, a press beside it closes it). 2. under 960 the call bar shows icons without words, and header tools other than search and the side pane's button move into "…" |
| phone, under 720 | one region at a time | 3. rail and sidebar together are level one, the page is level two, the side pane level three, each full screen with a back arrow at the top left |

Sizes of text, icons and avatars never shrink. Under a finger rows are 44 high. The sidebar can be folded on wide and
narrow screens; the rail stays.

On a phone, level one is the rail beside the list, with the user panel under it. A swipe from the left edge or the back
arrow returns to it. The composer sits above the keyboard and the phone's safe areas stay free. In a call a mini bar 48
high stays at the bottom of every level: the channel's name, microphone, "Verlassen"; a press opens the call.

| Thing | Wide and narrow | Phone |
|---|---|---|
| members, pins, files, search, inbox, profile, voice chat | side pane | level three |
| menu | popover at its button or at the pointer | sheet |
| dialog | centred on `scrim` | sheet |
| profile card, emoji picker | popover beside what opened it | sheet, half high, can be pulled up |
| quick switcher | dialog in the upper third, 560 wide | full screen |
| picture, video, text file | viewer over the whole window on `media` | the same |
| settings of you, a server, a channel, the operator | settings frame (3.5) | list of sections, then one section |
| a call | the page is the stage, plus the call bar | full screen, plus the mini bar elsewhere |

### 3.3 A call

The stage fills the page with tiles of 16:9, 8 apart, 16 from the edges. For n tiles it takes the number of columns from
1 to 5 that makes a tile largest; more than 25 go to a second page with "1 / 2" and arrows. Order: Lives you watch,
cameras, then people. As soon as one tile has a picture, people without one leave the grid for a strip 72 high under it
(avatar 40 and name, scrolls sideways). The view is a select in the header:

- **Kacheln**: all tiles equal. **Fokus**: one tile large over a strip of tiles 96 high. **Raum**: no pictures; avatars
  56 sit on seats around a table drawn in `field`.
- **Kino**: one picture fills the window; header, sidebar and side pane go, the call bar stays.

On a phone the call is one full screen: at the top the back arrow (the call goes on), the channel and the time, the
people and the chat button; under it the Live you watch, large, then the other pictures as tiles of half the width, then
the people as rows; at the bottom a sheet on `raised` with four round buttons 56 across, each with its word under it:
microphone (or "Halten zum Sprechen"), speaker, camera, and the danger button "Verlassen". Pulled up, the sheet holds
the rest of the call's controls.

### 3.4 One way back

Escape, the back arrow, the phone's back gesture and the browser's back button do the same thing: they close the topmost
of these and nothing else. Tooltip; menu or popover; dialog or sheet (asking first if text would be lost); viewer or
full screen; settings, back to the page they were opened from; on a phone the level. Every page, side pane and settings
section has an address, so back and forward of the browser walk the same steps; menus and dialogs have none. A close
button, where there is one, is at the top right of what it closes and does exactly what Escape does. With nothing left
to close, Escape marks the open conversation as read.

### 3.5 The settings frame

Your settings, a server's, a channel's and the operator area are one frame, so nobody learns four. The rail stays. The
sidebar becomes the list of sections, under a header with a back arrow and the name of what is being set
("Einstellungen", "Wohnzimmer", "#allgemein"); groups have `caps` headings; a section a person may not use is not
listed. The page shows one section: its title in `title`, then groups, each with a heading in `head`, one sentence in
`body` `muted`, and its controls in a column at most 720 wide. Rows of a group are parted by a `line`. A group says
where it applies when that is not the account: "Nur dieses Gerät" in `small` `muted` after the heading.

One rule for saving, in every section. A switch, a choice, a select and a slider apply at once and answer "Gespeichert"
in `small` `success-text` beside the control for 2 s; if the server refuses, the control goes back and says why. Text,
pictures and everything that can be half done wait: a bar rises at the bottom of the page with "Ungespeicherte
Änderungen", the quiet button "Zurücksetzen" and the main button "Speichern", and leaving the section asks. What
destroys something is the last group of the last section, under the heading "Gefahrenzone", and asks in a dialog.

## 4 Screens

`look/places.tsv` names the place of each of the 1,143 open functions; `node look/places.mjs` writes it from
`look/places.rules` and fails when a function has no place. 959 are on the 95 places below, 14 are rules of section 2
(`parts`), 25 are drawn by the operating system around the window (`system`), and 145 have no screen (`none`). Every
place has the four states of 2.16; the last column says only what is special. **New** marks what today's app does not
have in this form.

### 4.1 Signed out



| Place | On it | Main action | States |
|---|---|---|---|
| `out.start` | Every place here is one card, 400 wide, centred on `bg`, the logo above it; language, legal links and downloads in `small` under it. Splash: icon and name, after 600 ms "Verbinde…". The same card says: the app could not be loaded, the server does not answer (counts down to the next try, links the status page), no network, this version is too old, too many windows open | "Erneut versuchen" | it is the loading and error state of the whole app; a call that runs is never reloaded |
| `out.signin` | Address, password, "Anmelden"; under a `line` "Mit Passkey anmelden", the sign-in providers, "Mit einem anderen Gerät anmelden" (code and QR). The second step (app code, recovery code, passkey) is in the same card. A notice above says why the last session ended or which invite waits | "Anmelden" | error: one sentence above the button, the fields keep their text; a limit: the button counts down; disabled account: reason, end and contact in place of the form; account being deleted: "Wiederherstellen" |
| `out.register` | Display name, username (suggested while typing), address, password, the invitation code and the age box if the instance asks, the terms as one line with links. Then "Sieh in dein Postfach" with "Erneut senden" and "Adresse ändern"; it signs in by itself. A provider sign-up ends with the name step | "Konto erstellen" | registration closed: says so and how to get an invitation |
| `out.link` | What a mail link or another device opens: confirm the address, forgot and reset the password, approve a new device (its client, system and place) | the one button the link is for | link used or too old: says so and offers a new one |
| `out.instance` | Desktop only: the address of the instance, checked while typed, and the ones used before | "Verbinden" | error in plain words, the technical detail folded |
| `out.invite` | The server's banner, picture, name, description, members and who invites; a template shows its channels and roles; a friend link shows the person's card | "Beitreten", "Anfrage senden" or "Server erstellen" | invite no longer works: says so; signed out: "Anmelden" and "Konto erstellen", the invite waits; "In der App öffnen" |
| `out.error` | 2.16 as a page: not found, this page crashed, a part could not be loaded after an update. The rest of the app and a call go on | "Zur Startseite", "Neu laden", in a call first "Erneut versuchen", which goes without a reload | a server fault shows its reference with "Kopieren" |
| `out.public` | Landing, help, legal, accessibility, public feedback: pages without script. They take tokens and words from here, their layout is their own | | |

### 4.2 Frame, home, people

| Place | On it | Main action | States |
|---|---|---|---|
| `shell.frame` `shell.phone` | 3.1 and 3.2. Kept per device: the last place, widths, the open side pane, folded lists. Without a server: a page that greets by name and offers "Server erstellen", "Server beitreten", "Entdecken" | | |
| `shell.rail` | Home with its badge; unread conversations as avatars; a `line`; servers and folders in the person's order; then "+" (create or join), "Entdecken", own join requests. A tile shows: current (a pill at the rail's edge), unread (dot), mentions (badge), people in voice (a speaker mark), live (small LIVE chip). Tooltip: name, who is in which voice channel, what is unread. A button at the edge points to a mention or Live out of sight. Menu: mark read, mute, notifications, invite, settings, leave | open a server | |
| `shell.sidebar` | The server's name as a button that opens its menu; "Übersicht"; pinned channels; categories with channels (an icon by kind, a lock when limited); under a voice channel its people (avatar 24, name, state icons; avatars only when crowded or chosen). Bars "Neue Nachrichten" at the top or bottom edge when unread is out of sight | open a channel | empty: "Noch keine Kanäle" and "Kanal erstellen" if allowed |
| `shell.header` | 3.1; tools from the right: side pane button, pins, inbox, search field. A LIVE notice "Jonas ist live in Sofa" with "Zuschauen" stands before them | | |
| `shell.user` | 2.15. The account menu: status (emoji, text, an end), presence, profile, the accounts on this device (up to five; switch, add), settings, feedback, shortcuts, help, operator area, "Abmelden" (asks and names what is lost) | | |
| `shell.switcher` | Ctrl/⌘+K: a field over a list, unread first and then recent; # ! @ narrow it; a pasted invite opens | Enter opens | "Nichts gefunden für „…“" |
| `shell.keys` | Every key by group as a section of the settings frame; the keys rest in dialogs and while typing | | |
| `shell.notices` | Notices under the header: no connection (with the next try), the operator's notice, "Neue Version" with "Neu laden", joins paused, a theme tried on ("Behalten", "Zurück"). Toasts. Cards at the bottom right above the bar, on `raised`: a ring, a message from elsewhere, "Benachrichtigungen einschalten", what is new | | |
| `home.list` | Sidebar of home: "Freunde", "Anfragen" with a count, "Betreiber" when there is a message; then conversations by latest message: avatar with presence (a group: two avatars), name, last line or "schreibt…", badge. Menu: pin, mute, close, mark read. "+" finds a person to write to | open a conversation | empty: "Noch keine Unterhaltung" |
| `home.friends` | Tabs Online, Alle, Ausstehend, Hinzufügen; a search; rows of people with bare buttons (message, call, "…"); on top the calls that run in your servers with "Beitreten" and "Zuschauen". Hinzufügen: a username field and your own code as code, link and QR | "Freund hinzufügen" | each tab says what to do when empty |
| `home.requests` `home.group` `home.official` | Requests: person, first lines, "Annehmen", "Ablehnen". Group: a dialog that picks friends as chips and names it; its side pane lists members, renames, adds, leaves. Operator messages: a conversation without a composer | | |
| `people.card` | Popover 320 wide: banner 3:1, avatar 80 with presence, name in `head`, username with copy, pronouns, badges, status, about; in a server its roles as chips and "Mitglied seit"; tabs for common servers and friends; the voice channel with "Beitreten"; a field "Nachricht an …"; "…" | write a message | a stranger may see a reduced card; a deleted account shows "Gelöschtes Konto" |
| `people.menu` `people.mod` `report` | The menu on a person: profile, message, call, nickname, volume (in a call), friend, block, report; for moderators after a `line`: roles, timeout, remove, ban, and in voice mute, deafen, move, disconnect. **New:** every moderating step is one dialog shape: who (avatar and name), reason, how long or what goes with it (a ban: delete messages of the last …), and the danger button named by the act. Report: reason as choices, details, then "Auch blockieren" | | a step a person may not take is not in the menu |

### 4.3 Conversation

A channel, a direct message, a group, a forum post and a voice channel's chat are one page: feed above, composer below.

| Place | On it | Main action | States |
|---|---|---|---|
| `conv.feed` | 2.11, 2.13. At the start of the history: what the channel is for and what to do next. A "Neu" line at the first unread message; a button "Neueste Nachrichten" with the count when scrolled up; "Zurück" after a jump. Lines of the server (joined, a call took place, a poll ended) centred in `small` `muted` with an icon | read | empty: "Schreib die erste Nachricht", in a direct message "Sag Hallo" as a button; loading: skeleton groups, older messages arrive above and nothing moves; history from before joining: says so |
| `conv.composer` | 2.12. **New:** one "+" menu holds all that is not text (file, photo or camera, GIF, poll, voice message, time, schedule) with what is left of today's upload limit at its foot; today these are buttons of their own. A formatting bar appears over selected text. Commands are suggestions after "/" | "Senden" | no right, timeout, waiting period, blocked, deleted account: one sentence in place of the box, with the end time if there is one |
| `conv.menu` | The message menu, always in this order: react, reply, edit, forward, pin, save, remind, copy text, copy link, mark unread from here, flag or report, delete. Dialogs: delete (shows the message), forward (pick conversations, add a comment), a link that leaves the app (shows the address, "Dieser Seite immer vertrauen") | | |
| `conv.picker` | Popover 420 × 440 over the composer, tabs Emoji and GIFs, a search, most used first, the server's emoji as a group, skin tone | pick | GIFs off on this instance: no tab |
| `conv.viewer` | Picture, video or text file over the whole window on `media`; arrows step through the message's pictures; a bar on top: name, zoom, copy, save, original, "Zur Nachricht", close | | failed: reason and "Erneut laden" |
| `conv.poll` `conv.schedule` | Dialogs. Poll: question, 2 to 10 answers, several allowed, how long. In the feed a poll is a card whose answers are rows that fill with their share once you voted. Schedule: day and time; the list is in `inbox` | "Umfrage starten", "Planen" | |
| `conv.forum` | A forum's page: guidelines (folded), tags as chips that filter, sort, the main button; posts as rows with title in `head`, author, first line, picture at the right, tags, replies, last activity; pinned first. A media channel shows a grid. A post is a conversation with its title in the header. A new post is a page: title, text, files, tags | "Neuer Beitrag" | empty: "Noch kein Beitrag"; closed post: says so in place of the composer |
| `search` | **New:** today a field with typed operators. The header's field opens the side pane "Suche": where as tabs (Dieser Kanal, Server, Direktnachrichten), filters as chips that open a menu (von, erwähnt, enthält, Datum), sort, the number of hits; hits are message rows with their place above; a press jumps there. Typed operators still work and become chips | | before typing: the last searches; no hits: says so and offers the wider place |
| `inbox` | **New:** one side pane "Eingang" behind the bell, in place of four lists. Tabs: Ungelesen (conversations with their newest unread lines, "Alle als gelesen markieren" with "Rückgängig"), Erwähnungen, Gemerkt (saved messages and reminders, due ones first), Geplant (scheduled messages: edit, move, send now, and why one failed) | | "Alles gelesen." |
| `side.members` | Groups: roles shown separately, Online, Abwesend, Bots, Offline (folded above 100 people). A row: avatar with presence, name in the role's colour, status, marks (owner, bot, "du"). In a limited channel only those with access, under "Zugriff: …" | open the card | |
| `side.pins` `side.files` `side.profile` | Pins: message rows, newest pin first, "Zur Nachricht". Files: tabs Bilder und Videos (grid), Dateien, Links. Profile: the card of a direct message's other person, full height | | "Nichts angeheftet. Hefte eine Nachricht über ihr Menü an." |
| `notify.dialog` | **New:** one dialog for a server, a category, a channel and a conversation: the level as choices (Alle Nachrichten, Nur Erwähnungen, Nichts, Wie der Server), "Stumm bis" as a select, switches for @everyone, calls that start and Lives. Today each has a menu of its own | | |

### 4.4 Server

| Place | On it | Main action | States |
|---|---|---|---|
| `server.overview` | "Übersicht": the welcome text (folds), the first steps of a new owner as a list to tick off, who is in voice with "Beitreten", Lives as tiles with "Zuschauen", events, missed conversations, newest files, the rules | join or watch | a server the operator blocked: a notice with the reason and the end |
| `server.create` `server.invite` | Create: a dialog in two steps, "Erstellen" or "Beitreten" (paste a link or code), then picture, name, starter layout or template. Invite: the link in a read-only field with "Kopieren"; under it how long and how often, roles for who joins, friends to send it to | "Server erstellen", "Kopieren" | |
| `server.gate` | What stands between joining and taking part, as one page with steps: content notice, rules to accept, roles to pick | "Akzeptieren und weiter" | "Später" where the server allows it |
| `server.events` `server.me` | Event: a dialog (title, voice channel, start, end, text); on the overview a card with "Ich komme" as a switch. "Mein Profil hier": a section of the server's settings with nickname, picture, banner, about, pronouns and the card beside | | |
| `discover` | A page from the rail: search, filters as chips (language, topic), servers as cards (banner, name, description, members, tag) with "Beitreten" or "Anfragen"; a tab "Meine Anfragen" | join | "Kein Server gefunden"; directory off: no entry in the rail |
| `chan.create` | Dialog: the kind as choices with one line each, name, category, a switch "Privat" that opens the access lists | "Kanal erstellen" | |
| `chan.settings` | Settings frame of one channel or category. Allgemein: name, topic, content warning; for voice the sound quality and the limit of people; for a forum guidelines and tags. Zugriff, **new:** two lists side by side, "Wer sieht den Kanal" and "Wer schreibt" or "Wer spricht", each "Alle" or chips of roles and members, and under them "Das sehen 12 Mitglieder" with the people. Webhooks. Löschen | | |
| `whiteboard` | The board fills the page; a toolbar at the bottom centre on `raised` (pen, rectangle, arrow, note, eraser, seven colours, undo), zoom at the bottom right, other people's pointers with their names | draw | read only: the reason in place of the toolbar; full: a notice |
| `sset.general` | Name, picture, banner, accent, description, welcome text, the channel for join messages, AFK channel and time, default notifications, 18+ | "Speichern" | |
| `sset.roles` | **New:** the roles in rank order at the left of the page (drag, or "Nach oben" in the menu), the chosen role at the right with tabs: Anzeige (name, colour, icon, listed separately, can be mentioned, can be picked), Rechte (switches in the groups Allgemein, Mitglieder, Text, Sprache, one line each), Mitglieder (add and remove, several at once), Sichtbarkeit (the channels it sees, writes and speaks in). "Als diese Rolle ansehen" shows the server as its holder | "Rolle erstellen" | a right the person does not hold is disabled and says so; switching off a voice right says how many people in voice it hits |
| `sset.members` | A table: member, joined, how, roles; search, sort, filter. Ticked rows bring a bar: "Rolle geben", "Entfernen", "Sperren". "Inaktive entfernen" shows the number first | | |
| `sset.invites` `sset.requests` `sset.bans` | Lists, one row per entry with its action: revoke; accept, decline, message; lift. Requests have the tabs Offen and Entschieden; "Alle ablehnen" asks | | each says what would be listed |
| `sset.safety` | Rules (text, must accept, ask again), waiting period, minimum age of accounts, approval of new members, limit of mentions, words blocked in names, "Beitritte pausieren" with its end | | |
| `sset.flags` `sset.audit` | Flags: the message as it was, reason, who flagged, "Zur Nachricht", "Löschen", "Erledigt". Audit log: who did what to whom and when, filters by person and kind | | |
| `sset.emoji` `sset.stats` `sset.bots` | Emoji: a grid with name fields, "Emoji hinzufügen", "12 / 50". Numbers: the week's figures as numbers with a small bar chart, the five busiest channels. Bots and webhooks: lists; creating one shows its token once with "Kopieren" | | |
| `sset.discover` `sset.danger` | Listing (description, language, topic, open or by request, the question), the server's tag, the template link (create, sync, delete); a notice when the operator delisted it. Gefahrenzone: hand over the server, delete it (type its name) | | |

### 4.5 Calls

| Place | On it | Main action | States |
|---|---|---|---|
| `call.channel` | A voice channel before joining: who is there as tiles, its status and running time, Lives as stills with "Zuschauen", the main button, and the quiet "Geräte prüfen" (devices, levels, test). The side pane is the channel's chat | "Beitreten" | empty: "Noch niemand hier"; may not join: the reason in place of the button (full, timeout, rules, no right); asks first: a content notice, a blocked person inside, leaving another call |
| `call.stage` | 3.3. In the header: the view, the chat's button with its unread badge, full screen. The menu of a tile (2.14). A Live that stutters says why on its tile and offers the step that helps. Your own Live says what is sent, who watches and whether its sound goes out | | a picture that is late: "Bild fehlt" and "Neu laden" on the tile |
| `call.bar` | 2.15. Popovers from it: people (who speaks, each volume), connection (four bars; ping, loss, path; "Diagnose" opens a dialog with all numbers and a download), the menus of microphone and headphones (device, filter, mode). Notices in a row above the bar: nobody hears you, the browser blocks sound ("Ton einschalten"), reconnecting, a moderator muted you | "Verlassen" | a call that cannot be restored ends with the reason and "Erneut beitreten" |
| `call.live` | "Live gehen": the system's picker, then a dialog with a preview, quality (size, frame rate, sharp text), the sound's source and the public still. While live the button is on and its menu switches source, quality and sound, and ends | "Live gehen" | no right, or a phone: says why before anything opens |
| `call.float` | A watched Live on other pages: a tile 320 wide in a corner above the bar; it moves to another corner, grows, steps through Lives and closes; "Eigenes Fenster" puts it over other windows | | a Live that ended says so for a moment |
| `call.ring` `call.dm` | "Leute holen": a dialog that lists who may join, to tick, and "Klingeln"; an invite link for others. The person rung gets a card: avatar, "holt dich in Sofa", "Beitreten", "Später". A call in a conversation is a stage at the top of the conversation with the feed under it; a line in the feed keeps its length or that it was missed | | |
| `call.phone` | 3.3, the phone's call screen and mini bar | | |

### 4.6 Settings and operator

| Place | On it | Main action | States |
|---|---|---|---|
| `set.frame` | 3.5. Konto: Profil, Sicherheit, Privatsphäre, Benachrichtigungen. App: Darstellung, Themes, Sprache und Zeit, Audio, Video, Tasten, App, Erweitert, Feedback, Über. A search above the list finds a setting by its name | | |
| `set.profile` | At the left the form: name, username, pronouns, about, picture (crop dialog, earlier pictures), banner, colours, frame, effect, name font, server tag, the badges explained. At the right the card as others see it, which stays in sight; under 960 it stands above | "Speichern" | |
| `set.security` | Groups: address (masked, "Zeigen"), password, two-factor sign-in (its state; setting up is a page with QR and the codes), passkeys, sign-in providers, devices ("dieses Gerät", "Abmelden", "Alle anderen abmelden"), data export (parts to tick, its state), deactivate, delete (the dialog names the date and the export) | | |
| `set.privacy` `set.notify` | Switches and selects in groups; blocked people as a list with "Entsperren". Notifications: what is announced, sounds, popups, push on this device with a test, hide content, and the servers and channels that have a setting of their own | | push refused by the browser: says where to allow it |
| `set.appearance` `set.language` | Colour scheme, text size, density, message display, saturation, motion, app icon, each with a small example that changes at once. Language, clock, dates | | |
| `set.themes` | A gallery of cards, each a small frame in the theme's colours; choosing one tries it on the whole app under a notice "Behalten" or "Zurück". The editor is a page: eight colour fields, style, gradients, contrast problems as a list with "Beheben", export, import, send | "Behalten" | |
| `set.audio` `set.video` | **New:** today about 45 settings on one long page. Three levels. On top what everybody needs: devices, the level meter with a test, volumes, voice activity or push to talk. Then groups, folded: Störgeräusche, Lives und andere Programme, Klänge, Verbindung. Last "Erweitert". Video: the camera's preview on top, device, quality, background; then Live, upload limit, codec | | no device, or blocked: the reason and how to allow it, in place of the meter or preview |
| `set.keys` | Actions by group; a row has the action, its keys as chips and "Ändern" ("Drücke eine Taste…"); a key in use asks whether to move it | | |
| `set.app` `set.advanced` `set.about` `set.feedback` | App: tray, start with the system, updates, the installers. Erweitert: account ID to copy, verbose log, drawing without the graphics card. Über: version to copy, instance, legal pages, licences, what is new. Feedback: the kind as choices, text, one picture, the list of what is sent along; below it your own feedback with the answers | "Senden" | |
| `op.overview` | The operator area is the settings frame. Übersicht: how much the instance is used, as numbers; warnings found at start as notices; your own switches (mails about reports, badge) | | not an operator: the area does not exist |
| `op.accounts` `op.servers` `op.invites` | Tables with search and pages. A row opens the side pane with the details and the steps: disable (reason, end), enable, confirm the address, switch off the authenticator, delete, write; delist, block, hand over; revoke | | |
| `op.reports` `op.feedback` `op.notice` | Reports and feedback: the list at the left, the open entry at the right with all it holds and the buttons that close it. Notice: text, kind, end, and how it will look | "Veröffentlichen" | "Keine offenen Meldungen." |
| `op.config` | **New:** today about 45 variables of the environment. What can change while the server runs is a form here, in groups (registration, limits, mail, GIFs, link previews, push, directory); what is fixed at start (addresses, folders, secrets) is listed read-only with where it comes from, and a secret is never shown | "Speichern" | a wrong value says which field and why |

## 5 Words

German is informal ("du"), English is British. Both say the same thing; neither is a translation that shows. German runs
about a third longer: buttons grow with their words, labels wrap, and no width is set by an English word.

- **Plain.** Say what the thing is and what happens. No slogan, no metaphor, no joke, no "einfach", "schnell",
  "erfolgreich", no "Ups" or "Oops", no exclamation mark, no "bitte" before every verb.
- **Buttons are verbs** that name the act and, if it is not obvious, its object: "Kanal löschen", "Einladung kopieren",
  "Create server". Never "OK", "Ja", "Nein", "Absenden".
- **Titles are nouns**, in sentence case in both languages: "Neuer Kanal" is a title, "Kanal erstellen" a button.
- **An error** says what did not work and what to do, in one or two sentences, from the person's side: "Die Nachricht
  wurde nicht gesendet. Prüfe deine Verbindung." Nobody is blamed and nothing is "ungültig" without saying what is
  expected. An empty place says what will be here and how to fill it.
- **A question before something is destroyed** names the thing and what goes with it: "„#spiele“ löschen? Alle 1.204
  Nachrichten gehen verloren." The danger button repeats the verb.
- **Names people typed** stand in quotes, „…“ in German and ‘…’ in English. Three dots are one sign (…) and mean "goes
  on" or "is being done", nothing else.
- **Numbers and times** follow the language: "24.12.2026, 14:05" and "24 December 2026, 14:05"; "heute", "gestern", then
  the weekday within a week, then the date; "vor 5 Min." up to an hour. Counts have their plural forms in the catalogue,
  never "(s)" or "(n)".

Words that are fixed, so that ten people do not find ten:

| German | English | Not |
|---|---|---|
| Server, Kanal, Sprachkanal, Kategorie | server, channel, voice channel, category | Community, Gilde |
| Direktnachricht, Unterhaltung, Gruppe, Chat (of a voice channel) | direct message, conversation, group, chat | DM, PN |
| Mitglied, Rolle, Recht, Inhaber, Betreiber | member, role, permission, owner, operator | User, Admin (but "Administrator" is the name of one right) |
| Einladung, Beitreten, Verlassen | invite, join, leave | |
| Live gehen, Zuschauen, ein Live | go live, watch, a Live | Stream, Übertragung |
| Stummschalten, Taubschalten | mute, deafen | |
| Entfernen, Sperren, Auszeit, Melden | remove, ban, timeout, report | Kicken, Bannen |
| Anheften, Merken, Eingang, Übersicht | pin, save, inbox, overview | |
| Einstellungen, Speichern, Abbrechen, Zurücksetzen | settings, save, cancel, reset | |
| Anmelden, Abmelden, Konto erstellen | sign in, sign out, create account | Login, Logout, Registrieren |
