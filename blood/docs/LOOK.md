# The look

Everybody who builds a screen follows this document, so that the screens come out as one app. It
keeps the identity the owners decided (`PRODUCT.md`, Brand Commitments): server rail, sidebar,
optional pane on the right, call bar; dark by default with an amber accent; themes; German and
English. Inside that it changes structure, states, density and phone use.

Rules that hold everywhere:

- A view says what a thing **is** and names a part from section 2. It never sets a colour, a size or
  a distance itself. A value that is not a token here is a bug in the screen or a gap in this
  document; tell the owner of `kit` instead of inventing one.
- The browser (DOM and CSS) and the desktop (`pkg/ui`) draw the same parts. So a part uses only what
  both can do: a fill, one border of one colour and width on all sides, a radius, one soft shadow
  straight down, opacity, a fade and a short rise. A line on one side is a box of its own, 1 high or
  wide. No blur behind things, no gradient unless the theme has one, no shadow in a colour.
- Nothing shows on hover alone. What the pointer reveals, the keyboard and a finger reach too.
- Colour never carries a meaning alone. Each state below also has a shape, an icon or a word.
- Mockups: `look/*.html`, pictures in `look/shots/`. They are drawn with `look/tokens.css` and
  `look/parts.css`, which hold exactly the values below.

## 1 Tokens

`kit` holds the tokens as one value that changes at run time. Names are the same in Blood, in CSS
(`--lr-<name>`) and here. Sizes are points: CSS px on the web, logical points on the desktop, both
times the interface size the person chose (100 %, 112.5 %, 125 %).

### 1.1 Colours by meaning

`node look/derive.mjs` computes this table from the eight colours of a theme and fails when a pair is
under its ratio. Contrast is WCAG 2 contrast.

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
| `accent` | `#f3b752` | `#e8a638` | main button, switch that is on, unread badge, selected mark | never alone: it holds `on-accent` text or an icon |
| `on-accent` | `#111111` | `#111111` | text and icon on accent | 10.5 / 8.9 (needs 4.5) |
| `accent-text` | `#f3b752` | `#745623` | links, mentions, the current tab's text, accent icons | 6.1 on selected / 5.4 on selected (needs 4.5) |
| `focus` | `#f3b752` | `#ac7c2d` | the focus ring | 7.8 on raised / 3.0 on field (needs 3) |
| `danger` | `#8f302d` | `#b33b38` | the button that destroys or leaves |  |
| `on-danger` | `#ffffff` | `#ffffff` | text and icon on danger | 8.0 / 5.8 (needs 4.5) |
| `danger-text` | `#f39b98` | `#a12b29` | error text, destructive menu items, muted microphone | 6.2 on hover / 5.5 on hover (needs 4.5) |
| `success-text` | `#85d69b` | `#24683c` | "saved", "connected", a passed check | 8.1 on raised / 5.9 on panel (needs 4.5) |
| `warning-text` | `#d8a657` | `#75561d` | a warning that blocks nothing | 6.4 on raised / 6.0 on panel (needs 4.5) |
| `live` | `#ff7b5c` | `#db5b24` | the LIVE chip, the ring of a tile that is live | 6.4 on panel / 3.3 on panel (needs 3) |
| `on-live` | `#111111` | `#111111` | text on live | 7.4 / 5.0 (needs 4.5) |
| `live-text` | `#ff8264` | `#96421e` | "live" as text or icon | 6.0 on tint-live / 5.4 on tint-live (needs 4.5) |
| `online` | `#85d69b` | `#287a45` | presence online, speaking ring, voice level | 9.4 on panel / 4.4 on rail (needs 3) |
| `idle` | `#d8a657` | `#a27e44` | presence away | 7.4 on panel / 3.3 on panel (needs 3) |
| `busy` | `#e5625e` | `#c0392f` | presence do not disturb | 4.9 on panel / 4.8 on panel (needs 3) |
| `offline` | `#81878b` | `#808488` | presence offline (a ring) | 4.5 on panel / 3.3 on panel (needs 3) |
| `line` | `#2c3032` | `#dcd6cc` | separators between panes and rows (decoration, no ratio) |  |
| `outline` | `#737677` | `#86837e` | the edge of a field, checkbox, quiet button and off switch | 3.1 on raised / 3.1 on field (needs 3) |
| `media` | `#0b0c0d` | `#0b0c0d` | behind video and pictures, in both modes |  |
| `on-media` | `#ffffff` | `#ffffff` | names and icons on media | 19.6 (needs 4.5) |
| `scrim` | `rgba(9,12,13,.72)` | `rgba(37,40,41,.45)` | behind a dialog or a sheet |  |
| `tile-1`…`tile-8` | `#634336` `#635636` `#4e6336` `#366349` `#365d63` `#364963` `#433663` `#633653` | `#ead2c8` `#eae0c8` `#daeac8` `#c8ead6` `#c8e5ea` `#c8d6ea` `#d2c8ea` `#eac8dd` | behind the letters of a person or server without a picture | text ≥ 4.5 |

