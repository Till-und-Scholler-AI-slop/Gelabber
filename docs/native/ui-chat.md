# UI spec: chat (ui-chat)

Target: egui 0.37 native client that matches the React web client pixel-for-pixel (SSIM >= 0.90).
Every value below was read from the source; file:line refs are relative to `web/src/`.
Units are CSS px at the default UI scale "Normal" (`--lr-ui-scale: 1`, `interface/preferences.ts:21`, `index.css:108-109,193-195`).
egui points == CSS px at scale 1 (set `pixels_per_point` to the OS scale factor only).

Conventions:
- `mix(A p%, B)` = CSS `color-mix(in srgb, A p%, B)` = per channel `A*p + B*(1-p)`. Already resolved below for both default themes.
- "alpha X" = `color-mix(..., X p%, transparent)` = colour X at opacity p. The table also gives the result composited on `--lr-bg`.
- Line height: Tailwind preflight sets `html { line-height: 1.5 }`, so every element without its own `line-height` uses 1.5 x font-size (`index.css:1` imports tailwindcss).
- `box-sizing: border-box` everywhere (preflight): widths and heights include padding and border.
- Fonts: `"Gelabber Inter"` = Inter 4.1 Variable (`fonts/InterVariable-latin.woff2`, `-latin-ext`, `-Italic-latin`; `index.css:46-78`). Weights used in chat: 400, 500, 600, 650, 700, 800. egui does not interpolate variable axes: ship static instances (or instance the variable TTF) at 400/500/600/650/700/800 plus Italic 400 (and Italic 700 for `***x***`). Monospace in code: CSS stack `ui-monospace, "SFMono-Regular", Menlo, Consolas, monospace` (`components/chat.css:526-530`); on Linux that resolves to the system `monospace` (normally DejaVu Sans Mono). Colour emoji: the system emoji font (Noto Color Emoji on Linux).
- Text rendering: `-webkit-font-smoothing: antialiased; text-rendering: optimizeLegibility; font-synthesis: none` (`index.css:88-90`). Never synthesize bold/italic.

---

## 1. Theme tokens (default presets)

Source: `theme/defaults.json`, `theme/presets.ts:5-21,227` (presets pass through `fixContrast`, which changes nothing for these two), `theme/model.ts:187-238` (`derivedColors`), `theme/model.ts:295-391` (`themeVariables`). Both presets use style `clear`.

### 1.1 Base + derived variables