There are two levels of text, `text` and `muted`, and no third. A role colour or a server's accent
is a colour somebody chose: before it is drawn as text it goes through `ensure` (below) against the
surface it stands on.

### 1.2 How a theme derives from eight colours

A theme is `background, panel, surface, rail, text, muted, accent, border`, a mode (dark or light) and
a style (clear, soft, terminal). That is the file format of today's 17 presets and of people's own
themes, and it stays. Everything else is computed, in this order:

```
mix(a, b, t)        each sRGB channel a·(1−t) + b·t, rounded
ensure(c, on, r)    c if it has ratio r on every colour in `on`; else c moved towards white or
                    #111111 (whichever reads better on `on`) in steps of 1 % until it has
ink(c)              #ffffff or #111111, whichever has more contrast on c

bg = background   panel = panel   rail = rail   field = surface   line = border
raised      dark: mix(panel, text, .06)      light: mix(background, #ffffff, .6)
hover       mix(panel, text, .08)            pressed  mix(panel, text, .14)
selected    mix(panel, accent, .18)          tint-accent  mix(background, accent, .12)
tint-danger mix(background, danger, dark .22 / light .12)    tint-live  mix(background, live, .12)
plain = [bg, panel, rail, field, raised]     all = plain + hover, pressed, selected, the three tints
text        ensure(text, all, 4.5)           muted    ensure(muted, all, 4.5)
disabled    mix(muted, background, .5)
on-accent   ink(accent)      accent-text  ensure(accent, all, 4.5)      focus  ensure(accent, plain, 3)
outline     ensure(mix(border, text, .35), plain, 3)
fixed starts, dark / light, each then through ensure on `all` at 4.5 (text) or on `plain` at 3 (fills):
  danger #8f302d / #b33b38 (kept as it is)   danger-text #f39b98 / #a12b29
  success-text, online #85d69b / #287a45     warning-text #d8a657 / #8a6420   idle #d8a657 / #a27e44
  live, live-text #ff7b5c / #db5b24          busy #e5625e / #c0392f           offline mix(muted, background, .25)
tile-n      hsl(hue n, dark .30 .30 / light .45 .85), then mixed 5 % at a time towards background
            until `text` has 4.5 on it; hues 18 42 88 145 188 214 258 322
```

A high-contrast theme asks 7 where the table says 4.5 and 4.5 where it says 3. The saturation setting
scales every colour before `ensure` runs. A theme with a gradient keeps `bg` or `panel` as the first
colour and both ends count as surfaces for `ensure`. `look/derive.mjs` is this rule in 60 lines; the
Blood version in `kit` must give the same table (test it against `look/tokens.css`).

### 1.3 Type

One family: Inter (variable on the web; instances 400, 500, 600, 700 on the desktop). Code uses the
system's monospace on the web and a shipped file on the desktop, at 0.9 of the size around it. The
terminal style sets the monospace everywhere. Line heights are multiples of 2 so both back ends put
text on the same rows.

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

Emphasis inside any of them is weight 600. A name that is unread is 600, read 400. Numbers that
change (counters, timers, levels) use tabular figures. A field on a touch device is at least 16 so
that the phone does not zoom. Text that can be long ends in "…" on one line or wraps; a view says
which, and a cut text is whole in its tooltip.

### 1.4 Space, sizes, radius, border, elevation, motion

| Token | Value |
|---|---|
| `space-1 … space-8` | 2, 4, 8, 12, 16, 24, 32, 48. Inside a part 2–8, between parts 12–16, between groups 24–32, around a page 32–48 |
| `control-sm / md / lg` | 28 / 36 / 44 high. `md` is the default. Under a finger every target is at least 44 × 44, the visible part may stay smaller |
| `icon-sm / md / lg` | 16 (in rows and small controls) / 20 (buttons, headers) / 24 (rail, call bar). One outline set, 2 wide at 24, round ends, in `kit` as paths. Never a letter or an emoji as an icon |
| `avatar` | 16 (inline), 24 (person in a voice channel), 32 (rows), 40 (message), 80 (profile) |
| `row` by density | list row 28 / 32 / 36, person row 36 / 40 / 44 (compact / comfortable / roomy; comfortable is the default; text and avatars keep their size) |
| `rail` | 64 wide; tile 44 |
| `sidebar` | 240 wide |
| `side` | 280 wide, drag 240–420, kept per device |
| `header` | 48 high |
| `bar` | 56 high: user panel and call bar |
| `page` | a page of forms is at most 720 wide, text at most 640 |
| `radius-sm / md / lg / xl / full` | clear 4 / 6 / 10 / 14, soft 6 / 10 / 14 / 20, terminal 1 / 2 / 2 / 3; full is half the height. sm: chips, badges, code, checkbox. md: buttons, fields, rows. lg: menus, popovers, cards, toasts, call tiles, pictures. xl: dialogs, sheets. Avatars are circles, server tiles `lg` |
| `border` | 1, inside the box. `line` between panes and around cards, `outline` around what can be pressed or filled in |
| `shadow-1` | 0 8 24 black at .32 (dark) / .12 (light): menus, popovers, tooltips, toasts |
| `shadow-2` | 0 16 48 black at .50 / .18: dialogs and sheets, always over `scrim` |
| `dur-fast / base / slow` | 100 / 160 / 240 ms. fast: colour under pointer and press. base: menus, popovers, switches, tabs. slow: dialogs, sheets, panes. Leaving takes three quarters of entering |
| `ease` | cubic-bezier(0.2, 0.8, 0.2, 1) to enter, (0.4, 0, 1, 1) to leave |

Elevation has three levels and no more: flat (panes, separated by `line`), `raised` with `shadow-1`,
`raised` with `shadow-2` over `scrim`. A card inside a card does not exist.

Motion says that a state changed, nothing else. Something that appears fades in and rises 4;
something that leaves fades. Nothing bounces, nothing moves while a page loads. With reduced motion
every duration is 0 and nothing rises; a spinner stands still and the word beside it says what
happens.

## 2 Parts

A part is a function in `kit`. If a screen needs something that is not here, it is built in `kit` and
added here first.

### 2.1 States, for every part

| State | Look | Rule |
|---|---|---|
| rest | as the part says | |
| hover | quiet parts: fill `hover`. Filled parts: the fill mixed 8 % towards its `on-` colour | pointer only; never the only way to find an action |
| focus | ring 2 wide in `focus`, 2 away from the part, same radius | only when the keyboard moved the focus; never switched off; never hidden by a neighbour |
| pressed | quiet: `pressed`. Filled: mixed 16 % | no change of size |
| selected | fill `selected`, text `text` at 600, plus the part's own mark | told to the screen reader as selected, current or checked |
| disabled | text and icon `disabled`, fill and border unchanged, no hover | stays in the tab order when a tooltip says why it is off; a thing a person may never use is not shown at all |
| busy | a spinner 16 takes the place of the icon, the label changes ("Speichern…"), width stays | the part ignores more presses; the screen reader hears the new label |
| error | border `danger-text`, an icon and a sentence in `danger-text` under the part | the sentence says what is wrong and what to do; focus goes to the first part in error |