| CSS variable | Dark ("Gelabber Dunkel") | Light ("Gelabber Hell") | Derivation |
|---|---|---|---|
| `--lr-bg` | `#17191a` | `#f8f5f0` | background |
| `--lr-panel` | `#1d2021` | `#f4f0e9` | panel |
| `--lr-surface` | `#272b2d` | `#ece7df` | surface |
| `--lr-rail` | `#131617` | `#eee9e1` | rail |
| `--lr-elevated` | `#252829` | `#fcfbf9` | dark: mix(panel, text 4%); light: mix(bg, #fff 60%) |
| `--lr-text` | `#eef0ee` | `#252829` | text |
| `--lr-muted` | `#a4abb1` | `#5c646b` | ensureContrast(muted) |
| `--lr-subtle` | `#93989b` | `#616467` | |
| `--lr-border` | `#2c3032` | `#dcd6cc` | border |
| `--lr-border-strong` | `#717475` | `#86837e` | |
| `--lr-accent` | `#f3b752` | `#e8a638` | accent (fill) |
| `--lr-accent-ink` | `#111111` | `#111111` | text on accent |
| `--lr-accent-text` | `#f3b752` | `#836026` | accent used as text/icon colour |
| `--lr-focus` | `#f3b752` | `#836026` | = accent-text |
| `--lr-hover` | `#2e3131` | `#e3e0da` | mix(panel, text 8%) |
| `--lr-selected` | `#443b2a` | `#f2e3c9` | mix(panel, accent 18%) |
| `--lr-online` / `--lr-online-text` | `#85d69b` / `#85d69b` | `#287a45` / `#277643` | |
| `--lr-warning` | `#d8a657` | `#a27e44` | |
| `--lr-danger` | `#f39b98` | `#a12b29` | danger text |
| `--lr-danger-bg` | `#8f302d` | `#b33b38` | danger fill |
| `--lr-on-danger` | `#ffffff` | `#ffffff` | |
| `--lr-backdrop` | `rgba(9,12,13,0.72)` | `rgba(37,40,41,0.45)` | modal backdrop |
| `--lr-shadow-1` | `0 8px 24px rgba(0,0,0,0.32)` | `0 8px 24px rgba(60,45,20,0.12)` | popovers |
| `--lr-shadow-2` | `0 18px 48px rgba(0,0,0,0.5)` | `0 18px 48px rgba(60,45,20,0.18)` | modals |

Radii (style `clear`, `theme/model.ts:290-294,327,374-381`): `--lr-radius-xs 3px`, `--lr-radius-sm`/`--lr-radius-small 5px`, `--lr-radius`/`--lr-radius-md 7px`, `--lr-radius-lg 10px`, `--lr-radius-xl 14px`, `--lr-radius-full 999px` (`index.css:127`). Tailwind bare `rounded` = 4px (no `--radius` override).

Tailwind neutral scale (used only by EmojiPicker/GifPicker utilities; `theme/model.ts:299-334`):
dark: 50-300 = text `#eef0ee`, 400-600 = `#a4abb1`, 700 = `#2c3032`, 800 = `#272b2d`, 900 = `#1d2021`, 950 = `#17191a`.
light: 50 `#f8f5f0`, 100 `#f4f0e9`, 200 `#ece7df`, 300 `#dcd6cc`, 400-600 `#5c646b`, 700-950 `#252829`.
The `dark:` variant is active when `<html class="dark">` (`theme/theme.ts:96`, `index.css:3`).

### 1.2 Avatar / tile tints (`--lr-tile-1..8`)

| # | Dark | Light |
|---|---|---|
| 1 | `#634336` | `#ead2c8` |
| 2 | `#635636` | `#eae0c8` |
| 3 | `#4e6336` | `#daeac8` |
| 4 | `#366349` | `#c8ead6` |
| 5 | `#365d63` | `#c8e5ea` |
| 6 | `#364963` | `#c8d6ea` |
| 7 | `#433663` | `#d2c8ea` |
| 8 | `#633653` | `#eac8dd` |

Person tint (`components/initials.ts:98-108`): FNV-1a over UTF-16 code points of the name:
```
h = 0x811c9dc5
for cp in name.code_points(): h ^= cp; h = imul(h, 0x01000193)   // u32 wrapping
h ^= h >> 16; h = imul(h, 0x45d9f3b); h ^= h >> 16
tile = (h % 8) + 1
```
(JS `for…of` iterates code points; `codePointAt(0)` gives the full scalar value.)
Initials (`components/initials.ts:2-9`): split trimmed name on whitespace, first code point of the first two words, uppercased; `?` if blank.

### 1.3 Resolved chat mixes (computed for both presets)

| Use | CSS | Dark | Light |
|---|---|---|---|
| Row hover / focus-within bg | mix(bg, text 3.5%) `chat.css:307-310` | `#1f2121` | `#f1eee9` |
| Message body text | mix(text 90%, muted) `chat.css:394` | `#e7e9e8` | `#2b2e30` |
| Reply author | mix(text 85%, muted) `chat.css:367` | `#e3e6e5` | `#2d3133` |
| Preview description | mix(text 85%, muted) `chat.css:650` | `#e3e6e5` | `#2d3133` |
| Highlighted row (jump target) | alpha accent 14% `chat.css:384-387` | `#362f22` | `#f6ead6` |
| Failed row bg | mix(danger-bg 8%, bg) `chat.css:445` | `#211b1c` | `#f2e6e1` |
| Failed row hover | mix(danger-bg 12%, bg) `chat.css:450` | `#251c1c` | `#f0dfda` |
| Mentioned row bg | mix(warning 9%, bg) `chat.css:2073` | `#28261f` | `#f0eae1` |
| Mentioned row hover | mix(warning 13%, bg) `chat.css:2078` | `#302b22` | `#ede6da` |
| Link underline | alpha accent 45% `chat.css:517` | `rgba(243,183,82,.45)` ≈ `#7a6033` on bg | `rgba(232,166,56,.45)` ≈ `#f1d19d` |
| Quote bar | alpha text 25% `chat.css:541` | ≈ `#4d4f4f` | ≈ `#c3c2be` |
| Spoiler hidden bg | mix(text 22%, bg) `chat.css:587` | `#464849` | `#cac8c4` |
| Spoiler revealed bg | alpha text 8% `chat.css:596` | ≈ `#282a2b` | ≈ `#e7e5e0` |
| Preview left border | mix(accent 70%, border) `chat.css:616-617` | `#b78f48` | `#e4b464` |
| Composer/search placeholder | mix(subtle 80%, panel) `chat.css:79,1440` | `#74797c` | `#868889` |
| Header search hover border | mix(border 82%, text 18%) `chat.css:85` | `#4f5354` | `#bbb7af` |
| Focused field border | mix(accent 70%, border) `chat.css:92,1399` | `#b78f48` | `#e4b464` |
| Drop-target outline | alpha accent 70% `chat.css:1404` | ≈ `#b18841` | ≈ `#edbe6f` |
| Upload badge bg | alpha panel 85% `chat.css:1276` | `rgba(29,32,33,.85)` | `rgba(244,240,233,.85)` |
| Send-summary bg | mix(danger-bg 10%, panel) `chat.css:1630` | `#282222` | `#eeded7` |
| Reaction hover border | mix(border 78%, text 22%) `chat.css:1785` | `#575a5b` | `#b4b0a8` |
| Reaction mine border | mix(accent 60%, border) `chat.css:1788` | `#a38145` | `#e3b973` |
| "Neu" divider line | alpha accent 60% `chat.css:1970` | ≈ `#9b783c` | ≈ `#eec682` |
| Unread bar bottom border | mix(accent 35%, border) `chat.css:248-249` | `#725f3d` | `#e0c598` |
| Mention chip bg | alpha accent 18% `chat.css:2064` | ≈ `#3f3524` (on hover row `#453c2a`) | ≈ `#f5e7cf` (hover `#efe1c9`) |
| Own mention chip bg | alpha warning 26% `chat.css:2069` | ≈ `#493e2a` (on mentioned row `#56472e`) | ≈ `#e2d6c3` (on mentioned row `#dcceb8`) |
| Jump pill shadow | `0 6px 20px #0000003d` (= rgba(0,0,0,.24)) `chat.css:209` | same | same |
| Hover action bar shadow | `0 4px 14px #00000029` (= rgba(0,0,0,.16)) `chat.css:776` | same | same |

Draw alpha colours as real alpha over whatever is beneath (row hover changes the backdrop).
Rounding: channels are rounded half-up (x.5 → up), as the browser does; e.g. focused border dark G = 183*0.7 + 48*0.3 = 142.5 → 143 (`#b78f48`), light message text R = 42.5 → 43 (`#2b2e30`). A banker's-rounding implementation gives `#b78e48` / `#2a2e30` — use half-up.
Also derived (live pill, §3.1): mix(live 45%, border) `#8b5245` / `#dc9f80`; mix(live 10%, bg) `#2e2321` / `#f5e6dc`; live hint strip mix(live 9%, bg) `#2c2220` / `#f5e7de`. Context target (§24.1): alpha accent 12% ≈ `#312c21` / `#f6ecda` on bg.

---

## 2. Type scale and motion

`index.css:98-107`:

| Token | Weight / size / line-height |
|---|---|
| `--lr-type-caps` | 600 11px / 1.3 |
| `--lr-type-meta` | 400 12px / 1.4 |
| `--lr-type-ui` | 500 13px / 1.35 |
| `--lr-type-body` | 400 14px / 1.5 |
| `--lr-type-title-sm` | 600 16px / 1.3 |
| `--lr-type-title` | 600 20px / 1.25 |

Motion (`index.css:133-144`): micro 100ms, fast 120ms, standard 180ms, large 240ms, exit 130ms; `--lr-ease` = cubic-bezier(0.2,0.8,0.2,1) (enter), `--lr-ease-standard` = cubic-bezier(0.2,0,0,1), press scale 0.97. Reduced motion (system or app switch) sets all durations to 0 (`index.css:173-192`).
Hover colour transitions: rows, message actions, menu items, reactions, composer icons, jump pill animate `background-color, border-color, color` over 100ms standard ease (`index.css:247-279`).

---

## 3. MessagePane layout

Source: `components/MessagePane.tsx:391-640`, `components/chat.css:95-100`, pages `pages/ChannelPage.tsx:86-150`, `pages/DmChannelPage.tsx:94-127`.

Vertical stack (flex column, `min-h-0 flex-1`, bg `--lr-bg`):

| # | Part | Height | Ref |
|---|---|---|---|
| 1 | Header `.lr-channel-header` | 52 (incl. 1px bottom border) | `chat.css:4-15`, `index.css:150` |
| 2 | `notice` (live-hint strip; hidden ≥801px) | 0 on desktop | `chat.css:1651-1660,2046-2050` |
| 3 | Inline notice "Lesestatus nicht gespeichert." (only on read-state error) | 8 margin + 6+18+6 | `MessagePane.tsx:428-435`, `chat.css:101-117` |
| 4 | List area (relative wrapper; holds unread bar, list, search overlay, jump pill) | flex 1 | `MessagePane.tsx:439-609` |
| 5 | `footer` = TypingBar | 28 fixed | `ws/live.ts:23`, `components/TypingBar.tsx` |
| 6 | `.lr-toast-space` | 0 without toasts; else toastH + min(toastH, 12) | `chat.css:1369-1375` |
| 7 | Composer `.lr-composer` | 60 idle (46 field + 14 bottom pad) | `chat.css:1361-1364` |

Pane widths (row/composer layout depends on them; shell columns from `index.css:146-149`: rail 64 + sidebar 224 = 288 left, member panel 248 right, shown in server channels at ≥1131px; DMs have no member panel):

| Viewport | Server channel pane | DM pane | Pane height (no call) | List area height (server/DM, idle composer, no notices) |
|---|---|---|---|---|
| 1280x800 | 744 | 992 | 800 | 800-52-28-60 = 660 |
| 1600x900 | 1064 | 1312 | 900 | 900-52-28-60 = 760 |

With an active call (`.has-active-media`) the workspace gets `padding-bottom: 64px` (`index.css:392-395`), so subtract 64 from the pane height.
Message text column width = pane width - 20 - 20 (row padding) - 36 (avatar) - 12 (gap) = pane - 88 → 656 / 976 (server) and 904 / 1224 (DM).
No breakpoint in this spec changes between 1280 and 1600; all `max-width: 800/640/520px` and `pointer: coarse` rules (Section 25) are inactive at both sizes.

### 3.1 Header (part owned by the pane)

`chat.css:4-28,45-93,1931-1939`, `MessagePane.tsx:394-426`, `index.css:344-362`.
- `.lr-channel-header`: flex row, align center, gap 10, height 52, padding `0 12 0 20`, border-bottom 1px `--lr-border`, bg `--lr-bg`, colour `--lr-text`.
- Server title: `.lr-channel-title-name` flex gap 10: `HashIcon` 18px (`SpeakerIcon` for voice) colour `--lr-muted`, then `h1` 15px / 650 / letter-spacing -0.1px, single line, ellipsis. (Server name line is hidden ≥801px.)
- Topic (v0.31, GEL-186; `components/ChannelTopic.tsx`, native `screens/chat/topic.rs`; a server channel that has one, in the chat of a voice channel too): after the name a button with the topic's first line as plain text, 13px muted, 1px `--lr-border` and 10 at its left, cut with an ellipsis; it gives way before the name does, and with less than 40 for it there is none. Tooltip "Ganzes Thema anzeigen". A click or Enter opens a popover under it, at most 440 wide, with the whole topic drawn as a message (§11) without link previews; Esc closes it. Under 801px there is no line: the name opens the details, which show the topic (§24.5).
- Chat of a voice channel (v0.16, GEL-211): beside the stage the pane has the title `ChatLinesIcon` 18 + "Chat", no Live pill and no member toggle, and a compact search; in place of the stage the title `SpeakerIcon` 18 + the channel's name + "Chat", a close button and the member toggle; see ui-voice §2.1.
- DM title: `.dm-peer-button` inline-flex gap 10, margin-left -6, padding 4 6, radius 7, hover bg `--lr-hover` (button height 40); tooltip "Profil von {peer}"; PresenceAvatar + `h1` (`pages/DmChannelPage.tsx:97-110`, `chat.css:29-42`).
  - PresenceAvatar (`components/PresenceAvatar.tsx:12-41`, `index.css:1308-1331`): Avatar `sm` 32px circle (initials 12px/600 on person tint) + dot absolute right 0 bottom 0, **10x10** (23% of 32 = 7.4, clamped by min 10), border 2px `--lr-bg` (border-box, so 6px fill), circle. Fill: online `o` → `--lr-online` (`#85d69b`/`#287a45`), away `i` → `--lr-warning` (`#d8a657`/`#a27e44`), offline `x` → `--lr-muted`. Tooltip "Online" / "Abwesend" / "Offline".
- Live pill (server text channels only, when someone in the server is live; part of the title fragment, `pages/ChannelPage.tsx:55-65`, `voice/LiveHint.tsx:72-89`, `chat.css:2004-2045,1689-1703`): `.lr-live-pill` inline-flex, align center, gap 8, height 30, **margin-left auto** (the search after it then gets margin-left 0), padding 0 4 0 6, border 1px mix(live 45%, border) = `#8b5245` / `#dc9f80`, radius 15, bg mix(live 10%, bg) = `#2e2321` / `#f5e6dc`, 12px, nowrap. Children:
  1. Badge `.lr-live-badge` "LIVE" (text "Live", uppercase): inline-grid centred, height 18, padding 0 6, radius 9, bg `--lr-live` (`#ff7b5c`/`#db5b24`), ink `--lr-on-live` (`#111111`), 10px/700, letter-spacing 0.4px (margin-right 0 inside the pill).
     After it the preview picture of the Live named first, if it has one and is not the own (GEL-222, ui-voice.md §9): 36×20, radius 4, cover; a pointer resting on it opens the preview card (ui-tokens-shell.md §5.7). Native: left out where the link would get under 20px.
  2. Link (ellipsis, colour text, underline on hover): `nameList(who)` + (" in {voice channel}" if known) + (" +{n}" for further live channels). `who` lists "Du" first if I am live, unknown members "Jemand"; nameList: "A", "A und B", "A, B und C", "A, B und {n} weitere" (`voice/roomSummary.ts:2-20`). Tooltip `liveSentence` + where: "Mia ist live in Lounge", "Mia und Lena sind live…", "Du bist live", "Du und Mia seid live".
  3. Button (only if I am not in that call, may join voice and someone other than me is live): "Zuschauen" (not in any call: joins and watches the Lives there from the start, `voice/watchLive.ts`) / "Zum Kanal" (in another call: only opens the channel, the room asks before it switches). While nobody but me is live: "Zum Live", which opens the call's channel (GEL-234). Neutral: padding 2 10, border 1px `--lr-border-strong`, radius 12, bg `--lr-surface`, hover `--lr-hover`, colour `--lr-text`, 12px/650 (height 24).
  Below 801px the pill is hidden and a `.lr-live-hint` strip under the header is used instead (not on desktop).
- Search field `.lr-header-search`: margin-left auto, width 200 (260 focused or non-empty, width animates 100ms), height 30, padding 0 10, gap 8, border 1px `--lr-border`, radius 7, bg `--lr-panel`, colour `--lr-muted`, 13px. `SearchIcon` 16. Placeholder "Suchen" in placeholder colour (§1.3). Right: `kbd` "Strg F" (mac "⌘ F") — margin-left auto, padding 0 5, border 1px `--lr-border`, radius 5, 11px, muted; hidden while text present. Hover: colour text, border `#4f5354`/`#bbb7af`. Focus: border `#b78f48`/`#e4b464`. Tooltip "Wörter, eine Phrase in Anführungszeichen oder Filter wie from: und has:". It suggests filters and their values below itself (§24). Strg/⌘+F focuses it for the open conversation, Strg/⌘+Umschalt+F for the whole server or all DMs (§24); Esc clears, then blurs.
- Then pin list, notification bell and member toggle (`.lr-header-icon` 32x32, radius 7, muted, hover/on bg `--lr-hover` + text; `chat.css:1982-1995`). Header gap 10 between all children.
  - Pin list (v0.24, GEL-116; server channels and DMs): `PinIcon` **16**, tooltip "Angepinnte Nachrichten", on while the list (§24.3) is open. Its dot (8px, `--lr-accent`, 2 from the top right corner, 2px ring `--lr-bg`) says that someone else pinned a message since this account last opened the list; the button is then named "Angepinnte Nachrichten, neu angepinnt".
  - Details (v0.24, GEL-148; server channels and DMs): `InfoIcon` **16**, tooltip "Details", on while the panel (§24.5) is open. A click on the conversation's name does the same; in a DM the avatar before it opens the profile. Web: not under 801px, where the name opens the panel.
  - Bell (server channels and DMs, `components/NotificationSettingsDialog.tsx:318-327`): `BellIcon` **16** (`M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9`; `M10.3 21a1.94 1.94 0 0 0 3.4 0`) or, when muted, `BellOffIcon` 16 (`M8.7 3A6 6 0 0 1 18 8a21.3 21.3 0 0 0 .6 5M17 17H3s3-2 3-9a4.67 4.67 0 0 1 .3-1.7`; `M10.3 21a1.94 1.94 0 0 0 3.4 0M2 2l20 20`). Tooltip "Benachrichtigungen" / "Stummgeschaltet".
  - Member toggle (server channels only, `components/MemberPanel.tsx:23-40`): `UsersIcon` **18** (circle (9,7.5) r3.5; `M2.5 20a6.5 6.5 0 0 1 13 0M16 4.5a3.5 3.5 0 0 1 0 6.5M18 14a6 6 0 0 1 3.5 6`). `.is-on` (bg `--lr-hover`, colour text) while the panel is shown — i.e. ON by default. Tooltip "Mitgliederliste ausblenden" / "Mitgliederliste einblenden". Hidden ≤1130px.
  - Header x-layout at server pane 744 (no live pill): 20 pad | title | auto | search 200 | 10 | pins 32 | 10 | details 32 | 10 | bell 32 | 10 | toggle 32 | 12 pad → search left edge = 744-12-32-10-32-10-32-10-32-10-200 = 364.

---

## 4. Message list container

`MessagePane.tsx:643-879`, `components/useMessageScroll.ts`.

- Scroll container: flex column, `overflow-y: auto`, `overscroll-behavior: contain`, no scroll anchoring. Content box has `margin-top: auto` so a short history sits at the bottom (`MessagePane.tsx:809-815`).
- Virtualised (overscan 12, `useMessageScroll.ts:96-102`). Each virtual item = [history start if first & nothing older] + [day divider] + ["Neu" divider] + MessageRow, stacked with no extra gaps (`MessagePane.tsx:816-865`).
- Stick to bottom: at the end it stays pinned as content grows; "at latest" = distance to end ≤ 16px (`useMessageScroll.ts:110-138`). Older page loads when the first rendered index ≤ 4 and the reader has scrolled up (`useMessageScroll.ts:347-356`).
- Keys (not while typing in a field): PageUp/PageDown scroll by a page, Home to the oldest loaded row, End to the newest; ArrowUp, PageUp and Home release the stick to the bottom, End sets it again (`useMessageScroll.ts:397-413`).
- Top loading row `.lr-list-loading` — always present (when there are items or older pages) so the list never shifts: min-height 32, padding 8 16, 12px / 16px line height, muted, centred; text "Ältere Nachrichten…" while loading, else empty (`MessagePane.tsx:802-808`, `chat.css:168-175`).
- Load error block `.lr-list-state` (padding 12 16, centred, 13px, colour text): "Nachrichten konnten nicht geladen werden." or "Ältere Nachrichten konnten nicht geladen werden." + button "Erneut laden" `.lr-button-secondary` (margin-top 8, padding 5 12, border 1px `--lr-border`, radius 7, bg `--lr-panel`, 13px; hover bg `--lr-hover`; disabled: text `--lr-subtle`, not-allowed cursor) (`MessagePane.tsx:785-801`, `chat.css:119-129,176-189`).
- First load skeleton: `SkeletonRows count=6 avatars`, container padding 8 20 16; rows column gap 16; each row: flex, align start, **gap 12** between the 32px circle and a column (flex 1, gap 8) of two 10px-high bars (row height 32; block = 6*32 + 5*16 = 272 + padding 24 = 296, sitting at the bottom of the list area), widths 22% and LINE_WIDTHS[(i+1)%6] with LINE_WIDTHS = 38%, 86%, 62%, 74%, 48%, 92%; bar radius 5, fill `--lr-surface` with a shimmer gradient of alpha text 6% moving over 1.4s linear; whole region fades in after 150ms over 180ms (`components/ui/Skeleton.tsx:27-50`, `ui.css:538-577`, `chat.css:138-140`). When loaded, the content fades in (opacity 0→1, 120ms ease-out, `ui.css:621-628`).
- Jump-to-original highlight: row bg alpha accent 14% for 2000ms, fading out over 0.6s ease-out (`useMessageScroll.ts:330-344`, `chat.css:384-387`); scrolls the row to the centre.

### 4.1 History start (above the oldest message)

`MessagePane.tsx:892-921`, `chat.css:142-167`.
- Container: flex column, align start, gap 4, padding 24 20 8.
- Server channel: `h2` flex gap 6, font 600 20px / 1.25, colour text: `HashIcon` 20px muted + channel name. `p` "Anfang des Kanals." font 13px / 1.35 weight 400, muted.
- DM: Avatar size `lg` = 64px circle, initials 20px/600 (`index.css:1293-1296`), margin-bottom 8 (+ the 4 gap); `h2` peer name (no icon); `p` "Anfang der Unterhaltung."
- Height (server): 24 + 25 + 4 + 17.55 + 8 ≈ 78.5, plus what follows.
- Chat of a voice channel: `SpeakerIcon` 20px in place of the hash, `p` "Anfang des Chats dieses Sprachkanals."; padding 24 16 8 in the column.
- (GEL-103) Under that line, in a server channel or a voice channel's chat:
  - A limited channel: `p` "Dieser Kanal ist für {summary}." in the same style (wraps to the row width; + 4 gap + its height), `{summary}` the role names by position, then the single members' names, joined with ", ", as the channel dialog's "Zugriff" reads them; with neither left "Dieser Kanal ist nur für den Inhaber.". Nothing for an open channel or a DM.
  - A row of sm secondary buttons (`control::SM` 32 tall, gap 8, margin-top 8 + the 4 gap): **"Kanal bearbeiten"** for whoever manages channels (`manage_channels`, the owner and administrators), which opens the channel dialog the channel row's menu opens; **"Leute einladen"** in an empty channel (no message, none older) while the user is the server's only member and may invite (`create_invites`), which opens the invite dialog the server menu opens. No row without either.
  - Desktop: `chat/start_note.rs` (`StartNote::of`, a pure function of the server, the channel, whether it is empty and the server's version).

### 4.2 Empty channel

`MessagePane.tsx:871-876`, `chat.css:119-136`. When loaded with zero messages: `.lr-list-empty` (padding-bottom 16, 13px muted) containing History start, then `p` "Noch keine Nachrichten. Schreib die erste." left-aligned, padding 0 20, 13px muted (line height 19.5). Sits at the bottom of the list area (above typing bar).

---

## 5. Dividers

`MessagePane.tsx:833-846`, `chat.css:1941-1977`, `components/messageTime.ts:5-33`.

| | Day divider `.lr-day-divider` | Unread divider `.lr-new-divider` |
|---|---|---|
| When | first item, or local calendar day (Y-M-D in local TZ) differs from previous message | before the first unread row (`messages/pages.ts:244-270`) |
| Layout | flex row, align center, gap 12 | same |
| Padding | 14 20 6 | 6 20 2 |
| Text | 12px / 600, muted, line h 18 | 11px / 700, UPPERCASE, letter-spacing 0.4px, `--lr-accent-text`, line h 16.5 |
| Lines | 1px `--lr-border` on BOTH sides, each flex 1 | ONE line on the LEFT only (flex 1), alpha accent 60%; the label "NEU" sits at the right edge |
| Total height | 38 | 24.5 |
| Label | `dayLabel()` | "Neu" (rendered uppercase "NEU"); accessible label "Neue Nachrichten" |

`dayLabel` (de-DE): today → "Heute", yesterday → "Gestern", same year → `{weekday long}, {day numeric}. {month long}` e.g. "Mittwoch, 21. Oktober"; other year adds year: "Dienstag, 4. März 2025". Redraws at local midnight (`useLocalDay`).
A row after either divider is never "continued" (`MessagePane.tsx:822-823`).

---

## 6. Unread bar (opened with unread messages)

`MessagePane.tsx:443-481`, `chat.css:239-296`. Shown only if the list opened at the first unread row and no search/context overlay is open.
- Absolute at the top of the list area (overlays list, z 6), full width; flex row, align center, gap 8 (`--lr-space-2`), min-height 36, padding 2 12 2 20, border-bottom 1px `#725f3d` / `#e0c598`, bg `--lr-selected` (`#443b2a`/`#f2e3c9`), font 13px / 1.35 / weight 400, colour text. Rendered height **37** (2 + 32 button + 2 + 1 border exceeds the 36 min-height). Region label "Ungelesene Nachrichten".
- Text `p` (flex 1, single line, ellipsis): bold (600) "1 neue Nachricht" | "{n} neue Nachrichten" (n>99 → "99+") + normal " seit {formatWhen(first unread)}".
- Button 1: `Button size=sm variant=secondary` "Springen": min-height 32, padding-inline 12, gap 8, border 1px `--lr-border-strong`, radius 5, bg `--lr-surface`, font 500 13px/1.35, text colour; hover bg `--lr-hover`; press scale 0.97 (`ui.css:12-64`).
- Button 2: `variant=ghost` "Als gelesen markieren" + `kbd` "Esc" (margin-left 6, padding 0 4, border 1px `--lr-border-strong`, radius 3, 400 11px/1.4, muted). Ghost: transparent, hover `--lr-hover`.
- Esc anywhere (no dialog open, not in a field that consumed it) marks the conversation read; Shift+Esc the whole server (`MessagePane.tsx:201-229`).

---

## 7. "Jump to latest" / new messages pill

`MessagePane.tsx:595-608`, `chat.css:191-236`.
- Shown when not at the end and the list has items (no overlay).
- Absolute, horizontally centred in the list area, bottom 10, z 5; inline-flex, align center, gap 7, height 32, padding 0 14, border 1px `--lr-border`, radius 16, bg `--lr-surface`, colour text, 13px / 600, nowrap, shadow `0 6px 20px rgba(0,0,0,.24)`. Icon `ArrowDownIcon` 15px.
- Labels: none new → "Zu den neuesten Nachrichten"; 1 → "1 neue Nachricht"; n → "{n} neue Nachrichten" (counts messages by others that arrived since leaving the end; `messages/pages.ts arrivedSince`).
- Hover: bg `--lr-hover`. With news (`.has-news`): border transparent, bg `--lr-accent`, colour `--lr-accent-ink` (#111111); hover brightness 1.08.
- Enter: fades from opacity 0 and translateY +6px over 180ms enter ease.
- Click scrolls to the end.

---

## 8. MessageRow

`components/MessageRow.tsx:336-537`, `chat.css:298-400,418-510,2072-2079`.

### 8.1 Grouping (`messages/pages.ts:272-286`)

A message is **continued** (compact, no avatar/name) iff all hold: there is a previous message; message has no `reply` and no `forward`; same `author.id`; `0 ≤ created_at - prev.created_at < 5 min`; AND no day divider and not the first-unread row before it (`MessagePane.tsx:822-823`). A message being edited always renders as a group head (`MessageRow.tsx:380`).

### 8.2 Group head row geometry

Row = flex row, `align-items: flex-start`, gap 12 (`gap-3`), `position: relative`, padding **6 20 4** (`chat.css:299-302`), full pane width.

| Element | Spec |
|---|---|
| Avatar | 36x36 circle (overrides the `sm` 32px), margin-top 2. Image (cover, circular) if `avatar_url` loads; else initials 12px / 600, colour `--lr-text`, bg = person tint (§1.2). `chat.css:311-315`, `index.css:1234-1253,1302-1307` |
| Content column | flex 1, min-width 0 |
| (optional) Reply header, or the label of a forwarded message | §9, §9.1 |
| Author line | flex, wrap, `align-items: baseline`, gap 8: author name + time |
| Author name | 14px / 650, colour `--lr-text`, line h 21. Not truncated (wraps). |
| Time | 11px / 400, `--lr-muted`, `formatWhen()`; tooltip `formatFull()`, on the web's touch screens by a tap (v0.31, GEL-343) |
| Body `.lr-message-text` | margin-top 1, 14.5px / 1.5 (21.75 line), weight 400, colour message-text mix (§1.3), `white-space: pre-wrap`, `overflow-wrap: anywhere`. Rendered markdown (§11) + edited marker |
| Edited marker | span with text "(bearbeitet)" (NO leading space; the 4px gap is `margin-left: 4`), inline right after the last content glyph, 11px, muted; tooltip "Bearbeitet am {formatFull(edited_at)}" (`MessageRow.tsx:328-335`, `chat.css:396-400`). Shown in group heads and continued rows alike. |
| Then | GIF (§14) → attachments (§13) → link previews (§15) → reactions (§16) → send failure (§18) |

Typical heights: single-line head = 6 + 21 + 1 + 21.75 + 4 = **53.75**; with reply header +22 (20 + 2 margin) = 75.75. Text x-offset = 20 + 36 + 12 = 68 from the pane's left edge. Avatar top = row top + 8.
If content is empty and there is no GIF, an empty `.lr-message-text` is still rendered (attachment-only message keeps a 1px margin, 0-height text) (`MessageRow.tsx:504-512`).

### 8.3 Continued row

`MessageRow.tsx:380-429`, `chat.css:303-306,316-332`.
- Padding **1 20 1**. Left column = `.lr-message-gutter`: width 36, padding-top 4, right-aligned, 10.5px, line height 18, muted; content `formatClock()` ("14:02"); `visibility: hidden` until the row is hovered or has focus. Hidden entirely (empty) while sending.
- Content column: body (margin-top 1) + same attachments/previews/reactions; send status shown as its own line under the body (`.lr-message-status-line`, margin-top 2).
- Single-line height = 1 + 1 + 21.75 + 1 = **23.75**.

### 8.3.1 Compact display and message text size (v0.31, GEL-240)

Two settings of the device change the conversation's rows ("Nachrichtenanzeige", "Textgröße der Nachrichten", see the settings). A message shown in its context (§4) keeps the cozy rows, as it has no day lines, and takes the text size.

Text size: the factor times every size of the message text: body, emoji-only messages, headings, subtext, inline code, code blocks' lines, list indents and chips. The name, times, "(bearbeitet)", the code block's bar, reply headers, reactions, polls, system lines and the editor keep theirs.

Compact, on the web by `data-message-display="compact"` on the list and the same DOM:
- Every row: padding-y **1**; no avatar, its 36px column stays. Action bar at top −16, saved mark at top 7.
- Reply header: margin-top 4. It stays above the line, as does the label of a forwarded message.
- Then one line, margin-top 1: the name (14px / 650, role colour and marks), the server tag, the status of a send that waits or failed (§18), each followed by 8px, then the text, all on one baseline. The text's further lines start at the column's left edge.
- A quote, heading, list, code block, poll, editor or picture starts on the next line; the name then has a line of its own.
- Time: `formatClock()` right-aligned in the avatar column, 10.5px muted, on the line's baseline; tooltip `formatFull()`. While sending, the spinner stands there without words. Screen readers get the same name, time and text as in the cozy display.
- Continued rows are those of §8.3.
- Single-line height = 1 + 1 + 21.75 + 1 = **24.75**.

### 8.4 Row states

| State | Visual | Ref |
|---|---|---|
| Hover or focus-within | bg row-hover (`#1f2121` / `#f1eee9`); gutter time visible; action bar visible | `chat.css:307-310,328-332,783-787` |
| Mentions me (not mine; `mentions` contains my id or `mention_everyone`) | bg mentioned (`#28261f`/`#f0eae1`), left inset bar 2px `--lr-warning` (full row height, at x 0); hover bg `#302b22`/`#ede6da` | `chat.css:2072-2079`, `MessageRow.tsx:91` |
| Jump highlight | alpha accent 14% bg, 2s | §4 |
| Sending (`tmp:` id) | body, attachments and GIF at opacity 0.7; time replaced by status "Wird gesendet…" (§18) | `chat.css:418-423` |
| Failed | bg `#211b1c`/`#f2e6e1`, inset left bar 3px `--lr-danger-bg`; hover `#251c1c`/`#f0dfda`; upload badges hidden | `chat.css:444-451,502-504` |
| Live arrival | row animates from opacity 0, translateY +3px over 180ms enter ease | `chat.css:426-438` |
| Own message confirmed by server | body/attachments/GIF animate opacity 0.7 → 1 over 180ms | `chat.css:429-443` |

### 8.5 Timestamps (`components/messageTime.ts`, locale de-DE, local time zone)

| Function | Format | Example |
|---|---|---|
| `formatWhen` (next to name, unread bar, search hits) | today: `HH:mm`; other day: `dd.MM., HH:mm`; another year: `dd.MM.yyyy, HH:mm` | "14:02", "21.10., 14:02", "21.10.2025, 14:02" |
| `formatClock` (continued gutter) | `HH:mm` (2-digit) | "09:05" |
| `formatFull` (tooltips) | dateStyle full + timeStyle short | "Mittwoch, 21. Oktober 2026 um 14:02" |
| `dayLabel` | §5 | "Heute", "Gestern", "Mittwoch, 21. Oktober", "Dienstag, 4. März 2025" |

"today" in `formatWhen` = same local Y/M/D as now. Invalid dates render "".

The clock is the account's (v0.32, GEL-260; `User.time_format`, `i18n/format.ts`, native `gelabber_i18n::intl::format_time`): `auto` and `h23` as above, with `h12` "2:02 PM" in German and "2:02 pm" in English, without a leading zero ("9:05 am", "12:05 am"). In the avatar's column (a continued row, and every row of the compact display) it stays on one line and runs left into the row's margin; the saved mark then stands in the 12px gap between the time and the text. German puts "Uhr" only after a 24-hour time (`formatOClock`). It holds for every time of day, in both clients; durations stay as they are. The desktop's time fields then take "8:00 pm" (or "20:00") and ask for am or pm when "8:00" lacks it; the web's native fields follow the browser.

---

## 9. Reply header (inside the group head, above the author line)

`MessageRow.tsx:600-632`, `chat.css:342-383`.
- Button (or `p` if deleted): flex, align center, gap 6, max-width 100%, margin-bottom 2, no padding/border/bg, colour muted, 12.5px, line height 20, left-aligned.
- Children: `ReplyIcon` 13px; author name (600, colour reply-author mix, no shrink); excerpt (single line, ellipsis, shrinks). If the excerpt exists and the original had an attachment or GIF, a `PaperclipIcon` 12px follows inline (margin-left 4, vertical-align -1px).
- Excerpt = `reply.excerpt` with `<@id>` and `<#id>` tokens shown as `@Name` and `#name`, and times as date and time; else "GIF", "Sprachnachricht (0:42)" (`voice_ms`, §13.9) or "Anhang".
- Hover/focus: excerpt colour → `--lr-text`. Click jumps to the original (scroll + highlight, or opens the context view).
- Deleted original: italic, default cursor: icon + "Die ursprüngliche Nachricht wurde gelöscht."
- Avatar aligns with the reply header line (row `align-items: flex-start`).

---

### 9.1 Forwarded message (v0.24, GEL-151)

`MessageRow.tsx` (`ForwardHeader`); desktop `ForwardLine` in `row.rs`. In the place and the look of the reply header: `ForwardIcon` 13, "Weitergeleitet · #{channel} · {formatWhen(forward.created_at)}" (12.5px muted; the channel is cut with an ellipsis; the time has `formatFull` as its tooltip), then the button "Zum Original" (text colour, underlined). A direct message has no server: "Direktnachricht" in place of the channel. Without `forward.origin` (the reader does not see the original's conversation) it is "Weitergeleitet · {time}" and no button. "Zum Original" opens the original's message link, so one that was deleted or is out of reach ends as any such link does. The author, the text and the files under it are the forwarding message's own.

A forwarded message always renders as a group head; the next message of its author may continue it. It is never edited: no "Bearbeiten" in menu, bar or under "E", ArrowUp in the empty composer skips it, and its pictures have no "Alt-Text bearbeiten". "Löschen" is as for any message.

**The dialog** "Nachricht weiterleiten" (`ForwardDialog.tsx`, desktop `chat/forward.rs`), from the menu's "Weiterleiten":

- One line of the original: author (600) and text as plain text, else "GIF" or the files' names, a spoiler file's as "Spoiler" in the desktop app.
- Search field "Kanal oder Person" (focused first) over the quick switcher's list and ranking, without the servers and the unread marks; the conversation with the newest message first. Only where the person writes as far as the client knows: `send_messages` (and `send_files` for a message with files), the channel's "Schreiben" list, no timeout or waiting period, no blocked or deleted person; a message request of one's own takes text alone. The conversation the message is in is listed too.
- A row is a toggle with `CheckIcon` 16 in `--lr-accent`; ↑, ↓ and Enter work as in the quick switcher. A pick empties the search. Under the list each chosen conversation is a chip with "{name} entfernen", in sight whatever the search shows. With five chosen the other rows are disabled (50 %) and "Höchstens 5 Unterhaltungen." shows.
- "Kommentar (optional)": at most 2000 characters. It follows the message as an ordinary message of its own.
- "Link kopieren" copies the message's link; "Senden" is disabled while nothing is chosen. The conversations get it one after another.
- What went through leaves the choice. One that failed stays chosen with "{name}: {reason}" (the reasons of §18, for the message itself "Diese Nachricht lässt sich nicht weiterleiten." or "Diese Nachricht gibt es nicht mehr."), or "{name}: Weitergeleitet, aber der Kommentar fehlt. {reason}". "Senden" then sends only what is missing, with the same nonces. Once all is through, the dialog closes with the toast "Weitergeleitet.". Closed while it sends, it sends on and says in toasts what failed.
- "Weiterleiten" is not offered for polls, lines of the server's, a preview of the server as a role, and in a DM with a blocked person.

## 10. Hover action bar and actions menu

### 10.1 Bar (`MessageRow.tsx:287-312`, `ReactionBar.tsx:123-143`, `chat.css:764-806`)

- Absolute: top **-14** (continued rows **-16**), right **16**, z 2. Flex row, gap 2, padding 2, border 1px `--lr-border`, radius 7, bg `--lr-panel`, shadow `0 4px 14px rgba(0,0,0,.16)`.
- Opacity 0 + no hit-testing until row hover/focus-within; fades 120ms.
- Buttons `.lr-message-action`: 30x28, radius 5, centred icon, colour muted; hover or menu-open: bg `--lr-hover`, colour text. `aria-disabled` → opacity 0.5.
- Order (each only if allowed): 1-3) the three quick reactions (if can react: `add_reactions` on a server, also without `send_messages`, in a DM no flag; GEL-177, GEL-329): the emoji as text 16px, line height 1; pressed (my reaction is on the message): `aria-pressed`, bg `--lr-selected`; labels "Mit {e} reagieren" / "Reaktion {e} entfernen"; a click toggles that reaction at once. The three are the account's most used reactions on this device (GEL-181's usage, kind `reaction`), filled up from 👍 ❤️ 😂, taken once when the conversation opens so the bar never reorders under the pointer (`messages/quickReactions.ts`, `chat/row.rs` `quick_reactions`) 4) "Reaktion hinzufügen" `SmileIcon` **16** (if can react) 5) "Antworten" `ReplyIcon` 14 (if can send) 6) "Nachricht bearbeiten" `PencilIcon` 14 (own, not a GIF without text, not system) 7) "Löschen" `TrashIcon` 14 in `--lr-danger`, only while Shift is held on an own message that may be deleted and no message menu is open; no tab stop (`tabIndex=-1`), tooltip "Löschen (Umschalt: ohne Nachfrage)"; a click with Shift still held deletes without asking, otherwise the confirmation opens (`components/shiftHeld.ts`) 8) "Weitere Aktionen" `MoreIcon` 14 (always, always last). Tooltips = labels, but "Nachricht bearbeiten" shows "Bearbeiten" as the message menu names it (GEL-250).
- Size: width = n × 32 + 4: 7 buttons (own message) → 228x34; 8 (with "Löschen") → 260x34; 6 (someone else's message) → 196x34; 1 (cannot send) → 36x34. Overlaps the previous row by 14 (16) px.
- Bar exists only when the row is not pending/editing and something is possible.

### 10.2 Menu (Popover anchored to "Weitere Aktionen", also right-click on the row)

`components/MessageActionSheet.tsx`, `components/ui/Popover.tsx`, `ui/popoverPosition.ts`, `ui.css:636-661`, `chat.css:831-908`.
- Placement bottom-end: top = anchor.bottom + 6; right edges aligned; flips above (top = anchor.top - 6 - height) if it does not fit below within 8px of the window bottom and does fit above; clamped 8px inside the window (`ui/popoverPosition.ts:9-58`). transform-origin = point on the edge facing the anchor, under the anchor's horizontal centre.
- Anchor: the "Weitere Aktionen" button, OR — for a right-click on the row — the **whole row element** (not the cursor): the menu then opens under the row's bottom edge, right-aligned with the row's right edge (= pane right edge), flipping above the row if needed (`MessageRow.tsx:257-283,313-321`). On the web a right-click on a link, a link preview's picture, video, audio, input/textarea, or with a text selection keeps the browser's menu.
- Surface: fixed, min-width 180, max-width min(360, vw-16), padding 8, border 1px `--lr-border`, radius 10, bg `--lr-elevated`, shadow-1. Opens with opacity 0→1 and scale 0.96→1 (180ms), origin at anchor.
- Content `.lr-message-menu` column, min-width 220:
  - Quick reactions row (if can react): flex wrap, gap 4, padding 2 2 8, margin-bottom 4, border-bottom 1px `--lr-border`. Buttons 36x36 circles, bg `--lr-surface`, muted, emoji 18px: 👍 ❤️ 😂 😮 😢 🎉, then "+" `PlusIcon` 18 ("Andere Reaktion auswählen"). Hover bg `--lr-hover` + colour text. Already given: bg `--lr-selected` + inset 1px ring `--lr-accent`; label "Reaktion {e} entfernen" (else "Mit {e} reagieren"). Row width 7*36 + 6*4 + 4 = 280 → menu outer width 298 (280 + 2*8 padding + 2*1 border). Without the reactions row the content is min-width 220 → outer 238.
  - Menu height with all parts: 8 + (2+36+8+1) + 4 + 3*32 + (4+1+4) + 32 + 8 + 2 = 206.
  - Items `.lr-message-menu-item`: flex, gap 10, min-height 32, padding 0 10, radius 5, 500 13px/1.35, colour text, icon 18 muted. Hover bg `--lr-hover`. Labels: "Antworten" (ReplyIcon), "Weiterleiten" (ForwardIcon, GEL-151, §9.1), "Bearbeiten" (PencilIcon), "Reaktionen ansehen" (SmileIcon; only with reactions, GEL-100, §16), "Text kopieren" (CopyIcon); after the message's link "Nachricht anpinnen" or, when it is pinned, "Nachricht abpinnen" (PinIcon, v0.24, GEL-116), for who may pin; then "Für später speichern" or "Aus „Gespeichert“ entfernen" (BookmarkIcon) and "Erinnern…" or "Erinnerung ändern…" (ClockIcon, v0.24, GEL-120, §24.4), not on a line the server wrote nor in a role preview.
  - Divider (margin 4 0, 1px top `--lr-border`), then "Löschen" `TrashIcon` 18 in `--lr-danger` (tooltip "Löschen (Umschalt: ohne Nachfrage)").
- A finger held on a link, a picture or a GIF, web only (v0.31, GEL-343; `pressedOn.ts`): the sheet starts with its entries, above the quick reactions, with a divider below. A picture or GIF has the entries of the next point and "Teilen…" `ShareIcon` (the file, where the browser shares files; "Bild wird geladen…" meanwhile, "Zum Teilen noch einmal tippen" when the browser wants a fresh tap). A link has its address (three lines at most), "Link kopieren" `LinkIcon` and "Link öffnen" `ExternalIcon` (as a tap on the link, with the question before other sites). A link preview's picture has both, the picture's first.
- Right-click on a file of the message (GEL-132; the web: on a picture), below the quick reactions with a divider below: "Bild kopieren" `CopyIcon` (the original; the web as PNG, and only where the browser can copy pictures), "Link kopieren" `LinkIcon` (`{instance}/api/attachments/{id}`, needs a session), "Original öffnen" `ExternalIcon`, "Bild speichern" `DownloadIcon`. The desktop app offers "Link kopieren" and "Speichern" for other files. The message's own entry is then called "Nachrichtenlink kopieren".
- Copy toast: "Text kopiert." / error "Der Text konnte nicht kopiert werden."; "Bild kopiert." / "Das Bild konnte nicht kopiert werden."
- Delete confirm dialog: title "Nachricht löschen?" (own) or "Nachricht von {name} löschen?", confirm "Löschen". Its body (v0.24, GEL-108; `MessageExcerpt.tsx`, `delete_question.rs`): a box (padding 10 12, radius 7, bg `--lr-surface`) with the author (600) and the time (12px muted), the message's first three lines as plain text, at most 200 characters, spoilers as ▒▒▒ (a voice message, GIF, poll or line of the server's by what it is), and "{n} Anhang/Anhänge" (12px muted); then "Das lässt sich nicht rückgängig machen." and "Halte Umschalt gedrückt, um diese Frage zu überspringen." (12px; not on touch-only devices).
- Pin confirm dialog (v0.24, GEL-116): title "Nachricht anpinnen?", the same box, "Alle in dieser Unterhaltung finden sie dann unter „Angepinnte Nachrichten“.", confirm "Anpinnen" (primary). Unpinning asks nothing.
- Below 640px or touch: bottom sheet titled "Nachricht von {author}" (not relevant on desktop).