Keys that are the same everywhere: Tab and Shift+Tab move between parts; arrow keys move inside a
list, a menu, tabs and a group of choices (the group is one Tab stop); Enter and Space press; Escape
goes one step back (section 3.4); F6 moves between rail, sidebar, conversation, side pane and call
bar. Every part has a name for the screen reader; an icon without words gets its name from `label`
and shows the same words as its tooltip.

### 2.2 Button

Kinds: **main** (fill `accent`, text `on-accent`; one per screen or dialog, the thing people came
to do), **quiet** (no fill, border `outline`, text `text`; everything else), **bare** (no fill, no
border, text `muted`, hover `hover`; in toolbars and rows), **danger** (fill `danger`, text
`on-danger`; only the last step of deleting or leaving, never beside a second danger button).
Sizes `sm`, `md`, `lg`; padding 12 left and right (8 for `sm`); `label` type; icon `md` (16 in
`sm`) 8 before the words. An icon button is square, bare, with a tooltip. Width follows the words;
buttons in a row are 8 apart, the main one last (right, or bottom on a phone where it is full
width). Keys: Enter, Space. Says: the label, "button", and "dimmed" with the reason when disabled.

### 2.3 Field

Label above in `label` type, 4 apart; the box `control-md` high, fill `field`, border `outline`,
radius `md`, padding 12, text `body`; a hint or the error below in `small`, 4 apart. Placeholder in
`muted` and never the only label. Variants: one line, several lines (grows to 8 lines, then
scrolls), secret (with a bare eye button "Passwort zeigen"), search (icon before, a bare "Leeren"
button once there is text), number, date and time (typed, with a picker popover), code (six boxes
for a sign-in code, pasted as one). A counter "182 / 200" appears in `small` from 80 % of a limit
and turns `danger-text` over it. Focus: border becomes `focus` 2 wide, no outer ring. Read-only:
no border, text can be selected. Says: label, kind, value, "required", then hint or error.

### 2.4 Switch, checkbox, choice, slider, select

- **Switch**, a setting that works at once: track 36 × 20, off `field` with `outline`, on `accent`;
  knob 16, `text` when off and `on-accent` when on, with a check drawn in the track when on. The
  whole row (label left, switch right, hint below the label) is the target. Says "switch, on/off".
- **Checkbox**, one of several things to tick before a button applies them: 18 × 18, radius `sm`,
  `outline`; ticked: fill `accent` with a check in `on-accent`; "some of them": a dash.
- **Choice** (radio), one of up to five visible options: circle 18, a dot of 8 in `accent-text`
  when chosen. More than five, or little room: **select**, a field that opens a menu and shows the
  chosen row; it can be typed into to find a row.
- **Slider**: track 4 high in `field`, the filled part `accent-text`, knob 16 in `text` with the
  target 44; the value stands beside it as a number with its unit. Keys: arrows one step, Shift
  with arrows ten, Home and End the ends. Says: label, value with unit.

### 2.5 Menu and popover

A menu is a list of actions on `raised` with `shadow-1`, radius `lg`, padding 4, 200–320 wide. An item
is a row `control-sm` high (44 under a finger), radius `md`, icon 16 then words in `label`, a shortcut
or a chevron right in `muted`. Groups are parted by a `line` with 4 above and below. Destructive
items stand last, in `danger-text`. An item a person may not use is not shown. A menu opens under its
button or at the pointer, stays inside the window, and on a phone becomes a sheet (2.6). The same
menu opens from the "…" button, the right mouse button, a long press and the menu key. Keys: arrows,
Home, End, letters jump, Enter presses, Escape closes and returns the focus to where it was. Says
"menu", then each item with its position.