---

## 11. Message markdown

Parser `messages/markdown.ts` (port 1:1), renderer `messages/MessageContent.tsx`, styles `chat.css:512-599`.

### 11.1 Parser rules

- Blocks (`markdown.ts:57-132`): fenced code ```` ```lang\n…``` ```` (lang `[A-Za-z0-9_+#.-]{1,32}` followed by newline, lower-cased; empty/whitespace body → not a code block); a newline right before the opening fence and right after the closing fence is dropped. Lines starting `"> "` are quote lines (consecutive ones join); a line starting `">>> "` quotes the rest of the message. Everything else: paragraph(s) — consecutive plain lines join with "\n".
- Inline (`markdown.ts:135-229`): `\x` escapes (x not alphanumeric/space); `` `code` `` (n-backtick runs, one surrounding space stripped when length>2); `<@uuid>` mention; `<#uuid>` channel and `<t:unix>` / `<t:unix:style>` time (v0.23, GEL-338); `<http(s)://…>` / `<mailto:…>` link without preview; `@everyone` / `@here` (not after a letter/digit/`_@/-`, not followed by letter/digit/`_@-`); bare `http(s)://` URLs (not after an alphanumeric; trailing `.,:;!?'"*_~|` and unbalanced `)`/`]` trimmed); marks, longest first: `**` bold, `__` underline, `~~` strike, `||` spoiler (around a fenced code block it holds the whole block, v0.24, GEL-112), `*` / `_` italic (with the open/close rules in `opens`/`findCloser`, `markdown.ts:231-294`); nesting depth max 8. No headings, lists, tables, images.
- Only http/https (with host) and mailto (with path) become links (`markdown.ts:364-375`).

### 11.2 Rendering (all inside `.lr-message-text`: 14.5px/1.5, pre-wrap)

| Node | Rendering |
|---|---|
| Paragraph | inline run (newlines are hard breaks) |
| Bold `**` | weight 700 (`font-weight: bolder` from 400) |
| Italic `*`/`_` | Inter Italic |
| Underline `__` | underline (text colour) |
| Strike `~~` | line-through |
| Inline code | mono, **0.88em = 12.76px**, padding 1 4, radius 5, bg `--lr-panel`, border 1px `--lr-border` (`chat.css:526-536`) |
| Link | colour `--lr-accent-text`, underline in alpha accent 45%, underline offset 2px; hover underline = currentColor. Opens in the system browser. Text = the URL as written. |
| Quote | block, margin 2 0, padding-left 10, left border 3px alpha text 25% (`chat.css:537-542`) |
| Code block | block, max-width 100%, margin 4 0, border 1px `--lr-border`, radius 5, bg `--lr-panel` (`chat.css:543-557`). Top bar: flex space-between, gap 8, padding 2 6 0 10, 11px muted: left = lang (or empty), right = button (inline-flex gap 4, padding 2 6, radius 5, muted; hover bg `--lr-hover` + text) with `CopyIcon` 13 + "Kopieren"; after copy: `CheckIcon` 13 in `--lr-online-text` + "Kopiert" for 1500ms; on failure "Kopieren nicht möglich" for 1500ms (`MessageContent.tsx:167-217`, `ui.css:146-172`). Body `pre`: padding 2 10 8, glyphs mono 12.76px, `white-space: pre`, horizontal scroll. **Line pitch ≈ 21.03px, not 18.5**: preflight gives `pre` itself `font-size: 1em` (14.5px mono) and `line-height: 1.45` is set on `pre`, so its strut is 14.5×1.45 = 21.03 and dominates the 12.76px `code` boxes (`chat.css:526-530,551-557`). Bar height ≈ 2 + 20.5 (button: 2+16.5+2) = 22.5; block height ≈ 2 border + 22.5 + 2 + n×21.03 + 8. |
| Spoiler | inline, radius 5, bg mix(text 22%, bg), all text inside transparent (links not clickable). Click/Enter/Space reveals: bg alpha text 8%, normal colour. a11y label "Spoiler anzeigen" (`MessageContent.tsx:126-165`). Around a code block: a box as wide as the text, padding 2 8, margin 4 0, nothing of the block inside visible. "Spoiler anzeigen" in the settings (§13.10) opens them without a click |
| Mention / @everyone / @here | §12 |
| Emoji | text at 14.5px in the colour emoji font; a message of only emoji is drawn at 29px, and an emoji in the text names itself on hover (§20) |
| Server emoji `<:name:id>` | the picture, or `:name:` (§20.1) |

---

## 12. Mentions

`components/mentionRenderer.tsx:27-67`, `chat.css:2060-2103`, `messages/mentions.ts:192-247`.
- `<@id>` renders `@{member name}` ("@Unbekannt" if not a member) as chip `.lr-mention`: radius 4, padding 0 2, bg alpha accent 18%, colour `--lr-accent-text`, weight 600 (same 14.5px).
- Own mention (token is me and the server kept it, or `@everyone`/reached `@here` and I was pinged): `.is-me` bg alpha warning 26%, colour `--lr-text`.
- `@everyone` renders as chip only if `mention_everyone`; `@here` only if it reached someone beyond named users; otherwise plain text "@everyone"/"@here". `@here` tooltip "Alle, die gerade online waren".

### 12.1 Channels and times (v0.23, GEL-338)

`components/ChannelMention.tsx`, `components/TimeMention.tsx`, `messages/channelLinks.ts`, `servers/knownChannels.ts`; desktop `chat/mentions.rs`, `chat/content.rs`, `chat/time.rs`.
- `<#id>` renders as a chip with the `#` or speaker icon and the channel's current name, a link to its page; a voice channel's page opens without joining. Names come only from the channels this client has loaded, so a channel the reader does not see is "#unbekannter Kanal", muted and no link.
- `<t:unix>` and `<t:unix:style>` render in the reader's time zone and the interface's language: `t` "20:00"; `R` "in 2 Stunden", again every minute (days count by the calendar: "morgen"); `f`, and Discord's `d`, `D`, `T`, `F`, "Fr., 20. Nov., 20:00", with the year outside this one. Hover shows the full date with the time zone (web: its name, desktop: the offset from GMT); on the web a click or a long press opens it.
- Plain text (notifications, reply excerpts, search) always has a time as date and time. A push names a channel only where every member sees it, and writes a time in UTC.

---

## 13. Attachments

`components/Attachments.tsx`, `components/imageBox.ts`, `chat.css:964-1001,1157-1358`.
Container `.lr-attachments`: column, align start, gap 6, margin-top 6. Images first (one block), then other files in order.

### 13.1 Single image

| Case | Box |
|---|---|
| Size unknown (before load) | height **240**, max-width min(100%, 360); image top-left aligned inside, `max-height:100%; max-width:100%`, contain, border 1px `--lr-border`, radius 7 |
| Size known | `imageFit`: scale = min(1, 358/w, 238/h); drawn size = (w*s, h*s) **plus** 1px border all round (content-box) → box ≤ 360x240, min 24x24; never upscaled; if column narrower, scale down keeping aspect |
| Cursor | zoom-in; click opens lightbox |

Sizes are cached per attachment id (2000 entries) so re-mounted rows start at the final height (`imageBox.ts:20-50`).
Example: 1920x1080 → s = min(1, 0.1865, 0.2204) = 0.18646 → 358 x 201.4 (+2 border = 360 x 203.4).

Animated (GEL-244): an animation of at most 5 MiB plays in place while "GIFs automatisch abspielen" is on and motion is not reduced. Otherwise it rests on a still, the thumbnail on the web and the first frame in the desktop app, and plays under the pointer, with the keyboard's focus, or once started by its button; then the reader's choice holds. Without a thumbnail the web keeps the box empty. Button: right 6 bottom 6, 24 high, padding-x 7, radius 5, bg rgba(0,0,0,.65), white; `PlayIcon` / `PauseIcon` 12, gap 4, "GIF" 11px/700, letter-spacing 0.04em; label "{alt text or file name}, Animation", pressed while it plays. None on a "+N" tile. A click on the picture still opens it large.

### 13.2 Several images (grid)

`.lr-attachment-grid`: 2 equal columns, gap 4, width min(100%, 400) → cells 198 x **160**; image fills cell (cover), border 1px, radius 7 (`chat.css:1196-1210`). 3 images → 2 rows (last cell empty). Row height for n images = ceil(n/2)*160 + (rows-1)*4.

### 13.3 Failed image

`Attachments.tsx:178-205`, `chat.css:1218-1269`. Box width 240 (in grid: cell width), height 240 (grid 160). Inner: column, start-aligned, vertically centred, gap 6, padding 12, dashed 1px `--lr-border`, radius 7, bg `--lr-panel`, 12px muted: `PaperclipIcon` 15 (accent-text) / filename (13px, text, single line ellipsis) / "Bild konnte nicht geladen werden." / actions row gap 12: "Erneut laden" and "Herunterladen" (accent-text, underlined, no bg).

### 13.4 Upload state badge

"Wird hochgeladen … {n} %" for the file going up, with a 3px `--lr-accent` bar as wide as its share at the bottom, "Wartet" for the ones after it and for one whose upload broke off and waits for the next try (GEL-307) — 11px muted. On images: absolute left 6 bottom 6, padding 2 6, radius 5, bg alpha panel 85% (`chat.css:1214-1217,1270-1277`).

### 13.5 Generic file `.lr-attachment-file`

inline-flex, max-width 100%, align center, gap 8, padding 7 12 7 10, border 1px `--lr-border`, radius 7, bg `--lr-panel`, 13px text; `PaperclipIcon` 15 accent-text; filename 600, whole: a long one wraps so that its extension shows (GEL-305); size 11px muted, no shrink. Hover bg `--lr-hover`. Height 35.5 with a one-line name. Every type not shown as picture, player or text preview lands here. Clicking downloads; then icon → `CheckIcon` 15 and size text → "Download gestartet" (`components/download.ts:12`).
Size format (`messages/rules.ts:263-267`): ≥1 MiB → "{x,y} MB" (one decimal, comma), else "{max(1, round(kB))} KB".

### 13.6 Video / audio

`chat.css:1278-1310`. Figure column gap 4, max-width min(100%, 420). Video: width 100%, max-height 240, border 1px, radius 7, bg #000, native controls. Audio: width min(100%, 360), native controls. Caption: flex gap 8, 12px muted: filename link (600, text colour, ellipsis) + size. A video also has the speed button at the right end ("1×", GEL-128): a menu with 0.5, 0.75, 1, 1.25, 1.5 and 2×, one choice for every video, remembered per browser. Unplayable types fall back to the file chip.

Desktop (GEL-309, `chat/player.rs`): no video player. An audio file keeps the row of §13.5, min(100%, 300) wide. In the paperclip's place is a button, `PlayIcon`/`PauseIcon` 17 accent-text, "Abspielen"/"Pausieren"; the name stays the download, with `DownloadIcon` at its side. Once begun, a second line (26 high) has the place, a 4px bar with a 10px thumb and the length, 12.5px muted; keys as in §13.9. It plays MP3, AAC (no HE-AAC), FLAC, WAV and Ogg Vorbis, with the media core also Opus. A file it cannot read becomes the plain download row, with the toast "Die Datei konnte nicht abgespielt werden."; one that could not be loaded keeps its button.

### 13.7 Text file preview (≤100 KiB text types)

`AttachmentText`; desktop `chat/text_file.rs` (GEL-128). Card `.lr-attachment-text`: width min(100%, 560), border 1px, radius 7, bg panel, 13px. Head: flex gap 8, padding 7 12 7 10, Paperclip 15 accent-text, filename 600 ellipsis, size 11px muted; a 1px rule under it. Then the first 8 lines, mono 12.5px / 18px, coloured by the file's extension (`codeTokens.ts`), scrolling only to the side. Under them, 12px muted: "Ausklappen" (up to 100 lines in place) / "Einklappen", only with more than 8 lines; "Öffnen"; "Herunterladen"; at the right "{n} weitere Zeilen". Where the lines are cut: `web/src/messages/textPreview.cases.json`, which both clients are tested against. The text is fetched once the card is in view; until then "Vorschau wird geladen…" keeps the room of 8 lines. Error: "Vorschau nicht verfügbar. Herunterladen". A file still on its way up is the row of §13.5.

Expanding keeps the card in place, also at the end of the list, which then stops following new messages until it is at its end again.

"Öffnen": a dialog (`TextFileDialog.tsx`, `ModalWidth::Page`), 1152px wide and as tall as the window, a bottom sheet on phones. The whole file with line numbers that are not part of the text; "Zeilenumbruch", on at first; "Herunterladen" in the footer. A `text/markdown` file opens as "Quelltext" and shows as a message reads with "Formatiert"; neither choice is remembered.

Theme file (GEL-224; `components/AttachmentTheme.tsx`, native `chat/theme_card.rs`): a file named `*.gelabber-theme.json` of at most 64 KiB is read like any text file once it is in view; if it is a theme, the theme's gallery card takes the text's place, at most 320 wide and as high as the card was while loading. Under it, 12px muted: "Anprobieren", "Behalten" (§6.5 of ui-auth-settings-dialogs.md, preview bar), "Herunterladen". Name for screen readers "Theme „{name}“". Any other file stays the text card.

### 13.8 Lightbox

`components/ImageLightbox.tsx:53-95`, `chat.css:1081-1156`. Full-window, backdrop rgba(0,0,0,.85), padding 56 16 16, image centred contain, radius 7. Top bar (GEL-132), 56 high, 14px white: the sender's avatar 36, the name (700) with the send time (12px), the filename under them (12px, ellipsis), "n / m", then round 40x40 buttons, bg rgba(255,255,255,.12), icon 18, gap 8: "Zur Nachricht springen" `ChatIcon` (closes the viewer, then the jump of §10's message links), "Bild kopieren" `CopyIcon`, "Link kopieren" `LinkIcon` (files of a message only), the web also "Original öffnen" `ExternalIcon`, "Herunterladen" `DownloadIcon`, "Schließen" `CloseIcon` (first focus). Pictures outside messages have the filename alone and no jump. Up to 640px wide the web's buttons go on a second row (bar 104). Keys: + and − zoom by 1.25, 0 fits again. The web says what was copied in a line of the viewer, as the toasts lie under the dialog. Fade in 240ms, image scale 0.97→1.

### 13.9 Voice message (v0.23, GEL-309)

`components/VoiceMessage.tsx`, `voiceMessage.css`; desktop `chat/player.rs`. An attachment with `voice` (protocol-rest-auth §9.1b).
- Box: width min(100%, 340), height 44, padding 5 8 5 6, gap 10, border 1px `--lr-border`, radius 7, bg `--lr-panel`, a group named "Sprachnachricht (0:42)".
- Play: 32x32 circle, bg `--lr-accent`, `PlayIcon`/`PauseIcon` 18 in `--lr-accent-ink`, "Abspielen"/"Pausieren". Then the waveform (flex 1, height 24, 50 bars, muted 60%, the played part accent-text), the time (12.5px muted, right-aligned, min-width 34: the length until it is begun, then the place) and the download (32x32 circle, `DownloadIcon` 16).
- The waveform is a slider "Position": click or drag; ←/→ 5 s, Home/End. The download comes before it in the focus order.
- One plays at a time; starting another pauses it. It goes on while its row is scrolled out of the list, and stops when the conversation is left. Moved before it was started, it starts at that place.
- While it is being sent, the play button is off and there is no slider or download.
- It has no "Bearbeiten". Wherever another attachment is named (reply quote, notification, toast, search hit, inbox, overview) it reads "Sprachnachricht (0:42)": whole seconds, rounded, at least one.
- Desktop: it plays on the speakers chosen for calls. Without the media core (feature `media`) there is no decoder for it: the row is a file's (§13.5) with that name.

---

### 13.10 Spoilers (v0.24, GEL-112)

`SpoilerCover.tsx`, `messages/spoilers.ts`; desktop `chat/attachments.rs` (`covered`). A file with `spoiler` is a button named "Spoiler anzeigen" until a click; its name and alt text are in neither the picture nor the accessibility tree.

- **Picture or video:** its own box with the label "Spoiler" (pill, 13px/700, white on `rgb(14 14 16 / .84)`). The web blurs the picture (28px), the desktop app draws a solid surface (mix(text 22%, bg)) and loads nothing.
- **Any other file:** a row as §13.5 with the paperclip and "Spoiler" (700).
- **Several pictures:** each tile for itself. The last tile also stands for the pictures past it: it is covered while one of them is, its "+N" moves to the top right corner, and a click reveals them all. The lightbox steps past covered pictures.
- **Link preview:** the card of a link inside `||…||` is such a row. Text and card open independently. "Vorschauen entfernen" stands beside the row.
- **How long:** a reveal holds until the conversation is opened again.
- **Without a click:** Einstellungen → Chat → "Spoiler anzeigen" (this device): "Beim Anklicken" (default), "Auf Servern, die ich moderiere" (where the person has `manage_messages`, never in direct messages), "Immer".
- **Elsewhere:** "Geteilt" in the server overview shows the cover and opens the message. A notification or preview line of a message without text says "Spoiler".
- **Marking:** "Als Spoiler markieren" in "Anhang bearbeiten" (§21.5) and under each file of a message being edited (§19). The mark alone does not set "(bearbeitet)".

## 14. GIF message

`components/GifPicker.tsx:61-100`, `gifs/api.ts:40-54`, `chat.css:1002-1043`.
- Box = `gifBox`: scale = min(1, 320/w, 240/h), rounded, min 1 → width x height (border-box incl. 1px border). Margin-top 4, border 1px `--lr-border`, radius 7, bg `--lr-panel`, clip.
- Plays automatically unless motion is reduced or "GIFs automatisch abspielen" is off (GEL-244); then a still frame that plays under the pointer and with the keyboard's focus. Click toggles play/pause.
- Paused: badge "GIF" bottom-left 6/6, padding 1 6, radius 5, bg rgba(0,0,0,.65), white 11px/700, letter-spacing 0.04em.
- No image URL: placeholder centred "GIF" 13px/700, letter-spacing 0.04em, muted (`chat.css:1036-1043`).
- Keyboard focus: outline 2px `--lr-focus`, offset 2 (`chat.css:1018-1022`). Accessible label "GIF: {title}, Animation" (or "GIF, Animation"); tooltip = title.
- A GIF message has no body text block when content is empty; with text (GEL-351), the text stands above the GIF.
- Star (GEL-351) top-right, 28 x 28, radius 5, bg rgba(0,0,0,.65), `StarIcon` 16: white outline, set `#ffd24a` filled, with a full list white 55%. A set star always shows, another one with the pointer or the keyboard on the GIF; none on a pending row or in a message's context. Label "{GIF label}, Favorit" (toggle), tooltip "Zu Favoriten hinzufügen" / "Aus Favoriten entfernen", or why a full list takes no more.

### 14.1 Poll (v0.23, GEL-90)

Web `components/PollCard.tsx`; desktop `chat/poll.rs`. In place of the message text, below the reply header and author line:

- Card: width min(100%, 420), margin-top 4, padding 12, border 1px `--lr-border`, radius 7, bg `--lr-panel`, column, gap 8.
- Question: 15px/1.4, weight 650, text colour, plain text, wraps anywhere. Below it, while the poll runs, 12px muted: "Wähle eine Antwort" or "Mehrere Antworten möglich".
- Answers: column, gap 6. Each is a row of min-height 38, border 1px `--lr-border`, radius 5, with the bar behind it: from the left edge, as wide as the share, `--lr-accent` 16 % (mine and winners 28 %). Left the answer (14px, padding 8 10, wraps), right the count, "{n} Stimmen · {p} %" 12px muted (text colour on my answers and winners, where the bar is stronger). My answers: border `--lr-accent` and `CheckIcon` 14 before the text.
- A click on the row votes, or takes the vote back; my own change shows at once. The count is a button of its own once someone voted: it opens "Stimmen für „{answer}“", the list of voters with avatar and name, which closes with Esc. People I blocked are folded at its end as in the chat, and open on a click. Share = votes / voters, rounded; 0 % without votes.
- Without the right to react the rows are quiet, except to take my own vote back. A pending or failed vote leaves the counts of the server and says so in a toast.
- Foot: 12px muted, "{n} Personen haben abgestimmt" (none: "Noch keine Stimmen", after the end nothing) + " · " + the time left. The time left rounds up: under an hour "Noch {n} Minuten", under a day "Noch {n} Stunden", else "Noch {n} Tage"; in the last minute "Endet gleich". It counts down by itself. For its author and whoever manages messages follows the text button "Umfrage beenden", which asks first.
- Ended (`ended_at` is set or `ends_at` has passed): no votes, no hint, foot "Beendet". The answers with the most votes are set in weight 650 with the tag "Gewonnen"; on a tie all of them.
- The row has no edit. Reply headers, toasts, notifications and other one-line places say "Umfrage: {question}".

**Creating one.** The composer's paperclip opens a menu: "Datei" (focused first) and "Umfrage"; without the right to send files only "Umfrage". A message request takes no poll: there the paperclip opens the file dialog. `/poll {question}` opens the same dialog with the question filled in. Dialog "Umfrage erstellen": question (300, counter in the last 50), answers (55 each; two fields to start with, "Antwort hinzufügen" up to 10, × from the third on), the switch "Mehrere Antworten erlauben", the duration (1 Stunde, 1 Tag, 3 Tage, 1 Woche; 1 Tag chosen), "Abbrechen" and "Erstellen". Enter in a field moves on to the next answer. Empty answer fields are left out; "Erstellen" is quiet until there is a question and two answers. An error stays in the dialog. The draft, its files, GIF and reply stay in the composer.