A popover is the same box with free content (a profile card, the emoji picker, a date picker), at
most 420 wide; it closes on Escape or a press outside, and never holds a second popover: the next
step replaces its content and gets a back button.

### 2.6 Dialog and sheet

A dialog interrupts: it is for a decision that cannot be undone, or a short form of at most five
fields that makes one thing. Everything longer is a page (section 3). On `scrim`, box `raised` with
`shadow-2`, radius `xl`, 440 wide (560 for a form with a preview), padding 24; title in `head`, then
text in `body`, then the buttons right-aligned with 24 above: quiet "Abbrechen" first, the main or
danger button last, named by what it does ("Kanal löschen", never "OK"). Deleting something with
content names it in the title and says what goes with it. On a phone a dialog is a **sheet**: it
rises from the bottom, full width, radius `xl` at the top, buttons full width with the main one on
top. Keys: focus starts on the first field, or on "Abbrechen" when the dialog destroys; Tab stays
inside; Escape and a press on the scrim cancel, except while it is busy; unsaved text asks once.
Says: "dialog", title, then the text.

### 2.7 List and row

Every list in the app is this part: channels, conversations, members, settings sections, search
results, sessions, roles. A row is `row` high, radius `md`, 8 from the pane's edges, padding 8:
leading icon 16 or avatar, the name in `body` (one line, cut with "…"), then on the right at most
two things: a badge, a state icon, or bare buttons that show on hover and focus and always under a
finger. A second line in `small` `muted` makes the row a person row. A group heading is `caps`
`muted`, 16 above and 4 below, and folds when pressed (a chevron shows which way). States: current
`selected`; unread: name `text` 600 and a dot 8 in `accent` before the icon; muted: name
`disabled`. Reordering: drag with the pointer, and always "Nach oben", "Nach unten" and
"Verschieben nach…" in the row's menu. Long lists draw only what is in sight; a list that still
loads shows skeleton rows in its own row height. Keys: arrows, Home, End, Enter opens, the menu
key opens the menu, Right and Left fold and unfold a group. Says: name, kind ("text channel"),
"current", unread ("3 new, 1 mention"), position.

### 2.8 Tabs

Tabs change what one pane shows, without leaving the place: a row `control-md` high, each tab words
in `label`, `muted` at rest, `text` on hover, the current one `accent-text` with a line 2 high in
`accent-text` under it; a `line` under the whole row. A count stands after the words in `small`.
When they do not fit they scroll sideways; never two rows. Sections of settings are not tabs but a
list in the sidebar (section 3). Keys: arrows change the tab at once, Home, End. Says "tab, 2 of
4, selected".

### 2.9 Avatar and presence

A circle with the picture, or the first letter (two for a server) in `label` 600 on the `tile-n`
that the id picks. Presence sits at the lower right from size 24 up, 10 across (8 at size 24, 16 at
80), with a ring of 2 in the colour of the surface behind. Each state has its own shape: online a
filled circle in `online`; away a crescent in `idle`; do not disturb a circle in `busy` with a bar
across; offline a ring in `offline`. Speaking: a ring 2 wide in `online` around the avatar, 2
away. Says: the name and the presence in words ("Lena, abwesend"); in a row that already says the
name, only the presence.

### 2.10 Badge, chip, tooltip, toast, notice

- **Badge**: a count on `accent` in `on-accent`, `small` 700, 18 high, at least 18 wide, radius
  full, "99+" above 99. A count means mentions or direct messages; plain unread is the dot of 2.7.
  The **LIVE** chip is the same shape on `live` in `on-live`. Says its number and what it counts.
- **Chip**: a small fact or filter, 24 high, fill `field`, `label` type, radius `sm`; a chip that
  can be removed has a bare "×" button with a name ("Rolle Moderator entfernen").
- **Tooltip**: `raised`, `shadow-1`, radius `md`, padding 4 × 8, `label` type, at most 240 wide,
  shows 500 ms after hover and at once on keyboard focus, never under a finger, never holds a
  control. It repeats the part's name, plus the shortcut in `muted`.