---

## 15. Link previews

`components/LinkPreviews.tsx`, `chat.css:601-762`.
- Container column gap 6, margin-top 6. Up to 3 cards (server decides).
- "Link-Vorschauen anzeigen" off (GEL-244): none is drawn, direct pictures, videos and sounds (§15.1, §15.2) included. The links stay in the text, also in a message that is only a picture link. Invite cards stay.
- Card `.lr-preview`: grid `[minmax(0,1fr) auto]`, gap 10, max-width 432, padding 10 12, border 1px `--lr-border` with left border **3px** `#b78f48`/`#e4b464`, radius 5, bg `--lr-panel`. The card is a stretched item of a flex column, so its width is **always min(432, text column)** = 432 at both viewports — not shrink-to-fit. Height = 20 + 2 + max(text column, 80 thumbnail).
- Text line heights: site 12px → 18; title 14px → 21 per line; description 13px × 1.4 = 18.2 per line (max 4 lines = 72.8).
- Text column: flex column gap 2: site name (`site_name` or host without `www.`) 12px muted; title (if any) 14px / 600, `--lr-accent-text`, wraps anywhere, hover underline, opens URL; description 13px / 1.4, colour text85 mix, clamp 4 lines.
- Author (GEL-124): under the site name, 12px, colour text85 mix, plain text. Date: last line of the text column, 12px muted, the page's day as `formatDate`'s default writes it ("1. März 2026"), in no time zone. Each only when the page gives it.
- Left border: the page's `theme_color` where it reaches 3:1 against `--lr-panel`, else the accent mix above.
- Several images (`image` and `more_images`): single column; a grid of two columns, gap 4, rows 100 high, radius 5, cover, zoom-in. Two side by side; of three the first spans both rows on the left; four as a square. Also on phones. Each is a button "Bild {n} von {total} vergrößern: {name}" and opens the lightbox with all of them.
- Image (small, width < 400): 80x80 button, radius 5, cover, zoom-in, opens lightbox ("Bild vergrößern").
- Large (image width ≥ 400 or YouTube): single column; image full width (404px max inner), height auto, img max-height 160 (cover).
- YouTube: 16:9 full width, radius 5, bg #000, thumbnail cover; centred play badge 56x40 radius 10 bg rgba(0,0,0,.7) white "▶" 18px, hover bg `#cc0000`. Click replaces with embedded player (native: open in browser).
- Remove button (author/moderator): absolute top 4 right 4, 20x20 circle, muted, `CloseIcon` 12, opacity 0 until card hover; hover bg `--lr-hover` + text; on a direct picture link it lies on `--lr-panel`. Also seen while focused. Tooltip "Vorschauen entfernen". It removes every preview of the message (`DELETE /api/messages/{id}/previews`).
- Inner widths: text column = 432 - 24 - 4 - 80 - 10 = 314 (with thumbnail).

### 15.1 Direct picture link (GEL-159, `kind: "image"`)

`PreviewPicture` in `components/LinkPreviews.tsx`, `chat.css` `.lr-preview-picture`.
- No card and no text: the stored picture alone in the box of a single attachment (§13, `imageFit` / `pictures::fit`): at most 400×400, shape within 1:3, never enlarged; 1200×630 → 400×210. Radius 7, 1px `--lr-border` inside, cover.
- Name = the link's file name (`linkFileName`), else its host.
- Still picture: a button "Bild vergrößern: {name}" (native: "{name} vergrößern", `attachment_enlarge_label`), zoom-in cursor, opens the lightbox.
- Animated (`image.animated`, GIF or animated WebP): the GIF message's toggle (§14): label "{name}, Animation", plays as a GIF message does, else the first frame with the "GIF" badge bottom-left, playing while hovered or focused; a click starts or stops it for good. The web draws the first frame on a canvas from the loaded picture; native uses the first decoded frame.
- Picture not loaded: the address as a link in its place (13px, `--lr-accent-text`), opening the link; the message text does not show it.
- A message whose whole text is that one link, as the only preview, hides its text (`hidesLinkText` / `hides_link_text`), as an image upload does.

### 15.2 Direct video or audio link (GEL-159, `kind: "video" | "audio"`)

`PreviewMedia` in `components/LinkPreviews.tsx`.
- The page card's frame (432 max, 3px accent bar, padding 10 12), single column.
- Text: site line = host (12px muted); title = file name or host (14px / 600, accent text, opens the link); note "Lädt von {host}" (12px muted, 18 tall), 2px below the title.
- 10px below the text: play badge 56×40, left-aligned, radius 10, bg rgba(0,0,0,.7), white "▶" 18px, hover `#cc0000`; label "Video abspielen" / "Audio abspielen" (web: with ": {title}").
- Native height = 22 + text height + 10 + 40.
- Web: nothing loads before the click; then `<video controls>` (max-height 240) or `<audio controls>` from the link's host, and "Wiedergabe nicht möglich." in its place when it fails. Native has no player: title and badge open the link in the system browser.

---

## 16. Reactions bar

`components/ReactionBar.tsx:50-161`, `messages/reactions.ts:20-60`, `chat.css:1758-1808`.
- "Reaktionen anzeigen" off (GEL-244): no chips, my own included. Reacting from the hover bar and the menu goes on, as does the menu's list of who reacted.
- Container `.lr-reactions`: flex wrap, align center, gap 6, margin-top 6. With no reactions it takes no space (the add button lives in the hover bar).
- Chip `.lr-reaction`: inline-flex, align center, gap 4, min-height 26, padding 0 9, border 1px `--lr-border`, radius 13, bg `--lr-panel`, colour text, 13px. Content text "{emoji} {count}" (one space). Height 26. For a server's own emoji its picture, as large as the emoji beside it; in labels, menus and tooltips it is `:name:`. One the server does not have (deleted) is not shown (§20.1).
- Hover: border `#575a5b`/`#b4b0a8`. Mine: border `#a38145`/`#e3b973`, bg `--lr-selected`. Disabled (cannot send & not mine)/busy: opacity 0.5.
- Newly added: pop scale 1 → 1.14 (at 40%) → 1 over 260ms.
- Tooltip: reactor names, first letter upper-cased: up to 3 names ("du" for me), "A, B und C", "A, B, C und 2 weitere".
- Click toggles mine. Without the right to react (GEL-329) only my own chips take a click, to take my reaction away; the others show at half opacity. Emoji picker modal title "Reaktion auswählen".
- Several of my reactions may be on their way at once, as with Shift in the picker (§22); on the web a second click on the same emoji waits for the first.
- "Reaktionen ansehen" (GEL-100; `components/ReactionsDialog.tsx`, desktop `chat/reaction_dialog.rs`), from the message menu: a modal "Reaktionen" of 448 with two columns that scroll on their own, 320 high but at most half the window, gap 16. Left the emoji (18px, a server's own at most 20x20) with their counts, at least 64 wide, rows 36 high with a gap of 2, radius 5, the selected one bg `--lr-selected`; a 1px `--lr-border` line beside them. One Tab stop: ↑ ↓ Pos1 Ende select. Right the people of the selected emoji: rows of at least 44, avatar 32 and name, both a button that opens the profile card; beside my own name "Entfernen", which takes my reaction back (none in a role preview). Someone who left the server or whose account was deleted is counted and reads "Ehemaliges Mitglied", muted, without avatar and card. It closes with the message's last reaction. On the web the card opens over the list, in the desktop app in its place.
- Web: a held finger on a chip opens it at that emoji. For a moderator it opens their menu of the chip's reactions (GEL-149), whose first entry is "Reaktionen ansehen"; in the desktop app that menu has it too.
- Web, touch: two quick taps on a message (300 ms, 30px) give the default reaction, or take it back; not on links, buttons, fields, pictures, videos and players, which keep their own meaning. 👍 unless Einstellungen › Chat › "Standardreaktion" says otherwise, kept on this device (`interface/preferences.ts` `defaultReaction`).
- Fallback inline add chip (no hover bar slot): same chip with `SmileIcon` 15, muted.

---

## 17. System messages

Lines the server writes (v0.23, GEL-90): `system` of the message. One muted line in the text column (13.5px/1.5, `overflow-wrap: anywhere`), `PollIcon` 14 centred in the avatar's 36 px, the time at the end; no author, no reply header, never part of a group. Reactions, reply, delete and the menu are those of a message; there is no edit. From someone blocked it folds like their messages.

- Text: "Die Umfrage „{question}“ ist beendet." and then "Gewonnen hat „{answer}“.", on a tie "Gleichstand zwischen „{a}“ und „{b}“." (more: commas, "und" before the last), without votes "Niemand hat abgestimmt.". A kind the client does not know shows `content`.
- `member_joined` (v0.30, GEL-138): "{name} ist dem Server beigetreten.", the name (600, text colour) the author's as the reader sees them; a click on it or on the avatar (20, in place of the icon) opens the profile. A reply quotes it as the name and "ist dem Server beigetreten".
- Behind it the link "Umfrage ansehen" jumps to the poll (as a reply header does); it is missing when the poll was deleted or is unavailable.
- It counts as unread. It raises no toast, sound or system notification.
- `call` (v0.32, GEL-322): see ui-voice §9.1; unread only for those who missed the call.

---

## 18. Own-send status and failure

`MessageRow.tsx:540-598`, `chat.css:452-510`.
- Sending: in place of the time: inline-flex gap 5, font 400 12px/1.4 muted: spinner (10x10 circle, 2px border currentColor with transparent right side, rotating 0.8s linear) + "Wird gesendet…". Appears only after 400ms.
- Uploading (GEL-307): while files of the message are still missing on the server, the row has `sm ghost` "Abbrechen", also while it waits for the connection. It stops the upload and puts the text (below newer text), the files and the reply back into the composer; where the composer has no room, the row stays as "Nicht gesendet". It goes once the files are up.
- An upload that breaks off while the gateway is connected goes again by itself, twice; then the row is "Nicht gesendet". Breaks without a connection do not count (GEL-306).
- Failed: `WarningIcon` 13 + "Nicht gesendet", colour `--lr-danger`, 600.
- Failure block (margin-top 6, 500→400 13px/1.35 muted): error text; buttons row (wrap, gap 6, margin-top 6): `sm secondary` "Erneut senden" (failed only, and only where the attempt's `retry` says sending the same again can help: not after a refusal that would repeat, such as no permission, a channel that is gone, a message too long or a file the server refused), `sm ghost` "Bearbeiten" (not GIF; the reply comes back too), `sm ghost` "Verwerfen".
- Above the composer field, `.lr-send-summary` (alert): flex gap 8, margin-bottom 8, padding 6 10, radius 5, bg send-summary mix, inset left bar 3px `--lr-danger-bg`, font 500 13px/1.35 text: `WarningIcon` 14 (danger) + "1 Nachricht nicht gesendet" / "{n} Nachrichten nicht gesendet" + button "Anzeigen" (600, underlined offset 2) (`Composer.tsx:341-353`, `chat.css:1623-1648`).

---

## 19. Edit mode

`MessageRow.tsx:454-503`, `chat.css:910-962`.
- Replaces the body in the group head: form column gap 6, margin-top 4.
- Textarea: width 100%, `field-sizing: content` (NOT only under `pointer: coarse` — this one sizes on desktop too, `chat.css:921-937`), min-height 3.5em = **50.75px**, max-height 50% of the window height (**400 @800**, **450 @900**), then scrolls; no resize, padding 8 10, border 1px `--lr-accent`, radius 7, bg `--lr-panel`, text colour, 14.5px/1.5 (21.75 per line). Height = max(50.75, lines*21.75 + 16 + 2): 1 line → 50.75, 2 lines → 61.5, 3 lines → 83.25. (`rows={2}` only matters in engines without field-sizing, e.g. Firefox/WebKitGTK: fixed 61.5. Match Chromium.) Content shown with `@Name` instead of `<@id>`.
- Command, mention and emoji suggestions above it (§21.6).
- Error line `.lr-field-error` 12px danger.
- Actions row: flex wrap, align center, gap 4 6, 12px muted: "Esc bricht ab · Enter speichert" (margin-right auto), "Abbrechen" (padding 4 10, radius 5, 600, text colour, hover `--lr-hover`), "Speichern" (accent bg, accent-ink; disabled opacity .5).
- Enter saves, Shift+Enter newline, Esc cancels.
- The message's files (v0.24, GEL-108) are chips under the field, as in the composer (§21): name, size and, for a picture, a preview. × "{file} entfernen" strikes the name through and says "Wird beim Speichern entfernt"; + "{file} behalten" brings it back. The file goes with "Speichern", for good and for everyone. A refused edit opens again with the file still taken off. Under a file that stays, the checkbox "Als Spoiler markieren" (GEL-112, §13.10).
- Saving with no text, no file and no GIF left is no error: it asks "Nachricht löschen?"; "Abbrechen" there comes back to the field.

---

## 20. Emoji sizing

Emoji inside messages render at the surrounding font size (14.5px body, 13px in reaction chips, 16px in the hover bar's quick reactions, 18px in menu quick reactions, 24px in the emoji picker grid), with one exception (GEL-177):

- **Emoji-only messages.** A message that is one plain paragraph of 1 to 27 emoji with nothing else but spaces, tabs and line breaks is drawn at **29px / 1.25 (36.25 per line)**: web class `lr-md-jumbo` on the paragraph's `span` (`.lr-message-text .lr-md-jumbo`), desktop `content::JUMBO` for the whole content. Any markup (`**👍**`, `` `👍` ``, `> 👍`, a spoiler, a mention, a link) or any other character keeps text size. Only in the chat's rows, not in search hits or the overview. The "(bearbeitet)" marker stays on the emoji's line.
- **What counts as an emoji:** a fully-qualified emoji of the shipped data (Unicode 18); ZWJ sequences, skin tones, flags, keycaps and tag flags are one emoji each, a lone skin-tone modifier, a lone regional indicator or `❤` without U+FE0F are not. The desktop app takes the longest match against `emoji-data.json`; the web uses the engine's `\p{RGI_Emoji}` (regex flag `v`) without lone skin-tone modifiers, so an emoji newer than the browser's Unicode is text there, and an engine without the `v` flag finds no emoji (text size, no names). `messages/emojiText.ts`, `chat/emoji.rs`.
- **Names on hover:** hovering an emoji in a message's plain text (also bold, italic, underline, strike and revealed spoilers; not code, links, mentions, hidden spoilers or search hits) shows its CLDR name in the interface's language as a short code: lower-cased, every run of other characters than letters and digits replaced by `_`, wrapped in colons (`:thumbs_up:`, `:daumen_hoch:`). The web loads the names on the first hover over an emoji (`messages/emojiTitles.ts`, `title` on `span.lr-emoji`); the desktop app shows a tooltip above the emoji's box (`chat/content.rs` `emoji_at`).

### 20.1 A server's own emoji (v0.23, GEL-349)

Tokens: protocol-rest-auth §4.8. Web `messages/serverEmoji.ts`, `messages/MessageContent.tsx`, `.lr-server-emoji` in `chat.css`; desktop `chat/own_emoji.rs`, `content.rs`.

- One rule: the token's id is looked up in the emoji of the server the conversation belongs to. Found, the picture shows, named `:name:` as the server calls it now, so a rename shows in old messages. Not found (deleted, another server's, a direct message), the text `:name:` shows with the token's name.
- Picture: **1.35em** high in its own proportions, 0.3em of it below the baseline; hovering it shows `:name:`. The desktop app draws it at most four times as wide as high, a blank square while it loads, and `:name:` when the picture cannot be loaded.
- It counts in an emoji-only message (above) when it is found. The line then is 1.35 instead of 1.25 high (39.15).
- Wherever a message becomes a line of text (reply line, notification, toast, inbox, the flagged messages) and when text is copied, it is `:name:`. A search hit shows the picture.
- The quick reactions and "Häufig verwendet" never have one: it means nothing in another server.

---

## 21. Composer

`components/Composer.tsx:326-553`, `chat.css:1360-1648,2080-2103`.

### 21.1 Structure (top to bottom inside `form.lr-composer`, padding **0 16 14**)

1. Send summary (§18) if unsent attempts. Above the form: the scheduled messages' line (§21.10).
2. The question before `@everyone` (§21.9) while it waits for an answer.
3. Field `.lr-composer-field`: border 1px `--lr-border-strong`, radius **11** (7+4), bg `--lr-panel`; focus-within border `#b78f48`/`#e4b464` (120ms). File dragged over pane: border `--lr-accent`, pane outline 2px dashed alpha accent 70% inset 6px.
   1. Reply bar (§21.4)
   2. Drop hint "Loslassen zum Anhängen" (padding 10 14 0, 13px/600, accent-text) while dragging files
   3. Pending attachments (§21.5)
   4. Command, mention and emoji suggestions (§21.6)
   5. Row `.lr-composer-row`
4. Status line (§21.7)
5. File error `p` (padding 4 6 0, 12px danger)

### 21.2 Row

Flex, `align-items: flex-end`, gap **2**, padding **5**. While a voice message is recorded, §21.11 takes its place. Children:

| # | Element | Spec |
|---|---|---|
| 1 | Attach (only if can send files or, v0.23, polls) | `.lr-composer-icon` 34x34, radius 7, muted; hover bg `--lr-hover` + text. `PaperclipIcon` 18. Tooltip/label "Anhängen"; opens the menu of §14.1 |
| 2 | Textarea | flex 1, min-width 0, min-height 34, max-height 160, rows 1, padding 6 6, no border/outline, transparent, text colour, 14.5px, line height **22**. Placeholder `Nachricht an #{channel}` (server) / `Nachricht an @{peer name}` (DM) in placeholder colour `#74797c`/`#868889` |
| 3 | Emoji | 34x34 icon button, `SmileIcon` 18, "Emoji einfügen" |
| 4 | GIF (only if server GIFs enabled) | 34x34 icon button with text "GIF" 11px / 800 / letter-spacing 0.04em, "GIF senden"; quiet with its reason while files are attached ("Ein GIF geht nicht zusammen mit Dateien."). A GIF picked beside text waits as a chip like a file's (40 x 40 picture, its label, ×) and goes with the text (GEL-351) |
| 5 | Microphone (v0.23, GEL-309; only while nothing is written or attached, with the right to send files) | 34x34 icon button, `MicIcon` 18, "Sprachnachricht aufnehmen". During a call it is off (opacity 0.55), still in the focus order, with the reason "Während eines Anrufs kannst du keine Sprachnachricht aufnehmen." |
| 6 | Send | 34x34, radius 7, bg `--lr-accent`, colour `--lr-accent-ink`, `SendIcon` 17, "Senden". Hover brightness 1.08; press scale 0.97. Disabled (empty draft and no files, over limit, cannot send): bg transparent, colour muted, opacity 0.55 |
| 7 | Schedule (v0.23, GEL-96, §21.10) | a narrow button, `ChevronIcon` 14, "Planen…". Off with the send button; quiet with a GIF attached, with its reason "Ein GIF lässt sich nicht planen." |

Desktop height: the textarea is ONE line (34px) and scrolls internally for longer drafts — auto-grow (`field-sizing: content`, up to 160) applies only under `pointer: coarse` (`chat.css:1447-1459`, `composerHeight.ts`). So idle field = 1 + 5 + 34 + 5 + 1 = **46**; composer = **60**.
Horizontal: field inner width = pane - 32 - 2; textarea width = inner - 10 - 2*gaps - buttons (e.g. server 744: 710 - 10 - 4*34 - 4*2 = 556 with attach+emoji+GIF+send; 520 with the microphone).
Keys: Enter sends, Shift+Enter newline, Esc cancels a reply (`Composer.tsx:309-324`). Paste/drop of files attaches. Desktop (GEL-267): Strg+V in the field with files copied in a file manager attaches the files, the way a drop does; only without files a picture, else the text. The files are only read, a cut file stays where it is. Windows Explorer copies files without text, so egui sends no paste for the keys; letting go of V reads the clipboard then.
Files dragged over what does not take them (GEL-307): the hint "Zieh Dateien auf den Chat, um sie anzuhängen.", and a drop there says "Nichts angehängt. Zieh Dateien auf den Chat." in a toast. Web: a banner while the pointer is off the pane. Desktop: the window system names no position during a drag, so a drop anywhere in the window attaches while a chat that takes files is open; the hint shows beside the pane, or on the whole window where nothing takes files.

### 21.3 Read-only

`.lr-composer-readonly` instead of the form: margin 0 16 14, padding 12 14, radius 7, bg `--lr-panel`, muted 13px: "Du kannst in diesem Kanal nicht schreiben." (height 43.5 + 14); read as a label by screen readers. A text channel whose "Schreiben" list (GEL-92) leaves out one who holds `send_messages` says instead "Nur {Rollen} können hier schreiben." (the list's role names in the server's role order, joined "A, B und C"; with every role deleted "Nur Administratoren können hier schreiben."); replying and editing are gone with it, reacting still follows `add_reactions`. A voice channel's list is about speaking: its chat follows `send_messages` alone. Desktop: `ServerDetail::talks_in`.

### 21.4 Reply bar

`Composer.tsx:359-378`, `chat.css:1521-1562`. Margin 8 10 0, padding 6 8 6 10, flex gap 8, radius 7, bg `--lr-surface`, muted 13px: `ReplyIcon` 14; `p` (flex 1, single line ellipsis) "Antwort an **{name}** · Esc bricht ab" (name 600 text colour); close button 28x28 radius 5 `CloseIcon` 14, hover `--lr-hover` + text, label "Antworten abbrechen". Adds 48px to the field.

### 21.5 Pending attachments

`Composer.tsx:384-410`, `chat.css:1509-1520,1563-1606`. List: flex wrap gap 8, margin 10 10 0. Item: inline-flex align center gap 10, max-width min(100%, 260), padding 8 12 8 8, radius 7, bg `--lr-surface`; image thumbnail 40x40 radius 5 cover (images only; desktop, GEL-267: decoded on the device, also for a spoiler, and any other file, or a picture too large or unreadable, shows the icon of its type there instead, `ImageIcon`, `MusicIcon`, `PlayIcon` for video or `FileIcon`, 18 muted on `--lr-hover`); text: name 13px/600 ellipsis, size 11px muted; remove 26x26 circle (margin-left 4) muted `CloseIcon` 14, hover `--lr-hover` + text, tooltip "Anhang entfernen". Before it, the same circle with `PencilIcon` 14, "Anhang bearbeiten" (GEL-307): a dialog with "Dateiname" and, for pictures, "Beschreibung (Alt-Text)", then the checkbox "Als Spoiler markieren" (v0.24, GEL-112; the chip then says "{size} · Spoiler"). A name without an extension keeps the old one, an empty name is refused, and the file's type never changes (`messages/fileName.ts`, `chat/files.rs` `typed_name`).

Web only (v0.31, GEL-345):

- **Menu of the paperclip on touch screens:** "Fotos & Videos", "Kamera", "Video aufnehmen" (the system camera in video mode), then "Datei" and "Umfrage".
- **"Bild bearbeiten"** (`PictureEditor.tsx`): a tap on the picture in the tray, or "Zuschneiden und drehen" in the pencil's dialog. The stage of "Bild zuschneiden" (`ImageCropDialog.tsx`), here square and at most 50vh high; "Frei" (the crop's edges and corners move; the arrow keys move a focused edge by 5 %) or "Quadrat", "Um 90° drehen", "Zurücksetzen", zoom up to 10. "Anwenden" puts the edited picture in the original's place, with its name, alt text and spoiler mark. Opened again it shows the original with the last crop. JPEG, PNG and WebP keep their type (a WebP becomes JPEG or PNG where the browser writes none); a HEIC photo opens where the browser reads it and becomes a JPEG. GIFs, AVIF and animated pictures have no editor.
- **"Datensparen beim Hochladen"** (ui-auth-settings-dialogs.md §6.4): pictures from "Fotos & Videos" and "Kamera" become at most 2048 px, JPEG at quality 80, or WebP where they are transparent; the original stays where that is not smaller, and for animated pictures. Meanwhile "Bilder werden verkleinert …" stands under the field and the message cannot be sent.

### 21.6 Command, mention and emoji suggestions (inline list, not a floating popup)

`components/useSuggestions.tsx`, `messages/mentions.ts`, `messages/emojiCodes.ts`, `.lr-mention-list` in `chat.css`; desktop `chat/suggest.rs`, `chat/mentions.rs`, `chat/emoji_codes.rs`. A trigger is one entry in `useTrigger` (web) and `TRIGGERS` (desktop). The message editor has the same list, without the commands.
- `@` trigger: caret right after `@` + up to 32 non-space, non-@ chars, at start or after whitespace/`(`.
- Candidates: members (not me) whose name starts with the query (case-insensitive), then those containing it; then `@everyone`, `@here` (server channels with permission) whose keyword starts with the query; max 8.
- Rendered inside the composer field above the row (pushes the field taller; the list area shrinks): `ul` padding 4, as tall as its eight rows (273 with the rule), border-bottom 1px `--lr-border`. `li`: flex, baseline, gap 8, padding 6 10, radius 5, 14px (21px line → 33px rows). Active (keyboard or hover): bg `--lr-hover`. User: avatar 21px (initials 9px), gap 8, "@{name}"; where another member who can be named here has the same name, also the username as small "@{username}" (12px muted, GEL-340). Keyword: "@everyone" + small "Alle Mitglieder" / "@here" + "Alle, die gerade online sind" (12px muted).
- Keys: ↑/↓ cycle, Enter/Tab pick, Esc dismiss. Picking inserts "@{name} ". Sent as `<@id>`.
- `#` trigger (v0.23, GEL-338), only in a server: caret right after `#` + a letter. Text and voice channels the writer sees, by the start of the name, then containing it; max 8. Row: icon, name, category (12px muted). Picking inserts "#{name} ". Sent as `<#id>`; of channels with one name, the one picked.
- `@time` (German also `@zeit`) offers "Zeit einfügen", which opens a dialog: day and time, and how the message shows it ("Datum und Uhrzeit" first). It inserts the token, `<t:1795287600:f>`; the field shows it as that.
- `:` trigger (v0.23, GEL-344): caret right after `:` + at least two letters (then letters, digits, `_`), at start or after whitespace/`(`, not in code and not after `\`. Up to 8 emoji: those this account used (best first, "Häufig verwendet"), then exact name, start of a name, start of a search word; each emoji once, in the skin tone chosen in the emoji picker (§22, GEL-347); none this device cannot draw. German and English names and search words match in either language. Row: emoji 16px in a box 20 wide, gap 8, name in the interface's language. The server's own emoji (GEL-349) come first, with their picture: names that start with the query, then those that contain it; they also match two digits or `_`. Picking one inserts `:name: ` and does not count as a use. Picking inserts the emoji and a space and counts as a use. A name typed in full (`:waving_hand:`) stays the emoji it names; the toned ones have names of their own.
- On send and on saving an edit, `:name:` becomes its emoji when the name stands for exactly one: the common codes (`emoji-codes.json`, shared by both clients) and the names in the interface's language and English. A name of the server's own emoji (GEL-349), in any case, becomes its token and comes before a Unicode emoji of the same name; a token in the text stays as it is. Editing a message shows known tokens as `:name:`. Code, addresses and `\:name:` stay as typed; the text of a `[text](url)` converts. With the switch in Einstellungen › Chat (off by default), `:)` `:D` `;)` `:(` `<3` between spaces convert too.
- `/` trigger (v0.23, GEL-85), composer only: "/" as the draft's first character and the caret in the name after it. A command is "/" and letters up to a space or the end, in any case; "/home/x" and "/ text" are text. Row: "/{name}" + small description. Tab and a click complete the name; Enter runs the lit command, or only completes it while it lacks its text. Each client has one registry, `COMMANDS` in `messages/commands.ts` and `chat/commands.rs`; `commands.cases.json` holds both to the same behaviour. A command whose `available` is false for the user is not listed and counts as unknown.
  - `/gif {search}` opens the GIF picker with the search (only where GIFs are on). `/msg {name}` opens the DM when exactly one person in reach has that name, in any case, else "Neue Nachricht" with the name filled in. Both leave the files, the waiting GIF and the reply in the composer, and so does `/poll {question}` (GEL-90), which opens "Umfrage erstellen" (§14.1).
  - `/spoiler {text}`, `/me {text}` (italics) and `/shrug {text}` send a message with the reply and the files or the waiting GIF. Marks in the text that would end the spoiler or the italics early are escaped; `/spoiler` and `/me` without a text send nothing.
  - An unknown command is not sent. In place of the list: "Diesen Befehl gibt es nicht" + small "Mit // am Anfang wird der Text gesendet"; Esc closes it, sending shows it again. "//" at the start is sent as one "/". An unsent message taken back that would read as a command gets the second "/".
- Text commands (v0.23, GEL-340), composer only. The whole draft is the command; nothing is sent. With files or a GIF attached, or with a space in front, the draft is normal text. The shared cases are `commands.cases.json` and `replace.cases.json`; what the commands do is in `components/useTextCommands.ts` and `chat/text_commands.rs`.
  - `s/old/new` (`^s/[^/]+/[^/]*$`) edits my last message with text in this conversation: the first "old" becomes "new", compared letter by letter against the sent text. A match that would cut a mention, a channel or a time does not count. `s/old/` removes the text. The edit is refused if the message would be empty and has neither files nor a GIF.
  - `+` and one emoji, or a name that stands for one (`+:tada:`), reacts to the newest message, whoever wrote it. In a server, folded messages of blocked people are skipped. A reaction I gave before stays. "+1" is text.
  - When the server refuses the edit, the message's editor opens with the new text.
  - When a command cannot run (no match, none of my messages loaded, an empty result, no message, no right to react, or the last message not sent yet), a toast says why and the draft stays.

### 21.7 Status line

`Composer.tsx:528-545`, `chat.css:1607-1618`. Under the field: flex wrap, justify end, gap 4 12, padding 4 6 0, 12px muted; zero height when empty. Shows "{n} Zeichen übrig" when fewer than 200 of 2000 remain; "{n} Zeichen zu viel" in danger when over; plus validation error.

### 21.8 The look of a draft (v0.23, GEL-336)

The composer and the message editor (§19, also in the list of §21.10) show the draft's formatting and take each mention as one unit; what is sent stays plain Markdown. `messages/draftLook.ts` and `chat/draft_look.rs` turn a draft into styled runs with the message's own parser, both held to `draftLook.cases.json`.
- Marks (inline marks, backticks, fences with their language, and what starts a heading, subtext, quote or list line) stay in sight, muted. The text between them is bold, italic, underlined, struck through, or tinted for a spoiler and code; a heading's text is bold. Size and line height never change. Links stay plain. A draft over 8000 characters stays plain as a whole.
- A unit is what is sent as a mention or a channel link, a time or another token, and `@everyone` / `@here` for who may use them: accent text on the accent's tint.
- The caret never stands inside a unit: ← and → and typing go on to its far end, a click, ↑ and ↓ to the nearer one; a selection covers it whole. Every deletion that cuts it, Cut and Paste too, removes all of it, and one undo brings it back. An input method's composition is left alone until it ends.
- Web: the field stays a `<textarea>`, its own letters transparent over a styled copy (`components/DraftField.tsx`, `draftLayer.ts`). No look changes a letter's width: bold is a stroke, italic the upright Inter slanted by the browser (other fonts' letters are only coloured), a unit has no padding, and kerning and ligatures are off in both. Where the copy does not match the field, and in forced colours, the field shows its own text.
- Desktop: one `TextEdit` for both (`chat/draft_field.rs`) with the fonts a message has.

### 21.9 The question before `@everyone` (v0.23, GEL-340)

`MassMentionBar` in `components/Composer.tsx`, `messages/massMention.ts`, `.lr-composer-ask` in `chat.css`; desktop `chat/mass_mention.rs`. In a server with more than 25 members, a message with `@everyone` or `@here` asks first, if its writer may use them. Role mentions ask nothing, and neither does a message that reaches nobody else.
- Bar above the field, 8px under it: padding 6 6 6 10, radius 7, bg `--lr-panel`, 3px `--lr-accent` on the left, 13px/500. Text "Das benachrichtigt {n} Personen.", then "Bearbeiten" (ghost) and "Senden" (primary), both small. The buttons go under the text where the bar is too narrow.
- {n} is everyone else who can see the channel; for `@here`, those online as far as the client knows. While it does not know who is online, the text says "Das benachrichtigt bis zu {n} Personen."
- "Senden" has the focus, so Enter sends; a held Enter does not. Esc and "Bearbeiten" go back to the draft. An edit drops the question.
- Scheduling such a message (§21.10) asks too, as nobody can answer once it goes out: "Planen" in the place of "Senden", and for `@here` always "bis zu {n}", as who will be online then is not known. Changing the text in the list asks nothing.

### 21.10 Scheduled messages (v0.23, GEL-96)

Web `scheduled/`; desktop `chat/schedule/`, `shell/overlays/scheduled.rs`, `commands/scheduled.rs`. Protocol: protocol-rest-auth.md §6.3a. Until `GET /api/me/scheduled` first answers, nothing of this shows.

- **Menu:** the arrow, or a right click on "Senden". "In 1 Stunde", "Morgen um 09:00", "Montag um 09:00" (the next Monday after today; left out on a Sunday, where it is tomorrow), each with its day and time muted at the right ("Mo., 21. Dez., 09:00"), then "Datum und Uhrzeit wählen…". Times are by calendar day in the device's zone, so 9:00 stays 9:00 over a clock change.
- **Time dialog** "Nachricht planen", from the list "Nachricht verschieben": web a `datetime-local` field, desktop the calendar and time field of "Zeit einfügen". Starts at the next full hour at least an hour ahead, or at the message's time while that is ahead. From 1 minute to 30 days ahead; otherwise the field says why.
- **Scheduling:** text, files and reply, as a send would carry them. A slash command that writes a message ("/me", "/shrug") schedules that message; "/gif", "/msg" and the text commands (§21.6) turn the arrow off. Meanwhile the composer neither sends nor schedules; files show their progress with "Abbrechen". Then what was scheduled leaves the composer. On an error everything stays and the reason shows like a file error.
- **Line above the composer**, also above the read-only note: this conversation's messages, "1 Nachricht geplant", and in danger "Geplant: 1 Nachricht konnte nicht gesendet werden", with "Anzeigen".
- **List** "Geplante Nachrichten", from the line and from the account menu: all conversations, failed ones first, then by time. A row: "#channel · Server" or "@Name" (a link while it opens), the time ("Heute, 15:02", "Morgen, 09:00", else "Mo., 21. Dez., 09:00"), "Antwort", the text, the files, why it failed. Then "Jetzt senden" (not once the conversation is gone), "Bearbeiten" (the text, with the message editor's field (§21.8) and limit), "Verschieben" (a failed one waits again), "Löschen" (asks first). A row that went meanwhile: "Die Nachricht wurde inzwischen gesendet oder gelöscht."
- Reloads on the frame `sc`, on a reconnect and after own changes.

### 21.11 Recording a voice message (v0.23, GEL-309)

`components/VoiceRecorder.tsx`, `voiceMessage.css`; desktop `chat/recorder_bar.rs`. The bar takes the place of the row (§21.2), 34 high, gap 10; a reply bar above it stays, and the reply goes with the recording.
- From the left: "Verwerfen" (34x34 icon button, `TrashIcon` 18), a 10px dot (`--lr-danger` while it records, else muted), the time (14px, min-width 34), the waveform of the last 5 s (a bar each 100 ms, accent-text, max-width 320), "Senden" at the right end.
- "Senden" has the keyboard from the start: Enter or Space sends, Esc discards. Enter held down on the microphone button does not send. Until the microphone is open, "Senden" has opacity 0.55 and does nothing.
- It ends by itself after ten minutes, when a call is joined, and when the microphone is lost. What was recorded stays; the reason stands in the waveform's place (13px muted): "Das Limit von 10 Minuten ist erreicht.", "Während eines Anrufs kannst du keine Sprachnachricht aufnehmen." or "Mikrofon nicht gefunden oder belegt.". On the desktop it wraps to two lines, and a tooltip has all of it.
- Leaving the conversation discards the recording. So does anything that takes the bar away: losing the right to write or to send files, a timeout, a closed DM. Starting one pauses a voice message that plays.
- A microphone that is blocked or missing gives a toast, and the row comes back.
- Web, with a finger: the button is held to record and let go to send; dragged 80px away, letting go discards. The desktop app only clicks.
- Desktop: the microphone, its volume, noise suppression, echo cancellation and gain are the ones chosen for calls. Without the media core (feature `media`) there is no microphone button.

---

## 22. Pickers (modals opened from the composer / reactions)

Modal (`components/Modal.tsx`, `ui.css:737-812`), `wide`: width min(100%-32, 512), max-height window-32, centred, border 1px `--lr-border`, radius 14, bg `--lr-elevated`, shadow-2, backdrop `--lr-backdrop`. Header padding 20 64 12 24, title 600 16px/1.3. Close: `.ui-icon-button` absolute top 12 right 12, **36x36**, radius 5, transparent, colour muted, `CloseIcon` 18, label/tooltip "Schließen" (`components/Modal.tsx:157-162`, `ui.css:101-117`). Content width inside the body = 512 - 2 - 48 = **462** at both viewports.
Tailwind notes for both pickers: bare `rounded` = `--radius` = **4px** (Tailwind theme default; not overridden by `themeVariables`); a bare `border` class has **no colour utility, so it is `currentColor`** (= `--lr-text`, Tailwind 4 preflight `border: 0 solid`). `text-sm` = 14px/20px, `text-xs` = 12px/16px, `text-2xl` = 24px/32px, `font-medium` = 500, `p-2` = 8, `px-3 py-2` = 12/8, `gap-1` = 4, `gap-3` = 12. Body: column gap 20, padding 8 24 24, 400 14px/1.5, scrolls. Open: fade + scale 0.97→1 over 240ms.

Emoji picker (`components/EmojiPicker.tsx`, titles "Emoji einfügen" / "Reaktion auswählen"):
- Column gap 12 (inside body). Label "Emoji suchen" 14px/500; search input radius 4, border 1px (light `#dcd6cc`, dark `#a4abb1`), padding 8, autofocus (not with a coarse pointer, where the keyboard would cover the grid). Right of it after 8 px the skin tone button.
- Skin tone (GEL-347; `components/EmojiToneButton.tsx`, `messages/emojiTone.ts`, desktop `screens/chat/emoji_tone.rs`): button 44 wide, as high as the field, radius 4, border 1px `--lr-border-strong`, 👋 in the chosen tone at 20px, named "Hautfarbe: {tone}". It opens a popover (right edges aligned) with six 44x44 cells, gap 4: the yellow default, then light to dark; the chosen one has bg `--lr-selected`. A choice closes it, applies to the whole grid, the search and the `:…` suggestions, and is kept per account on this device. Esc closes the popover, not the picker.
- Category bar (GEL-347): one equally wide button per category in the order of the data, "Häufig verwendet" (`ClockIcon`) first when there is one; 36 high (44 with a coarse pointer), icon 20 muted, hover `--lr-text`, border-bottom 1px `--lr-border` under the whole bar. The category at the grid's top edge (at the grid's end the last one) has `--lr-text` and a 2px line in `--lr-accent`; none during a search. A click ends a search, puts the category's heading at the top edge, and the arrow keys go on from its first emoji.
- The server's own emoji (GEL-349) are the first section, "Emojis dieses Servers", with the first button of the category bar (`ImageIcon`); pictures at most 28x28, whole. A search finds them by a part of the name, before the Unicode matches. In the composer a pick inserts `:name:`. No section in a direct message and where the server has none.
- Status "{n} Emojis gefunden" 12px muted; the frequently used ones are not counted twice.
- "Häufig verwendet" / "Frequently used" (GEL-181; `messages/emojiUsage.ts`, desktop `screens/chat/emoji_usage.rs`): the emoji this account inserted or reacted with most on this device, ranked by use with a 30-day half-life, up to 16. The first section of the grid, each emoji in the tone it was used in. Not shown during a search, and only emoji the data knows and this device draws; absent for a new user. Taken once when the picker opens; it does not reorder while open.
- Keys (`components/emojiGrid.ts`, desktop `grid_step` in `emoji.rs`): ArrowDown in the search field enters the grid at its first cell; arrow keys move by rows across all sections (to the last cell of a shorter row); ArrowUp in the first row returns to the search field. Enter picks the focused cell; Enter in the search field picks the first cell shown (the first frequent emoji, else the first match; nothing without a match). Shift+Enter and Shift+click pick and keep the picker open, in the composer and for reactions. For reactions the cells of those I gave have bg `--lr-selected` and are announced as pressed (GEL-100); picking one again takes it back. Esc closes. Web: one cell in the Tab order (roving `tabindex`); desktop: the focused cell draws the focus ring.
- Grid (GEL-347): one scroll box through all categories, 40% of the window height (320 @800, 360 @900) whatever is found; only the rows in view are drawn (web `@tanstack/react-virtual`, desktop `show_viewport`). A category is a heading 12px/500 muted (28 high: 4 above, line 16, 8 below) and its rows; every category starts a new row, and a row is 48 high (cell 44, gap 4). Columns 5 / 6 (≥380px window) / **8 (≥640px window: active at both sizes)**, gap 4 → cells (462 - 7*4)/8 = **54.25 wide x 44 high**; radius 4, transparent, emoji 24px (line 32) centred; hover bg light `#f4f0e9`, dark `#272b2d`. A search shows its matches without headings.
- Skin tones in the grid: the data (`emoji-data.json`) has one entry per emoji with its five tones in `skins` and those in two tones in `mixed`. The grid and the search show an emoji once, in the chosen tone (in the default where this device cannot draw that one). A search that names a skin tone ("winkende hand dunkle") finds that variant, and this way also those in two tones.
- Below 640px window width the modal is a sheet at the bottom (web), and the grid takes 55% of the height at most.
- Load failure (`ReactionBar.tsx:30-47`): "Die Emoji-Auswahl konnte nicht geladen werden." + button "Seite neu laden" (rounded 4, border currentColor, padding 8 12).
- Footer link "Unicode {version} / CLDR {cldr} – Lizenz" 12px muted underlined.
- Emoji not supported by the local emoji font are hidden. Loading text "Emoji-Auswahl wird geladen…".