- **Toast**: tells what just happened when the place where it happened is gone or off screen
  ("Nachricht gelöscht", with "Rückgängig"). `raised`, `shadow-1`, radius `lg`, padding 12 × 16,
  `body` type, one bare button at most; bottom centre, 24 above the bar, on a phone above the
  composer; leaves after 5 s (10 s with a button), stays while hovered or focused; at most three,
  newest lowest. An error that needs an answer is never a toast. Says its text politely, errors at
  once.
- **Notice**: a state that lasts, inside the pane it belongs to, above the content: a row with an
  icon 16, a sentence in `body` and at most one button, on `tint-accent`, `tint-danger` or
  `tint-live`, radius `md` when it stands in a page, none when it spans a pane ("Keine Verbindung.
  Neuer Versuch in 5 s", "Erneut verbinden").

### 2.11 Message row

Avatar 40 at the left, 16 from the edge; then name in `body` 600 (in the role's colour after
`ensure`), time in `small` `muted`, and the text below in `read`; 16 to the right edge. Messages of
one person within 7 minutes join: no avatar and name, 2 apart, the time shows in the avatar's column
on hover and focus. Groups are 16 apart. Text is at most 720 wide; pictures and embeds at most 480.
A reply shows one line above: a bare button with avatar 16, name and the start of the answered text
in `small` `muted`. Marks after the text in `small` `muted`: "(bearbeitet)", a pin icon. States:
hover `hover` across the pane; mentions you: fill `tint-accent`; being edited: the composer takes
the row's place; sending: text `muted`; failed: a line below in `danger-text` with "Erneut senden"
and "Verwerfen"; deleted by a moderator or blocked: one `muted` line that can be opened. Actions:
a bar of at most four bare buttons (react, reply, the one most likely for this row, "…") appears at
the top right on hover and focus; the full list is the menu of 2.5; under a finger a long press
opens it as a sheet, and a swipe to the left replies. A day changes with a centred date in `small`
on a `line`; unread starts at a `line` in `accent-text` with "Neu". Keys: arrows move between
messages when the feed has the focus, Enter opens the menu, E edits, R replies, Delete asks to
delete. Says: name, time in words, text, then marks and reactions ("2 reactions: thumbs up 2").

### 2.12 Composer

One box at the bottom of the conversation, 16 from the edges and the bottom: fill `field`, border
`outline`, radius `lg`, at least `control-lg` high, text `read`, growing to half the pane. Left a
bare "Anhängen" button, right "Emoji" and the main "Senden" as an icon button (shown `disabled`
while there is nothing to send, with the reason on a slow mode or a missing right). Above the text,
inside the same box and parted by a `line`: the reply or edit strip ("Antwort an Mira", "×"),
then attachments as tiles 96 high with name, size, a bar for progress and "×". Suggestions for
"@", "#", ":" and "/" are a menu above the box. Typing people stand in `small` `muted` in the 20
under the box, which is always kept free. When writing is not allowed the box is replaced by one
`muted` sentence that says why ("Du darfst in diesem Kanal nicht schreiben."). Keys: Enter sends,
Shift+Enter breaks the line (on a phone Enter breaks and the button sends), Up in an empty box
edits your last message, Escape leaves reply or edit, Tab takes a suggestion. Says: "Nachricht an
#allgemein, edit text, several lines".

### 2.13 Attachment, picture, embed

A picture is drawn at its own shape, at most 480 × 360, radius `lg`, on `field` until it loads;
several form a grid of up to 2 × 2 with "+3" on the last. Pressed, it opens the viewer (a page on
`media`). A file is a card: `line`, radius `lg`, padding 12, icon by kind, name in `body` 600,
size in `small`, a bare download button. Sound and video have play, a slider and the time. A link
preview is a card with site, title, text and a picture at the right. A spoiler is covered by
`field` with the word "Spoiler" and opens on press. Failed or removed: the card stays with the
reason in `muted` and, if it helps, "Erneut laden". Says: kind, name, size; a picture says its
description, or "Bild ohne Beschreibung".

### 2.14 Reaction

Under the message, 4 apart: chips 24 high (32 under a finger), radius full, fill `field`, emoji 16
and the count in `small`. Yours: fill `selected`, border `accent-text`, count 600. The last chip is
a bare "+" that opens the picker. Hover and long press show who reacted. Says "thumbs up, 2
reactions, you reacted, toggle button".

### 2.15 Call tile

A tile shows one person or one stream at 16:9, radius `lg`, on `media` (a stream) or on the
person's `tile-n` with avatar 80 (no picture). Bottom left a label on `media` at 60 % opacity:
state icon 16 and the name in `label` `on-media`. Top right, for streams, the LIVE chip and what is
sent ("1080p 60"). States: speaking: border 2 in `online`; muted: a struck microphone in
`danger-text` before the name; deafened: struck headphones; live and not watched: a still picture
with the main button "Zuschauen"; loading: the label and a spinner; lost connection: icon and
"Verbindung unterbrochen" on the tile; pinned: a pin in the label. Hover and focus show bare buttons
on `media` at the top right ("Anheften", "Vollbild", "…"); the menu holds volume (a slider), "Für
mich stummschalten" and what a moderator may do. Layout of tiles: section 3.3. Keys: arrows move
between tiles, Enter pins, F full screen, the menu key opens the menu. Says: name, "speaking",
"muted", "live, 1080p", position.

### 2.16 Call bar and user panel

The bottom strip, `bar` high, on `panel` with a `line` above. Left, under the sidebar, the **user
panel**: avatar 32 with presence, name in `body` 600, status in `small` `muted`, a bare settings
button. Right, under conversation and side pane, the **call bar**, only while in a call: at the
left where the call is (a signal icon in `success-text` or `warning-text`, "Sofa · Wohnzimmer" in
`body`, the time in `small`; pressed, it opens the call); in the middle the controls as buttons
`control-md`: microphone, headphones, camera, "Live gehen", and more ("…"); at the right the
danger button "Verlassen". A control that is on is quiet; one that is off has fill `tint-danger`,
a struck icon in `danger-text` and says "aus". Each control with settings has a small chevron
that opens its menu (device, quality). Under 960 wide the words go and the icons stay; on a phone
see 3.3. Keys: the shortcuts work everywhere (M, D by default; push to talk as set). Says:
"Mikrofon, switch, on", "Verlassen, button".

### 2.17 Empty, loading, error, forbidden

Every pane and page has all four and draws them with this one part, centred in the pane, at most 360
wide: an icon 24 in `muted`, a title in `head`, one or two sentences in `body` `muted`, and at most
one button.

- **Empty** says what will be here and offers the action that fills it ("Noch keine Nachrichten.
  Schreib die erste." with the composer below; "Keine Einladungen" with "Einladung erstellen").
  A filter without results says so and offers "Filter zurücksetzen".
- **Loading**: under 300 ms nothing changes; then skeletons in the shape of what comes (rows,
  message groups), in `field`, without movement. A spinner is only for a single control or tile.
- **Error** says what did not work, in the person's words, and offers "Erneut versuchen". What was
  typed stays. Without a connection the old content stays readable under a notice.
- **Forbidden** says what is missing ("Du brauchst das Recht »Kanäle verwalten«.") and who can
  give it, with no button that leads nowhere. A thing that is secret looks like a thing that does
  not exist ("Diesen Kanal gibt es nicht oder du hast keinen Zugriff.").

### 2.18 What the parts need from `view`

The prototype's vocabulary has no words for these; `kit` adds them once, for both back ends:
slider (a range with step), switch and checkbox (a button with a checked state), a group of
choices, select, progress, tooltip, drag to reorder and to resize (with the menu items as the
keyboard's way), swipe on a row, long press, a pointer position for menus, "focus this part" and
"scroll this row into sight" as effects, and "announce" for the screen reader.

## 3 Layout

Follows in the next version.

## 4 Screens

Follows in the next version.

## 5 Words

Follows in the next version.