GIF picker (`components/GifPicker.tsx:106-189`, title "GIF senden"): label "GIF suchen"; input placeholder "Search KLIPY" (max 100 chars, 550ms debounce); status 12px muted ("GIFs werden geladen …", "{n} angesagte GIFs", "{n} GIFs zu „{q}“", "Keine GIFs gefunden.", errors per `gifs/api.ts:63-91`); input like the emoji search (radius 4, border 1px light `#dcd6cc` / dark `#a4abb1`, padding 8); on an error with no GIFs a button "Erneut versuchen" (radius 4, border currentColor, padding 8 12, 14px); grid 3 columns (≥480px window), gap 6, max-height 50% window (400 @800, 450 @900), tiles (462-12)/3 = **150 x 112**, radius 7, bg panel, image cover, hover brightness 1.08, focus outline 2px `--lr-focus` offset 2; animates unless motion is reduced or "GIFs automatisch abspielen" is off (then only the hovered/focused tile); "Weitere GIFs anzeigen"/"Lädt …" (same button style); footer "Powered by KLIPY" 11px muted right-aligned. Column gap of the whole picker 12 (`GifPicker.tsx:122-189`, `chat.css:1044-1072`).
With an empty search (GEL-351) three headed sections (13px/600) in that scroll area: "Favoriten" (if any; 6, then "Alle {n} Favoriten anzeigen" / "Weniger anzeigen"), "Themen" (8 tiles, 4 columns, 44 high, radius 7, `--lr-surface`, 14px/600; a click searches the word at once) and "Angesagt". Every tile has the star of §14.

---

## 23. TypingBar

`components/TypingBar.tsx`, `ws/live.ts:20-23,145-150`, `chat.css:1810-1852`.
- Always 28px tall (reserved, no relayout), flex, align center, gap 7, padding 0 **22**, 12px muted.
- When someone types: three dots (4x4 circles, gap 3, currentColor) animating 1.2s ease-in-out infinite: opacity .35 → 1 and translateY -2px at 30%, delays 0 / 0.15s / 0.3s. Then text (single line, ellipsis). Since v0.23 (GEL-81) that is the style "dots"; a typist may have chosen "pulse" or "still" (protocol-gateway §6.2).
- Text: "{A} tippt…", "{A} und {B} tippen…", "{A}, {B} und {n} weitere tippen…"; unknown member "Jemand". Entries expire 6s after the last typing event; own typing excluded.

---

## 24. Search overlay (header search)

`messages/MessageSearch.tsx:73-152`, `chat.css:1854-1929`. After 250ms of typing, the list area is replaced (same box): summary line (padding 10 20 0, 12px muted, gap 8) the scope switch (`ChipGroup`: "Dieser Server" / "Dieser Kanal", in a DM "Alle Direktnachrichten" / "Diese Unterhaltung"; chips 32 high; GEL-137) + right button "Zurück zum Chat" (padding 4 8, radius 7, 12px/600 muted, hover `--lr-hover`), which wraps under the switch where both have no room in one line. The search starts in the whole server or all DMs; the switch is remembered per device, a shortcut's scope holds until the field is left empty. In a role preview the search stays in the channel and there is no switch. Results (padding 10 12 16, 14px): hit button full width, padding 10 12, radius 7, hover `--lr-hover`; line 1 (13px, baseline, gap 8): bold author + where the hit is (`#channel`, a voice channel's bare name or `@` and the DM's person; 400 muted; only beside the switch) + time (11px muted, `formatWhen`, §8.5), author and place shortened with "…", never the time; line 2 message text (margin-top 2, pre-wrap, text colour; non-interactive markdown; the words found (`searchTerms`) in `<mark class="lr-search-mark">`, warning at 30%, only in plain text, never in code, links or spoilers); line 3 "Nachricht im Kontext öffnen" 12px muted (accent-text on hover). States "Suche läuft…", "Keine Nachrichten gefunden.", "Die Suche konnte nicht geladen werden." + "Erneut laden" (state paragraphs padding 6 8, muted), "Ältere Treffer"/"Lädt…" (`.lr-button-secondary`). Non-interactive code block preview: padding 6 8, max-height 8em, clipped. Hits are listed newest first unless "Älteste" is chosen. The search overlay (and the context view below) covers the list area only; the unread bar and jump pill are hidden while it is open. Hit accessible label "Zur Nachricht von {author} in {place}: {text or "Datei"}", without " in {place}" where none is shown. A hit of the open conversation opens in its context; another one's conversation opens at the message, as with a message link. On a server, runs of hits by blocked people are folded as in the list ("Blockierte Nachricht · Anzeigen").

Filters (GEL-141; `messages/searchFilters.ts`, `SearchFilterRow.tsx`, `components/SearchField.tsx`). The field's text holds them, so the row and the typed form always agree: `from:` and `mentions:` (a username, or a name in quotes), `has:` (`file`, `image`, `video`, `link`), `before:`, `during:` and `after:` (`YYYY-MM-DD`, the reader's days). The keys are English in both languages. A key with a value it does not know stays a word. The same cases check both clients (`messages/searchFilters.cases.json`).

- Filter row under the switch (padding 8 20 0, gap 6, 12px, wraps): "Von", "Erwähnt", "Enthält", "Datum", each min-height 26, padding 0 8, border 1px `--lr-border-strong`, `--lr-radius-small`. A set one reads "Von: Lena" with border `--lr-accent`, bg `--lr-selected` and a cross (12px, "Filter „Von“ entfernen"). A click writes the key into the field, which then suggests the values. "Datum" asks for the other end once "Vor" or "Nach" is set.
- Suggestions, 6px below the field, width 280, right-aligned: the filters a typed word begins (label and key), people (avatar, name, @username), kinds of content, or for a date the panel with the choice "Vor" / "Am" / "Nach", a day, "Heute", "Gestern" and "Übernehmen". ↑ and ↓ choose, Enter or Tab takes the chosen one, a click too. For a word none is chosen until an arrow key is used, so Enter stays free. Esc closes the suggestions of a value first, then clears the field.
- Line below the row: "{n} Treffer" (12px muted; "1000+ Treffer" above 1000) and the order "Neueste" / "Älteste" at the right. With "Älteste" the list starts with the oldest hit and its button reads "Neuere Treffer".
- Marked are the words the server names in `matched`, so forms of a word are marked too.
- A hit's files follow its text (padding 0 12 10): pictures at most 160x160, a grid at most 200 wide, other files as the chat's file rows without a preview, a GIF 100 high. The viewer opened from a hit has no "Zur Nachricht springen". A spoiler is covered as in the chat (§13.10), a video as a row.

### 24.1 Context view (a search hit opened, or a reply whose original is not loaded)

`messages/MessageContext.tsx:52-134`, `MessagePane.tsx:551-582`, `messages/MessageSearch.tsx:63-72`. Replaces the list area (absolute inset 0, flex column). All Tailwind: bare `border` = **currentColor** (`--lr-text`), bare `rounded` = 4px.
- Top bar: flex wrap, gap 8, padding 12, border-bottom 1px currentColor (= `--lr-text`). Buttons (radius 4, border 1px currentColor, padding 8 12, inherit 16px/24px → height 42): "Zurück zu den Treffern" (only when opened from search) then "Zurück zum Chat".
- Body: flex 1, scroll, padding 12 0. Loading: "Nachrichtenkontext wird geladen…" (padding 0 16). Error (padding 0 16): "Diese Nachricht ist nicht mehr verfügbar oder du hast keinen Zugriff mehr." (API code `not_found`/`forbidden`) else "Der Nachrichtenkontext konnte nicht geladen werden."; button "Erneut laden" (margin-top 8, radius 4, border currentColor, padding 8 12).
- Messages: each rendered as a full group-head MessageRow (`continued=false` always, no dividers). The target message is wrapped: margin 0 4, radius 4, border **2px `--lr-accent`**, bg alpha accent 12% (≈ `#312c21` / `#f6ecda` on bg), scrolled to the vertical centre and focused. Label "Gefundene Nachricht von {author}". Section label "Nachrichtenkontext".

### 24.2 Keyboard focus ring (all controls)

`index.css:235-240`: any button/link/input/textarea/select/summary/[tabindex] with `:focus-visible` gets outline 2px `--lr-focus` (`#f3b752` / `#836026`), outline-offset 2, plus box-shadow `0 0 0 2px --lr-bg` (a bg-coloured gap ring). Exceptions: the composer textarea and header search input (the field border shows focus instead). Only for keyboard focus, never after a mouse click.

### 24.3 Pin list (v0.24, GEL-116)

`messages/PinnedMessages.tsx`, `chat.css` `.lr-pin*`, native `screens/chat/pins.rs`. Over the list area like the hits, from the header's pin button; the same summary line with "Angepinnte Nachrichten" and "Zurück zum Chat". The newest pin first, each (padding 10 12, 1px `--lr-border` between them, row gap 4): bold author 13px + time 11px muted; the excerpt of the delete question; the files as chips (§21) without a button, a spoiler file only as "Spoiler" (11px muted) without picture, name or size unless spoilers need no click; "Springen" (secondary, small), which goes to the message as a reply does, and for who may pin "Abpinnen" (ghost, small). Runs by blocked people are folded as in the list; in a DM nothing is. States "Angepinnte Nachrichten werden geladen…", "Hier ist noch keine Nachricht angepinnt.", "Die angepinnten Nachrichten konnten nicht geladen werden." + "Erneut laden". Esc, the pin button and "Zurück zum Chat" close it. Typing in the search puts the hits over it.

### 24.4 Saved messages (v0.24, GEL-120)

Web `bookmarks/`; desktop `shell/overlays/{saved,reminder}.rs`, `commands/bookmarks.rs`. Protocol: protocol-rest-auth.md §6.3c. Until the marks are read, and at a server without bookmarks, nothing of this shows.

- **Mark:** a saved message has `BookmarkIcon` (`M6 3h12v18l-6-4-6 4Z`) **12** in `--lr-accent` in the row's left margin, 5 from the left, 9 from the top (7 in a continued row), tooltip "Gespeichert". It moves nothing.
- **Reminder dialog** "Erinnerung": "In 30 Minuten", "In 1 Stunde", "In 3 Stunden", "Morgen um 09:00" (the next calendar day in the device's zone), then a date and time as in §21.10, confirm "Erinnern". From 1 minute to 366 days ahead; otherwise the field says why. It stays open until the server took the time and shows its refusal; then a toast "Erinnerung: {Zeit}". Reminding of a message that is not saved saves it.
- **List** "Gespeichert", a large dialog from the user panel's button, the newest bookmark first. A row: "#channel · Server" or "@Name" and at the right the reminder with `ClockIcon` 13, "Erinnerung: {Zeit}" muted or "Fällig seit: {Zeit}" 600; the author and time; the excerpt of the delete question; the files by name, a spoiler file only as "Spoiler". Then "Springen", "Erledigt" (with a reminder: ends it, the bookmark stays), "Erinnern…" / "Erinnerung ändern…" and "Entfernen". A message that is gone or out of reach says only "Nachricht nicht mehr verfügbar" and its reminder, with "Entfernen". Empty: "Keine gespeicherten Nachrichten."
- **Due reminder:** a toast of 12s, as a direct message's, also over its own conversation: where, "Erinnerung: Nachricht von {Name}", the excerpt. Out of front a system notification with that title, or "Erinnerung an eine gespeicherte Nachricht" alone while the content is hidden. A click opens the message.

### 24.5 What a conversation shared (v0.24, GEL-148)
`components/DetailsPanel.tsx`, `details.css`, native `screens/chat/details.rs`. Over the list area like the pin list; under 801px it fills the pane, header and composer included. Head (padding 0 20, 1px `--lr-border` below): the tabs "Medien", "Dateien", "Links", "Angepinnt" (min height 40, padding 0 12, gap 4; the open one `--lr-text` 600 with a 2px `--lr-accent` line) and "Zurück zum Chat" at the right; in a panel up to 480 wide (a phone, the chat beside a voice stage) that is a `BackIcon` **20** at the left. Below the head stands the channel's topic, if it has one (v0.31, GEL-186): "Thema" 13px bold over the whole text, padding 12 20, at most 40% of the panel high, then it scrolls, 1px `--lr-border` below. It opens at "Medien"; on the web, later at the tab that was open last.

- **Medien:** a grid (columns at least 160, gap 12, padding 6 8), each tile a 4:3 cover (radius md, 1px `--lr-border`; a video with a 40px play disc), below it the author 12px bold over the time 11px muted and the 28px button "Zur Nachricht springen". A click opens the viewer, which steps through the pictures of that message; a video plays there. The desktop app plays no video: the tile has its name and size, and a click saves it.
- **Dateien** and **Links:** rows (padding 10 8, 1px `--lr-border` between them) with the file's download chip (§13), or the title in `--lr-accent-text` over the address 12px muted (only the address where there is no title); author and time below, "Springen" (secondary, small) at the right.
- **Angepinnt:** the pin list of §24.3 without its summary line.

A spoiler is covered as in the chat until it is clicked. Runs by blocked people are folded as in the list; in a DM nothing is. The next page loads 600px before the end. States "Wird geladen…", "Hier wurden noch keine Bilder oder Videos geteilt.", "Hier wurden noch keine Dateien geteilt.", "Hier wurden noch keine Links geteilt.", "Die Liste konnte nicht geladen werden." + "Erneut laden".

---

## 25. Breakpoints (for completeness; none active at 1280x800 or 1600x900)

| Query | Change | Ref |
|---|---|---|
| ≤1130px | member panel becomes drawer; header padding-right 128 | `chat.css:1705-1710,1996-2001` |
| ≤800px | row padding-inline 16; composer padding 0 12 12; textarea 16px; dividers padding-inline 16; typing bar padding-inline 18; header padding-left 16; search icon-only 34px; unread bar padding-left 16; live pill → strip | `chat.css:279-283,1711-1739,1848-1852,1972-1977,2051-2058` |
| ≤640px | link preview images 72x72 thumbnails, title clamp 2, description clamp 2; menus/modals become bottom sheets | `chat.css:676-703`, `ui/popoverPosition.ts:5` |
| ≤520px | unread bar wraps | `chat.css:284-296` |
| ≤500px height | composer/typing hidden during search | `chat.css:1740-1748` |
| pointer: coarse | 44px controls, composer auto-grow, no hover bar | `chat.css:807-829,1447-1508`, `index.css:161-169` |

---

## 26. Icons (`components/Icons.tsx`)

All: viewBox 24x24, `fill none`, `stroke currentColor`, stroke-width 2 (in viewBox units → scales with size, e.g. 1.17px at 14px), round caps and joins (`Icons.tsx:5-19`).

| Icon | Used at (size) | Path data |
|---|---|---|
| HashIcon | header 18, history start 20 | `M4 9h16M4 15h16M10 3 8 21M16 3l-2 18` |
| SearchIcon | header search 16 | circle (11,11) r7; `m20 20-4-4` |
| ReplyIcon | bar 14, reply header 13, composer reply 14, menu 18 | `M9 14 4 9l5-5`; `M4 9h10.5a5.5 5.5 0 0 1 0 11H11` |
| ForwardIcon | label of a forwarded message 13, menu 18 | `m15 5 6 6-6 6`; `M21 11h-9a8 8 0 0 0-8 8` |
| PencilIcon | bar 14, menu 18 | `M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z` |
| MoreIcon | bar 14 | circles r1 at (5,12), (12,12), (19,12) |
| SmileIcon | bar 16, inline chip 15, composer 18 | circle (12,12) r9; `M8.5 14.5a4.5 4.5 0 0 0 7 0M9 9.5h.01M15 9.5h.01` |
| PlusIcon | menu 18 | `M12 5v14M5 12h14` |
| CopyIcon | menu 18, code block 13 | rect x9 y9 w12 h12 rx2; `M5 15H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v1` |
| TrashIcon | menu 18 | `M3 6h18M8 6V4h8v2M19 6l-1 14H6L5 6M10 11v6M14 11v6` |
| PaperclipIcon | composer 18, files 15, reply 12 | `m21.4 11.6-9.2 9.2a6 6 0 0 1-8.5-8.5l9.2-9.2a4 4 0 0 1 5.7 5.7l-9.2 9.1a2 2 0 0 1-2.8-2.8l8.5-8.4` |
| SendIcon | composer 17 | `M4 12 20 4l-6 16-3-7-7-1Z`; `m11 13 9-9` |
| CloseIcon | reply cancel 14, attachment remove 14, preview remove 12, modal/lightbox 18 | `M6 6l12 12M18 6 6 18` |
| ArrowDownIcon | jump pill 15 | `M12 5v14M6 13l6 6 6-6` |
| PollIcon | system row 14, composer menu 16 | `M5 21V10M12 21V4M19 21v-7` |
| LiveIcon | voice | filled circle (12,12) r3 (no stroke); `M5 12a7 7 0 0 1 2-4.9M19 12a7 7 0 0 0-2-4.9M8.5 7.5a9 9 0 0 1 7 0M8.5 16.5a9 9 0 0 0 7 0` |
| WarningIcon | send status 13, summary 14 | `M10.3 3.9 2.4 17.6A2 2 0 0 0 4.1 20.6h15.8a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z`; `M12 9v4M12 17h.01` |
| CheckIcon | download started 15, copied 13 | `m5 12.5 4.5 4.5L19 7` |
| BellIcon | header 16 | `M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9`; `M10.3 21a1.94 1.94 0 0 0 3.4 0` (`Icons.tsx:364-371`) |
| BellOffIcon | header 16 (muted) | `M8.7 3A6 6 0 0 1 18 8a21.3 21.3 0 0 0 .6 5M17 17H3s3-2 3-9a4.67 4.67 0 0 1 .3-1.7`; `M10.3 21a1.94 1.94 0 0 0 3.4 0M2 2l20 20` (`Icons.tsx:373-380`) |
| UsersIcon | header member toggle 18 | circle (9,7.5) r3.5; `M2.5 20a6.5 6.5 0 0 1 13 0M16 4.5a3.5 3.5 0 0 1 0 6.5M18 14a6 6 0 0 1 3.5 6` (`Icons.tsx:282-288`) |
| SpeakerIcon | header title of a voice channel 18 | `M11 5 6 9H3v6h3l5 4V5Z`; `M15.5 8.5a5 5 0 0 1 0 7M18.5 5.5a9 9 0 0 1 0 13` (`Icons.tsx:29-36`) |

---

## 27. German strings (verbatim)

Pane/list: "Suchen", "In dieser Unterhaltung suchen", "Auf diesem Server suchen", "In allen Direktnachrichten suchen", "Wörter oder eine Phrase in Anführungszeichen", "Strg F", "Lesestatus nicht gespeichert.", "Erneut versuchen", "Nachrichten", "Ältere Nachrichten…", "Nachrichten konnten nicht geladen werden.", "Ältere Nachrichten konnten nicht geladen werden.", "Erneut laden", "Wird geladen…", "Anfang des Kanals.", "Anfang der Unterhaltung.", "Dieser Kanal ist für {summary}.", "Dieser Kanal ist nur für den Inhaber.", "Kanal bearbeiten", "Leute einladen", "Noch keine Nachrichten. Schreib die erste.", "Heute", "Gestern", "Neu", "Neue Nachrichten", "Ungelesene Nachrichten", "1 neue Nachricht", "{n} neue Nachrichten", " seit {time}", "Springen", "Als gelesen markieren", "Esc", "Zu den neuesten Nachrichten".
Row: "(bearbeitet)", "Bearbeitet am {full}", "Antworten", "Nachricht bearbeiten", "Weitere Aktionen", "Reaktion hinzufügen", "Wird gesendet…", "Nicht gesendet", "Erneut senden", "Bearbeiten", "Verwerfen", "Diesen Kanal oder diese Unterhaltung gibt es nicht mehr, oder du hast keinen Zugriff mehr.", "Die Nachricht ist zu lang.", "Referenz: {reference}", "Die ursprüngliche Nachricht wurde gelöscht.", "Weitergeleitet", "Direktnachricht", "Zum Original", "GIF", "Anhang", "Esc bricht ab · Enter speichert", "Wird beim Speichern entfernt", "Anhang behalten", "{file} behalten", "Abbrechen", "Speichern".
Menu: "Weiterleiten", "Reagieren", "Mit {e} reagieren", "Reaktion {e} entfernen", "Andere Reaktion auswählen", "Reaktionen ansehen", "Text kopieren", "Löschen", "Löschen (Umschalt: ohne Nachfrage)", "Nachricht von {author}", "Text kopiert.", "Der Text konnte nicht kopiert werden.", "Nachricht löschen?", "Nachricht von {name} löschen?", "1 Anhang", "{n} Anhänge", "Das lässt sich nicht rückgängig machen.", "Halte Umschalt gedrückt, um diese Frage zu überspringen.".
Content: "Kopieren", "Kopiert", "Kopieren nicht möglich", "Spoiler anzeigen", "@Unbekannt", "Alle, die gerade online waren".
Attachments/previews: "{file} vergrößern", "Bild konnte nicht geladen werden.", "Herunterladen", "Download gestartet", "Wird hochgeladen … {n} %", "Wartet", "Vorschau wird geladen…", "Vorschau nicht verfügbar.", "Ausklappen", "Einklappen", "Öffnen", "{n} weitere Zeilen", "Zeilenumbruch", "Quelltext", "Formatiert", "Wiedergabegeschwindigkeit", "Vorschau: {name}", "Bild vergrößern", "Spoiler", "Als Spoiler markieren", "Vorschauen entfernen", "Video abspielen", "▶", "Schließen".
Reactions: "Reaktionen", "{e}: {n} Reaktion(en), du hast reagiert", "du", "{a} und {b}", "und {n} weitere", "Reaktion auswählen", "Ehemaliges Mitglied", "Entfernen".
Composer: "Nachricht an #{channel}", "Nachricht an @{peer}", "Datei anhängen", "Emoji einfügen", "GIF senden", "Senden", "Antwort an {name}", " · Esc bricht ab", "Antworten abbrechen", "Loslassen zum Anhängen", "Anhänge", "{file} entfernen", "Anhang entfernen", "Anhang bearbeiten", "Dateiname", "Beschreibung (Alt-Text)", "Gib einen Dateinamen ein.", "Zieh Dateien auf den Chat, um sie anzuhängen.", "Nichts angehängt. Zieh Dateien auf den Chat.", "{n} Zeichen übrig", "{n} Zeichen zu viel", "1 Nachricht nicht gesendet", "{n} Nachrichten nicht gesendet", "Anzeigen", "Du kannst in diesem Kanal nicht schreiben.", "Nur {Rollen} können hier schreiben.", "Nur Administratoren können hier schreiben.", "Erwähnen", "Alle Mitglieder", "Alle, die gerade online sind", "Nicht angehängt: {names}. {reason}".
Voice messages: "Sprachnachricht aufnehmen", "Während eines Anrufs kannst du keine Sprachnachricht aufnehmen.", "Aufnahme läuft", "Das Limit von 10 Minuten ist erreicht.", "Die Aufnahme ist fehlgeschlagen.", "Verwerfen", "Sprachnachricht ({length})", "Abspielen", "Pausieren", "Position", "Die Datei konnte nicht abgespielt werden." (desktop).
Typing: "{a} tippt…", "{a} und {b} tippen…", "{a}, {b} und {n} weitere tippen…", "Jemand".
Pickers: "Emoji suchen", "Kategorien", "Hautfarbe", "Standard", "Hell", "Mittelhell", "Mittel", "Mitteldunkel", "Dunkel", "{n} Emojis gefunden", "Emoji-Auswahl", "Häufig verwendet", "Unicode {v} / CLDR {c} – Lizenz", "Emoji-Auswahl wird geladen…", "Die Emoji-Auswahl konnte nicht geladen werden.", "Seite neu laden", "GIF suchen", "Search KLIPY", "GIF-Auswahl", "Weitere GIFs anzeigen", "Lädt …", "Powered by KLIPY", "GIFs werden geladen …", "{n} angesagte GIFs", "{n} GIFs zu „{q}“", "Keine GIFs gefunden.".
Header: "Ganzes Thema anzeigen", "Profil von {peer}", "Online", "Abwesend", "Offline", "Benachrichtigungen", "Stummgeschaltet", "Benachrichtigungen für {name}", " (stumm)", "Mitgliederliste", "Mitgliederliste einblenden", "Mitgliederliste ausblenden", "Live", "Du", "Jemand", "{a} und {b}", "{a}, {b} und {c}", "{a}, {b} und {n} weitere", " in {channel}", " +{n}", "{names} ist live" / "sind live" / "Du bist live" / "seid live", "Zuschauen", "Zum Kanal".
Pins: "Angepinnte Nachrichten", "Angepinnte Nachrichten, neu angepinnt", "Nachricht anpinnen", "Nachricht abpinnen", "Nachricht anpinnen?", "Anpinnen", "Abpinnen", "Nachricht nicht angepinnt.", "Nachricht nicht abgepinnt.", "Dieser Kanal hat schon 50 angepinnte Nachrichten. Pinne zuerst eine ab.", and the states of §24.2.
Saved: the texts of §24.4, "Gespeichert, {n} Erinnerung(en) fällig", "Nachricht nicht gespeichert.", "Nachricht nicht entfernt.", "Du kannst bis zu 500 Nachrichten speichern. Entferne zuerst einige.", "Du kannst dich höchstens ein Jahr im Voraus erinnern lassen."
Context view: "Nachrichtenkontext", "Zurück zu den Treffern", "Zurück zum Chat", "Nachrichtenkontext wird geladen…", "Diese Nachricht ist nicht mehr verfügbar oder du hast keinen Zugriff mehr.", "Der Nachrichtenkontext konnte nicht geladen werden.", "Erneut laden", "Gefundene Nachricht von {author}", "Zur Nachricht von {author}: {text}", "Datei".
Search: "Nachrichten suchen", "Treffer in dieser Unterhaltung", "{n} Treffer", "Reihenfolge", "Neueste", "Älteste", "Filter", "Von", "Erwähnt", "Enthält", "Datum", "Vor", "Am", "Nach", "Filter „{filter}“ entfernen", "Datei", "Bild", "Video", "Link", "Vorschläge für die Suche", "Niemand mit diesem Namen", "Vor, an oder nach einem Tag", "Tag", "Übernehmen", "Wo gesucht wird", "Dieser Server", "Dieser Kanal", "Alle Direktnachrichten", "Diese Unterhaltung", "Zurück zum Chat", "Suche läuft…", "Die Suche konnte nicht geladen werden.", "Keine Nachrichten gefunden.", "Nachricht im Kontext öffnen", "Ältere Treffer", "Neuere Treffer", "Lädt…".

---

## 28. Data the UI reads (`messages/types.ts`)

Message (`messages/types.ts:22-54`): `id` (`tmp:` prefix = pending local), `revision?` (number), `created_order?` (number), `channel_id`, `author {id, name, avatar_url: string|null}`, `content` (wire text with `<@uuid>` tokens; empty for a GIF), `created_at` (ISO), `edited_at` (ISO|null), `attachments[] {id, filename, content_type, size, voice?: {duration_ms, waveform}}` (client-only `preview_url`, `upload: "waiting"|"uploading"|"done"`), `reactions?[] {emoji, user_ids[]}`, `gif? {provider (default "klipy"), slug, title, width, height, url, still|null}` (dropped unless slug/url strings and width/height > 0), `mentions?[]` (user ids), `mention_everyone?`, `reply? {id, deleted, author?{id,name}, excerpt?, has_attachment?, voice_ms?, has_gif?}` (a deleted original is only `{id, deleted:true}`), `forward? {created_at, origin?{server_id?, channel_id, channel_name?, message_id}}` (§9.1; `null` reads as absent), `previews?[] {url, site_name?, title?, description?, image?{url,width,height}, youtube_id?}`, `nonce?` (echo of the sender's attempt uuid).
Normalisation the UI relies on: Redis cjson may send `{}` for an empty array — treat any non-array `attachments`/`reactions`/`mentions`/`previews` as empty. A preview is kept only if `url` is http(s); its `image` only if `image.url` starts with `/api/previews/` and width/height > 0; `youtube_id` only if it matches `^[A-Za-z0-9_-]{11}$` (`types.ts:143-174`). Reply excerpt ≤ 100 chars, server-made (`REPLY_EXCERPT_MAX`).
Page: `{messages (oldest → newest), has_more}`; older page cursor = `"{created_at}|{id}"` of the oldest row; page size 50 (`rules.ts:7`). Content limit 2000 chars (`messages/rules.ts:6`).

---

## 29. Gaps and implementation notes

1. Font weight 650 (author name, header title) and 800 (GIF button) need a variable-font instance; egui cannot synthesize them.
2. CSS `line-height: 1.5` places glyphs centred in a 21.75px box for 14.5px text; egui's default row height differs — set explicit row heights per §8 to keep row tops aligned (cumulative drift breaks SSIM fast).
3. Text with `overflow-wrap: anywhere` + `pre-wrap`: wrap at any character when a word does not fit, keep author newlines.
4. Native `<video>`/`<audio>` controls (§13.6) and the YouTube iframe (§15) have no egui equivalent; draw a poster frame/black box of the same size and open externally.
5. Widths at 1280/1600 assume the shell columns from `index.css:146-149` (rail 64, sidebar 224, members 248); the shell spec owns those.
6. Image/preview/avatar loading states: reserve the sizes in §13 before load so rows do not jump.
7. `mix()` values in §1.3 apply only to the two default presets; for other themes compute them at runtime with the formulas given.
