# Spec: ui-voice (VoiceRoom, stage, tiles, call bar, settings, native media)

Source of truth: `web/src` at branch `claude/native-foundation`. All paths below are relative to `web/src/` unless they start with `desktop/`. Every value was read from the CSS/TS, not estimated. "dark"/"light" = the built-in presets `dark` ("Gelabber Dunkel") and `light` ("Gelabber Hell"), style `clear` (`theme/presets.ts:5-21`, `theme/defaults.json`), passed through `fixContrast` (`theme/presets.ts:227`) and `themeVariables` (`theme/model.ts:295-391`). Hex values for derived tokens were computed by running `themeVariables()` itself.

Conventions for implementers:
- 1 CSS px = 1 egui point at UI scale 1 ("Normal"; `--lr-ui-scale` `index.css:111`, html `zoom`). Desktop pointer is fine, so `(pointer: coarse)` rules do NOT apply; they are listed only where they change behaviour.
- `color-mix(in srgb, A p%, transparent)` = A with alpha p. `color-mix(in srgb, A p%, B)` = per-channel linear mix in sRGB gamma space (same as `mix()` in `theme/model.ts:124`).
- Font: "Gelabber Inter" = Inter 4.1 variable (`index.css:41-76`, files `fonts/InterVariable-*.woff2`). Load the same TTF/woff2 into egui. Weights used: 400, 500, 600, 650, 700.
- Icons: all from `components/Icons.tsx`, 24x24 viewBox, `fill:none; stroke:currentColor; stroke-width:2; round caps/joins` (`Icons.tsx:5-19`), drawn at the given `size` (stroke scales with size: stroke = 2*size/24). SVG data in section 14.

---

## 1. Tokens (both presets)

### 1.1 Colours (`theme/model.ts:187-238, 347-369`; `index.css:95`)

| Token | Dark | Light | Notes |
|---|---|---|---|
| `--lr-bg` | `#17191a` | `#f8f5f0` | |
| `--lr-panel` | `#1d2021` | `#f4f0e9` | call bar bg, chip-group bg |
| `--lr-surface` | `#272b2d` | `#ece7df` | person cards/chips |
| `--lr-rail` | `#131617` | `#eee9e1` | |
| `--lr-elevated` | `#252829` | `#fcfbf9` | popovers, modal |
| `--lr-text` | `#eef0ee` | `#252829` | |
| `--lr-muted` | `#a4abb1` | `#5c646b` | |
| `--lr-subtle` | `#93989b` | `#616467` | |
| `--lr-border` | `#2c3032` | `#dcd6cc` | |
| `--lr-border-strong` | `#717475` | `#86837e` | |
| `--lr-accent` | `#f3b752` | `#e8a638` | |
| `--lr-accent-ink` | `#111111` | `#111111` | text on accent |
| `--lr-accent-text` / `--lr-focus` | `#f3b752` | `#836026` | focus ring colour too |
| `--lr-hover` | `#2e3131` | `#e3e0da` | |
| `--lr-selected` | `#443b2a` | `#f2e3c9` | |
| `--lr-online` | `#85d69b` | `#287a45` | speaking ring |
| `--lr-online-text` | `#85d69b` | `#277643` | |
| `--lr-warning` | `#d8a657` | `#a27e44` | |
| `--lr-danger` | `#f39b98` | `#a12b29` | |
| `--lr-danger-bg` | `#8f302d` | `#b33b38` | leave button |
| `--lr-live` / `--lr-on-live` | `#ff7b5c` / `#111111` | `#db5b24` / `#111111` | Live badge, Live button |
| `--lr-on-danger` | `#ffffff` | `#ffffff` | |
| `--lr-backdrop` | `rgba(9,12,13,0.72)` | `rgba(37,40,41,0.45)` | modal backdrop |
| `--lr-tile-1..8` (avatar tints) | `#634336 #635636 #4e6336 #366349 #365d63 #364963 #433663 #633653` | `#ead2c8 #eae0c8 #daeac8 #c8ead6 #c8e5ea #c8d6ea #d2c8ea #eac8dd` | picked by `personTint(name)` (`components/initials.ts:43-53`, FNV-1a 32-bit, `0x45d9f3b` scramble, `% 8 + 1`) |

Derived composites used in this area (pre-computed):

| Use | Formula | Dark | Light |
|---|---|---|---|
| `.voice-control-compact.is-off` bg in dock (`room.css:1189-1191`) | danger-bg @16% over panel | `rgba(143,48,45,.16)` ≈ `#2f2323` | `rgba(179,59,56,.16)` ≈ `#ead3cd` |
| Leave hover (`room.css:1238-1240`) | danger-bg 88% + black 12% | `#7e2a28` | `#9e3431` |
| `.voice-room-primary:hover` (`room.css:783-785`) | accent 86% + white 14% | `#f5c16a` | `#ebb254` |
| Reconnecting text (`room.css:1098-1100`) | warning 70% + text 30% | `#dfbc84` | `#7d643c` |
| Playback row bg (`room.css:1543`) | accent 14% + panel | `#3b3528` | `#f2e6d0` |
| Kino strip person bg (`room.css:307`) | panel @92% alpha | `rgba(29,32,33,.92)` | `rgba(244,240,233,.92)` |
| Speaking glow inside video (`room.css:1728-1729`) | speaking @50% | `#85d69b80` | `#287a4580` |

Theme-independent constants (identical in light and dark): video bg `#0b0d0e`; stage overlay pills `rgba(10,12,13,0.62)` / hover `0.82` / Kino `0.72` / Kino hover `0.88`; mute marks on pictures `#f39b98` (hard-coded, `room.css:173`); Kino secondary text `#c9cdd0`; watch strip `rgba(18,20,21,0.92)`.

### 1.2 Type scale (`index.css:98-106`), `font: weight size/line-height`

| Token | Value |
|---|---|
| `--lr-type-caps` | 600 11px / 1.3 |
| `--lr-type-meta` | 400 12px / 1.4 |
| `--lr-type-ui` | 500 13px / 1.35 |
| `--lr-type-body` | 400 14px / 1.5 |
| `--lr-type-title-sm` | 600 16px / 1.3 |
| `--lr-type-title` | 600 20px / 1.25 |

### 1.3 Radii (style `clear`, `theme/model.ts:290-294, 374-381`)

| Token | px |
|---|---|
| `--lr-radius-xs` | 3 |
| `--lr-radius-sm` / `--lr-radius-small` | 5 |
| `--lr-radius-md` / `--lr-radius` | 7 |
| `--lr-radius-lg` | 10 |
| `--lr-radius-xl` | 14 |
| `--lr-radius-full` | 999 |

### 1.4 Sizes, shadows, motion (`index.css:108-172`, `theme/model.ts:382-389`)

| Token | Value |
|---|---|
| `--lr-control-xs/sm/md` | 28 / 32 / 36 px (44 under `pointer:coarse`) |
| `--lr-rail-width` + `--lr-sidebar-width` = `--lr-navigation-width` | 64 + 224 = 288 px |
| `--lr-members-width` | 248 px |
| `--lr-header-height` | 52 px |
| `--lr-dock-height` | 56 px |
| `--lr-shadow-1` | dark `0 8px 24px rgba(0,0,0,.32)`; light `0 8px 24px rgba(60,45,20,.12)` |
| `--lr-shadow-2` | dark `0 18px 48px rgba(0,0,0,.5)`; light `0 18px 48px rgba(60,45,20,.18)` |
| durations | micro 100ms, fast 120ms, std 180ms, large 240ms, exit 130ms, large-exit 170ms |
| easings | `--lr-ease` cubic-bezier(.2,.8,.2,1); standard (.2,0,0,1); exit (.4,0,1,1) |
| `--lr-press-scale` | 0.97 (buttons scale on :active) |
| Reduced motion | all durations 0, press scale 1, speaking glow / spinner / connecting pulse stop (`index.css:150-172`, `room.css:1632-1646, 1741-1748`) |

### 1.5 Speaking indicators (shared)

| Where | Rule | Source |
|---|---|---|
| Avatar (`.gel-avatar.is-speaking`) | `box-shadow: 0 0 0 2px speaking` + `::after` (same circle) `box-shadow: 0 0 0 4px speaking@30%, 0 0 8px 4px speaking@45%`, opacity animates 0.45→1→0.45, 1.2s ease-in-out infinite (`@keyframes lr-speaking-glow { 50% {opacity:1} }`) | `index.css:1258-1288` |
| Video tile (`.voice-video-tile.is-speaking`) | `::after` inset ring `inset 0 0 0 3px speaking` opacity 1; `::before` `inset 0 0 22px 6px speaking@50%` opacity 0.45 animated with the same keyframes; both fade in/out 0.15s ease-out; drawn ABOVE the video, below labels (z-index 1) | `room.css:1713-1748` |
| Person card/chip (`.voice-room-participant.is-speaking`) | `border-color: speaking; box-shadow: 0 0 0 1px speaking` (so 2px total green edge); status text colour → online-text | `room.css:623-629` |

"speaking" for a user = speaking detector true AND not muted AND not deafened (`VoiceRoom.tsx:163-167`; own user uses local muted/deafened).

---

## 2. Page placement and geometry (channel page of a voice channel)

`pages/ChannelPage.tsx:68-104`: `[content column: header(52) + scroll box(flex 1, overflow-y auto) containing VoiceRoom] [MemberPanel 248]`. The call bar is `position:fixed` and the workspace content reserves `padding-bottom: --lr-media-space` = measured dock height (`index.css:390-395`, `VoiceSessionControls.tsx:74-89`); on desktop that is 56 px.

Member panel: while the room has pictures (`staged`), the panel defaults to HIDDEN (`components/memberPanelState.ts:45-46`, `withVideo ?? true`) unless the user toggled it in that state; without pictures it uses the general remembered value (default visible).

Room box (`.voice-room`, the `<section>` inside the scroll box):

| Viewport | Member panel | Room box (w x h) | Notes |
|---|---|---|---|
| 1280x800, not staged | visible (default) | 744 x 692 | 1280-288-248; 800-52-56 |
| 1280x800, staged | hidden (default) | 992 x 692 | |
| 1280x800, Kino | n/a (hidden) | 1280 x 744 | rail, sidebar, header, member list `display:none`; dock spans from x=0 (`room.css:255-263`) |
| 1600x900, not staged | visible | 1064 x 792 | |
| 1600x900, staged | hidden | 1312 x 792 | |
| 1600x900, Kino | — | 1600 x 844 | |

Breakpoints that matter (all `max-width` unless noted):

| Query | Effect | Source |
|---|---|---|
| ≤640px | `narrow`: view forced to Raster, no view chips, stage becomes a 1-column scrolling grid (16:9 items), people grid 3 columns, avatar 56 | `VoiceRoom.tsx:133,317`; `room.css:799-886` |
| ≤800px | no Kino (`roomy` false); room inline padding 24 instead of 28; dock spans full width (no sidebar offset) | `VoiceRoom.tsx:262`; `room.css:793-797, 980-996` |
| ≤1023px | dock hides `.voice-control-text` ("Kein Mikrofon", "Live", "Verlassen"), leave padding 0 8; failed call wraps | `room.css:1039-1047, 1243-1251` |
| ≥801px | dock `left: 288px`, min-height 56, padding 8 16 | `room.css:980-996, 1010-1024` |
| ≤800px | workspace navigation (rail+sidebar) becomes a closed fixed drawer, so the room gains 288 px | `components/WorkspaceNavigation.tsx:7` (`NAVIGATION_DRAWER_MAX_WIDTH = 800`), `index.css:1718-1730` |
| ≤1130px | member panel is no longer an inline 248 px column: it becomes a fixed right-side modal drawer (closed by default, slides in 240 ms, `translate 100%→0`), opened by a fixed `Mitglieder {count}` trigger (32 high, padding 0 10, border 1, radius 5, bg panel, muted, 500 14px) at the header's right (top (52-32)/2 = 10, right 12); the header toggle button is hidden. The room therefore never loses 248 px at ≤1130 | `components/MemberPanel.tsx:68-103` (`breakpoint={1130}`), `index.css:1619-1700`, `components/chat.css:1996-2006` |
| ≥1131px | inline panel; when "hidden" it is `display:none` (`.member-panel-drawer.is-collapsed`) | `components/chat.css:2002-2006` |

At 1280 and 1600 none of the ≤ queries apply (1280 > 1130, so the member panel is inline there).

### 2.1 The chat beside the stage (v0.16, GEL-211)

`components/VoiceChat.tsx`, `components/useVoiceChat.ts`, `components/voiceChatState.ts`, `pages/ChannelPage.tsx` (`VoiceChannel`), `components/chat.css` (`.voice-channel-stage`, `.voice-chat-*`); native `desktop/ui/src/screens/voice/chat.rs`, `screens/shell.rs` (`voice_page`), `screens/layout.rs` (`chat_layout`).

Each voice channel has a chat of its own: the message pane of a text channel (ui-chat §3) for the voice channel's id. It is reachable without joining the call.

**Layout.** `page` is the width between the channel list and the member list (the room box of the table above).

| Page width | Mode | Geometry |
|---|---|---|
| ≥ stage minimum + `CHAT_MIN` 272 | column | `[stage: flex 1, ≥ its minimum] [chat: chosen width]`. Chat width = clamp(chosen ?? 340, 272, min(560, page - stage minimum)). The stage's minimum (`stageMin` / `layout::stage_min`) is two cards of the plain room in a row, `STAGE_MIN` 468 (2 x 200 + 12 + 2 x 28); in a busy room, more than 6 people (`STAGE_BUSY_PEOPLE`) or, inside the call, someone live, three, `STAGE_MIN_BUSY` 680 (3 x 200 + 2 x 12 + 2 x 28; design review F24, GEL-512). Outside the call a Live has no picture on the stage, only its card, and leaves the minimum as it is. The room's people and Lives come from the voice roster (web `useVoiceRoster`, native `State::voice` and `State::live`), whether the user is inside from the call (web `useVoice`, native `session::joined`). At 1280x800 with both sidebars at their defaults: page 744 → stage 468, chat 276; a busy room folds the member list (page 992 → stage 680, chat 312). At 1600x900: stage 724, chat 340 |
| < stage minimum + 272 | panel | the open chat takes the stage's place, as wide as the page; the stage stays mounted under it on the web (`display: none`), the native app does not draw it |

- Member list folds (design review F1): where the page is under the stage's minimum + 272 beside the member list but not without it (under 740: 1028 to 1275 wide in the app with the default sidebars, on the web above the member drawer's 1130; in a busy room under 952), the open chat folds the member list away and stands beside the stage as a column, rather than take the stage's place. The list's button shows it again; the chat then steps aside for the stage, and the Chat button folds the list again. Neither is remembered: closing the chat brings the list back, and the user's own choice of the list stays as it was (web `memberPanelState.ts` `chatRoom`/`keptOverChat`; native `layout.rs` `set_members_chat_room`, `toggle_members`).

- Column: `<aside class="voice-chat-column is-column" aria-label="Chat in {channel}">`, border-left 1px `--lr-border`, bg `--lr-bg`. Open state and width are kept per device (web `localStorage` `gelabber.voiceChat.open` = `"1"`, `gelabber.voiceChat.width`; native `sidebars.chat_open` and `sidebars.chat` in `native-state.json`) and hold for every voice channel.
- Panel: open per voice channel and only until the page is left; never stored, so a narrow window opens a voice channel on its stage.
- Kino hides the chat in both modes; leaving Kino shows it again. Opening the chat in Kino (the preview's click, C) leaves Kino onto the chat (web `useVoiceChatKinoLeave`; native `voice::chat::set_shown` ends Kino and asks for the chat, which then opens as the page lays it out without Kino).
- Back button (web): while the chat covers the stage it holds a history entry of its own (`{ ...history.state, voiceChat: true }`, as the image lightbox), so the browser's or a phone's back closes it; closed by its button, it takes the entry back.
- Edge (column only, not on touch, and only while the window leaves the chat at least 16 to grow, `chatEdgeMoves` / `layout::chat_edge_moves`; GEL-512): the sidebars' edge (`.sidebar-edge.is-chat`, ui-tokens-shell) on the chat's left border, `role="separator"` named "Breite des Chats" / "Chat width", value = width, min 272, max as above. Drag sets the width, a drag more than 60 under the minimum closes the chat, double-click goes back to the default. Keys on the focused edge: Left +16, Right -16, Home 272, End max, Enter closes the chat and moves the focus to the Chat button.

**Chat button** (stage header, before the members button; `.lr-header-icon.voice-chat-toggle`, 32x32, `ChatLinesIcon` 18: the speech bubble with two lines of text, `M8 9h8M8 13h5`, apart from the plain bubble of the home button and "Übersicht"; GEL-512): named "Chat", `aria-pressed`, `aria-keyshortcuts="C"`, tooltip "Chat öffnen (C)" / "Chat schließen (C)" ("Open chat (C)" / "Close chat (C)"); lit (`.is-on`) while the chat shows. While the chat is closed it carries the channel's unread badge (ui-chat's `UnreadBadge`): the count pill of unread mentions at top -4 / right -4 with a 2px ring in `--lr-bg`, else the 8px accent dot at top 2 / right 2; the badge's text is the button's description in both clients ("1 ungelesene Benachrichtigung", "Ungelesene Nachrichten"). Between 801 and 1130 px wide (where the members button shows its label) the web button also shows "Chat" beside its icon (`.voice-chat-toggle-label`; GEL-512). In column mode this button closes the chat besides the edge; the chat's header has no close button there.

**Keys.** C (no modifier, not in a text field, no dialog open, not the push-to-talk key, not in full screen) shows or hides the chat on a voice channel's page, in Kino too; the shortcut sheet lists it in "Im Sprachkanal" after K: "Chat öffnen oder schließen" / "Open or close the chat". Esc in the chat's empty composer (no text, no file; a reply or a file note takes Esc first) goes back to the stage: covering it, the chat closes and the focus goes to the Chat button; beside it, the focus goes to the Chat button and the chat stays.

**Unread row.** A click on a voice channel's row while its chat has something unread opens the page with the chat, as a toast of that chat does; a read row opens the stage. A double click still joins.

**Chat header** (ui-chat §3.1 with these changes): in the column, title `ChatLinesIcon` 18 muted + "Chat" (15px/650) instead of `#name`, no Live pill, no member toggle. In the panel, title `SpeakerIcon` 18 muted + the channel's name (15px/650, ellipsis) + "Chat" (13px/500, `--lr-muted`, gap 8), one heading named "{name} Chat" (`.voice-chat-title.is-named`). Column: gap 6, padding-left 16, and the search is the phone's: a 34px button that opens over the title while focused or filled (no `kbd`); message rows and the history start have 16px inline padding and the composer `0 12 12` (field 12 from the sides and the bottom), in both clients (native `row::PAD_X_COLUMN`, `ComposerInput::bottom`; GEL-512); in the stage's place the conversation keeps its own insets (ui-chat). Web, 801 to 1130 px wide, where the members drawer's button sits fixed over the column's header end (padding-right 156): a column under 320 wide (`data-narrow`) keeps the word "Chat", its 34px search button and the bell, and the members button drops its word "Mitglieder" (icon and count stay, as on a phone) so the header's right padding is 84 (GEL-512). Panel: a close button "Chat schließen" (`CloseIcon` 18), then the member list's button at the header's end (the stage's member button goes with the stage); where the name and "Chat" do not fit beside the 200px field the search is the column's 34px button too (the web's header below 800px window width; the native panel beside the member list at 1000px). Web, 640 wide or less (a phone): the close button is an arrow back before the name (`.voice-chat-back`, `ChevronIcon` 18 turned 90°, same name and tooltip), the header's first button, so no other button sits on both its sides; the bell is left out there, as the voice row's menu has "Chat-Benachrichtigungen" (design review F19, GEL-512). Web: opening the panel moves the focus to that button (the arrow on a phone) and closing it back to the Chat button; native: the composer takes the focus as in every conversation, closing hands it to the Chat button.

**History start and composer.** `SpeakerIcon` 20 + channel name, "Anfang des Chats dieses Sprachkanals." / "Start of this voice channel’s chat."; composer placeholder "Nachricht" / "Message" (the column is narrow; GEL-512), the field's accessible name "Nachricht an {name}" without `#`. The desktop hint is cut with `…` where the field ends.

**Preview of a new message** (chat closed, the voice channel's page on screen): instead of a toast the message shows over the stage's top right corner, under the Chat button it opens (`.voice-chat-preview`: top header 52 + 12, right 12, width min(100% - 24, 320); in Kino top 68, right 16, under the picture's buttons; design review F17, GEL-512). Where the window's message toasts (right 16, 352 wide) reach over that corner, the card starts 12 under their stack (web `useBelowToasts` sets `--voice-chat-preview-push` from the stack's box; native `message_toasts::bottom`). It is drawn as a message toast without its place line (avatar 32, author 600, " hat dich erwähnt" for a mention, preview text), and under the text, 4 below it and in line with it, a ghost button sm (32 high) "Vorschau ausschalten" / "Turn off preview": it closes the card and turns the switch below off (Einstellungen › Benachrichtigungen turns it on again). It is a toast of the toasts' store with the toasts' countdown (web `messages/toasts.ts` `stage`, native `message_toasts::Countdown`): 6 s (`TOAST_HOLD_MS`), held while the pointer or the focus is on it, at least 1.5 s left once let go; a message within 1.6 s (`TOAST_STACK_MS`) counts on the same card as "{author} · {n} neu" ("{author} · {n} new"), a later one replaces it and counts anew. On the web it slides away as a toast does. Its `aria-live` region stays on the page while the stage shows, before any message, so the first one is announced (GEL-512); natively a status node with `live` polite stands for it over the stage's top right corner while the closed chat can show a preview, empty before any message, and says the card on screen ("{author}: {preview}", "{author} hat dich erwähnt: {preview}"; `chat::announce_preview`, GEL-512). Click opens the chat; the close button ("Vorschau schließen") dismisses it. Accessible name "Chat öffnen: {author}: {preview}" / "Chat öffnen: {author} hat dich erwähnt: {preview}". It follows the channel's notification level and mute and Do not disturb like a toast, and has its own switch under Einstellungen › Benachrichtigungen ("Chat-Vorschau im Sprachkanal" with the hint "Zeigt neue Nachrichten kurz auf der Seite des Sprachkanals, solange sein Chat geschlossen ist.", on by default; GEL-512; web `voiceChatPreview` in the voice settings, native `voiceChatPreview` in the preferences). The toasts' switch does not turn it off, nor the other way round.

**Which conversation is in front.** On a voice channel's page with the chat closed none is: its messages are announced (preview, system notification, sound) and stay unread. With the chat open it is the voice channel: its messages are read as they arrive and announced nowhere. A toast or a system notification of a voice chat's message, on another page, says "Chat in {voice}" where a text channel says `#name`, and opening it opens the page with the chat (native: the notification's path ends in `#chat`).

**In the server's overview** (GEL-512) a voice channel's chat counts as a text channel: an unread one gets a card under "Verpasst" (`SpeakerIcon` 16 and the name without `#` where a text channel shows `HashIcon` and `#name`; the reply field "Antworten in {name}"), and its card's name, "Öffnen" and "{n} weitere" open the page with the chat. "Geteilt" shows the files of voice channel chats too, tagged with the channel's name without `#`; the tags show only where the files shown come from more than one channel. A click opens the page with the chat at the message.

**A Live in the voice channel** (the in-app notice, its system notification and the push) follows that voice channel's notification level and mute, as a message of its chat that names nobody does: the channel's level, else the server's, announced at "all" only; muted while the channel's or the server's mute holds (GEL-512; web `liveNoticeSetting`, native `rules::live_decision`, backend `push/voice.rs`). A call that begins still follows "Push, wenn ein Anruf beginnt" on the server's setting.

**A ring into a voice channel** (v0.25, GEL-202) is a card above the message toasts: the server's name, "{Name} holt dich in {Kanal}", "Später" and "Beitreten". It shows with the message toasts switched off and on "Nicht stören" too, for two minutes, until it is answered on some device, or until the account sits in the channel. "Beitreten" joins as every join does, with its questions. Unless the ring is quiet (`q`), the message sound plays once and out of front a system notification of the kind "Voice" shows; a click on it joins. It goes with the card.

**Unread, level and mute** are the channel's own, as for a text channel: the row in the channel list (§7) and the row menu's notification entries.

---

## 3. VoiceRoom (`voice/VoiceRoom.tsx`, CSS `voice/room.css`)

### 3.1 State model (`VoiceRoom.tsx:106-413`)

| Value | Definition |
|---|---|
| `here` | voice joined AND same server AND same channel (`:116-119`) |
| `occupants` | roster entries for this channel, excluding me unless `here`; if `here` and I'm missing, append me with local flags (`:137-147`) |
| `nameOf(id)` | me: `"{memberName ?? userName ?? 'Du'} (du)"`; others: member name or `"Mitglied"` (`:157-160`) |
| `shares` (Lives) | only while `here`: for every occupant publishing `s` (own: `voice.sharing`): tile `{id:"{uid}-s", kind:"live", label:"{name} — Live"}` (em dash U+2014) (`:169-185`) |
| `cameras` | only while `here`: occupant publishing `v` (own: `voice.camera`): tile `{id:"{uid}-v", kind:"camera", label:name, mirror: self, speaking}` (`:186-196`) |
| share order | sorted by order of `livePeople` keys (who went live first first); unknown at end (`:198-204`) |
| `pictures` | `[...shares, ...cameras]` (channel page only); `staged = pictures.length > 0` (`:252-253`) |
| `view` | `narrow ? "raster" : stageViewFor(choices.view, shares.some(t => t.userId !== me))` → picked view, else `"fokus"` if someone ELSE is live, else `"raster"` (`:317-322`, `stageView.ts:388-393`) |
| `focus` | when `view==="fokus"` or Kino: `focusOf(shares, cameras, pinned, me)` (`:323-326`) |
| `ordered` | `rasterOrder(shares, cameras, pinned)` (`:327`) |
| `strip` | `ordered` minus focus; `stripPeople` = occupants without camera (only when focus) (`:330-331`) |
| free seats | 0 if here/denied/overview; else 3 if nobody inside, else 1 (`:386-391`) |

Stage choices (`voice/stageView.ts`): per call key `"{serverId}/{channelId}"`, `{view: null|"raster"|"fokus", pinned: id|null}`. `chooseView` sets view. `pinPicture(id)` sets pinned AND forces view `"fokus"`; `pinPicture(null)` unpins and keeps view. Choices reset when the call ends or moves (`stageView.ts:395-404`). They survive leaving and reopening the page.

### 3.1a The native stage (GEL-915)

`desktop/` left the web's stage here. For the native app this section holds; the stage bar, Raster, Fokus and Kino, the people row and the page before joining in §2.1 and §3.2 to §3.7 describe the web.

| Part | Native |
|---|---|
| Files | `stage.rs` (who and what stands where, the choices), `scene.rs` (drawing), `place.rs` (a person), `tile.rs` (a picture), `room_view.rs` (Raum), `fullscreen.rs`, `join_bar.rs`, `page.rs` (header and page) |
| Places | one per person in the call, in the call's order: avatar with sound only, the camera's picture at the same place. The place's id is the person's, so it glides (`motion::moved_rect`, `STAGE` 240 ms) when somebody joins, a camera starts or a Live takes the wall |
| Wall | a Live (the first to go live), a chosen camera or the whiteboard, as large as it fits in 16:9; other Lives small at its right edge, the people in a row under it, at least 128 wide, which scrolls with a soft edge |
| Choices | `Choices`: what is on the wall, `Alle gleich groß`, `Raum`. Per call, never stored |
| Press | small picture: onto the wall; picture on the wall: back; double click or F: full screen. F takes the picture under the pointer, else the wall, else the whole stage |
| Header | `Ansicht`, `Chat`, `Mitglieder`; words go before anything overlaps |
| Before joining | the same places, dimmed, and `Beitreten` with microphone, headset and settings at the foot (`join_bar.rs`). Alone in a call the friends who are online stand there dashed with `Holen` |
| Whiteboard | in a call it hangs on that call's stage; without one it has its page |
| Chat | at least 320 wide; folds the member list away where both do not fit; slides in 200 ms while the stage glides along |
| Floating view | snaps to a corner when it is dropped; its free corner is dragged for the size (kept as a width; `small` and `large` of older versions are read). Messages keep clear of it |

The picture's GPU copy is keyed by the person and the kind of picture (`tile::picture_id`), the same on the stage, in full screen and in the floating view, and the size asked of the sender is the one a glide ends at: moving a place neither drops the copy nor asks for sizes in between.

### 3.2 Layout algorithms — transcribe exactly (`voice/stage.ts`)

Constants: `STAGE_GAP = 12` (`:92`), `TILE_ASPECT = {min:1, max:16/9}` (`:49`), `STRIP_HEIGHT = 96`, `STRIP_TILE = 171`, `STRIP_GAP = 10` (`:143-145`), `KINO_THUMB = {picture:160, person:90, height:90, gap:8, right:16, bottom:24}` (`:189-196`), `FRAME_LOADING_MS = 300`, `FRAME_STALLED_MS = 8000`, `CONTROLS_IDLE_MS = 3000`, `LONG_PRESS_MS = 500`, slop 10 (`:282-289`).

```text
arrangeStage(shares, cameras, pinned)            // stage.ts:12-25 (overview only)
  spotlight = first of [...shares, ...cameras] with id==pinned, else shares[0], else null
  filmstrip = shares without spotlight

rasterOrder(shares, cameras, pinned)             // :29-37
  all = shares ++ cameras; if one has id==pinned: [it, ...rest] else all

fitGrid(count, width, height, gap, aspect = {min:1, max:16/9})   // :56-86
  if count < 1 or !(width>0) or !(height>0): return null
  best = null; bestArea = 0
  for columns in 1..=count:
    rows = ceil(count / columns)
    cellW = (width  - gap*(columns-1)) / columns
    cellH = (height - gap*(rows-1))    / rows
    if cellW <= 0 or cellH <= 0: continue
    tileW = min(cellW, cellH * aspect.max)
    tileH = min(cellH, tileW / aspect.min)
    area = tileW * tileH
    if area > bestArea + 0.5:            // ties keep fewer columns
      bestArea = area
      best = {columns, rows, width: floor(tileW), height: floor(tileH)}
  return best

rasterRects(count, width, height)                // :97-119
  fit = fitGrid(count, width, height, 12); if null return []
  span(n, size) = n*size + (n-1)*gap
  top = round((height - span(fit.rows, fit.height)) / 2)
  for index in 0..count:
    row = floor(index / fit.columns); column = index - row*fit.columns
    inRow = min(fit.columns, count - row*fit.columns)
    left = round((width - span(inRow, fit.width)) / 2)   // short last row centred
    rect = {x: left + column*(fit.width+gap), y: top + row*(fit.height+gap), w: fit.width, h: fit.height}

focusOf(shares, cameras, pinned, me)             // :124-140
  pinned in [...shares,...cameras]
  ?? first share with userId != me ?? shares[0]
  ?? first camera with userId != me ?? cameras[0] ?? null

focusRects(stripCount, width, height)            // :150-185
  strip = stripCount > 0 ? 96 + 12 : 0
  fit = fitGrid(1, width, height - strip, 0, {min:16/9, max:16/9}); if null return null
  tile = max(0, min(171, floor((width - 10*(stripCount-1)) / stripCount)))
  row  = stripCount*tile + (stripCount-1)*10
  left = round((width - row) / 2)
  focus = {x: round((width-fit.width)/2), y: round((height - strip - fit.height)/2), w: fit.width, h: fit.height}
  strip[i] = {x: left + i*(tile+10), y: height - 96, w: tile, h: 96}

kinoRects(thumbs: ["picture"|"person"], width, height)   // :201-233
  fit = fitGrid(1, width, height, 0, {16/9,16/9}); if null return null
  widths = thumbs.map(k => k=="picture" ? 160 : 90)
  row = sum(widths) + 8*(len-1)
  scale = row > 0 ? min(1, (width - 2*16) / row) : 1
  x = width - 16 - row*scale            // float accumulator
  thumbH = floor(90*scale)
  focus = {x: round((width-fit.width)/2), y: round((height-fit.height)/2), w: fit.width, h: fit.height}
  for size in widths:
    rect = {x: round(x), y: height - 24 - thumbH, w: floor(size*scale), h: thumbH}
    x += (size + 8) * scale
```

Which algorithm runs (`VoiceRoom.tsx:332-356`): no measured size → nothing placed (items hidden, `room.css:453-455`); Kino → `kinoRects([...strip as "picture", ...stripPeople as "person"])`; else focus → `focusRects(strip.length + stripPeople.length)`; else `rasterRects(ordered.length)`. Placement (`:367-372`): focus tile → `layout.focus`; others → `layout.strip[index in (focus ? strip : ordered)]`; strip people → `layout.strip[strip.length + i]`. Element order in the list is fixed (`pictures` order, then strip people) — rects only move them, never rebuild a video.

The stage size is the `<ul class="voice-stage">` client box in integer CSS px (`useBoxSize`, `:706-730`).

### 3.3 Stage geometry worked out (stage `ul` size, then rects)

Room with stage (`.voice-room[data-stage]`, `room.css:62-69`): flex column, gap 12, padding 16 top/bottom, 24 left/right, `height:100%`, `min-height:360`. Children: stage bar (36 high), stage `ul` (flex 1), optional people row (44 high, only in Raster when someone has no camera).

| Viewport | Stage `ul` without people row | with people row | Kino stage |
|---|---|---|---|
| 1280x800 | 944 x 612 (692-32-36-12) | 944 x 556 (-44-12) | 1280 x 744 |
| 1600x900 | 1264 x 712 | 1264 x 656 | 1600 x 844 |

If the user opens the member panel while staged, subtract 248 from width.

Results (computed with the real `stage.ts`):

| Case | 1280x800 | 1600x900 |
|---|---|---|
| Raster 1, no people row | 944x612 @(0,0) | 1264x712 @(0,0) |
| Raster 1, people row | 944x556 @(0,0) | 1166x656 @(49,0) |
| Raster 2 | 2x1, 466x466 @y 73 (45 w/ people) | 2x1, 626x626 @y 43 (15) |
| Raster 3 | 2x2, 466x300; 3rd at (239,312) (272 high w/ people) | 2x2, 622x350 @(4,0),(638,0),(321,362); w/ people 572x322 |
| Raster 4 | 2x2, 466x300 | 2x2, 622x350 |
| Raster 5/6 | 3x2, 306x300 @x 1,319,637; row 2 of 5 at x 160,478 | 3x2, 413x350 @x 1,426,851 |
| Fokus, strip 0 | focus 944x531 @(0,41) | 1264x711 @(0,1) |
| Fokus, strip 1–5 | focus 896x504 @(24,0); strip tiles 171x96 @y 516, centred (1: x 387; 2: 296,477; 3: 206,387,568) | focus 1073x604 @(96,0); strip @y 616 (1: x 547; 3: 366,547,728) |
| Fokus, strip 6 / 8 | tiles 149x96 / 109x96 from x 0 / 1 | 171 (6, from x 94) / 149x96 (8) |
| Kino, 1 picture thumb | focus 1280x720 @(0,12); thumb 160x90 @(1104,630) | focus 1500x844 @(50,0); thumb @(1424,730) |
| Kino, picture+person | thumbs @(1006,630) 160x90, (1174,630) 90x90 | (1326,730), (1494,730) |

### 3.4 Room header / stage bar

Room order, not here: the summary, then the way in (the note about the other channel's call, "Beitreten" and the audio buttons), then the seats and cards. In a full channel (GEL-158) "Dieser Kanal ist voll." stands in place of "Beitreten" and no free seat shows, unless the person is in it on another device or may moderate members; joining from elsewhere says the same as a toast and leaves a running call alone. The way in comes before the cards so it stays in place however they wrap, beside the chat too (design review F21, GEL-512; native `room_content`). Inside the call, the only place with a stage of pictures, there is no way in to show.

Channel page, not staged (`VoiceRoom.tsx:489-493`): one line `.voice-room-summary` (`room.css:21-26`): margin-top 2, body type 400 14/1.5, muted, wraps anywhere. Text from `roomSummary(others, {here, live})` (`voice/roomSummary.ts:26-38`):

| Condition | Text |
|---|---|
| here, nobody else | `Nur du bist im Kanal.` |
| here, others | `Du bist hier mit {nameList}.` |
| not here, empty | `Niemand im Kanal.` |
| not here | `{nameList} ist da.` / `{nameList} sind da.` + if others live: ` {nameList(live)} ist live.` / `sind live.` |

`nameList` (`roomSummary.ts:2-7`): 1 `"Mia"`, 2 `"Mia und Lena"`, 3 `"Mia, Lena und Kim"`, 4+ `"Mia, Lena und {n-2} weitere"`. Names: member name, fallback `"Jemand"` (`VoiceRoom.tsx:379-384`).

Staged, not Kino: `.voice-stage-bar` (`VoiceRoom.tsx:438-488`, `room.css:70-86, 199-250`): flex row, align center, gap 12, min-height 36.

| Element | Spec |
|---|---|
| Facts `<p>` | flex 1, 400 13px/1.35, muted, single line, ellipsis. Text `stageFacts` (`roomSummary.ts:44-60`): `"{n} im Kanal"`; + ` · {liveSentence}` if anyone live (self as "Du" first: "Du bist live", "Du und Mia seid live", "Mia ist live", "Mia und Lena sind live"); else + ` · 1 Kamera` / ` · {n} Kameras` if cameras, those hidden here (GEL-180) included |
| Call (v0.25, GEL-162) | after the facts: the duration since the channel filled, `0:07`, `12:34`, `1:02:10`, 500 13px muted, tabular digits, read out as "Anrufdauer 12:34"; then `PencilIcon 15`, "Kanalstatus festlegen", which opens the dialog of §7's channel status. Shown without pictures too. Both make room before the facts and the name do |
| View switch (ChipGroup radiogroup "Ansicht", hidden ≤640 window; in a header 640 wide or less, as beside the chat, the view menu below takes the place of the switch and the Kino button) | container: inline flex, nowrap, gap 2, padding 3, border 1 `--lr-border`, radius 7, bg panel → outer 36 high. Chip: height 28, padding 0 10, no border, radius 5, gap 6, 500 13px, muted; icon 15px. Options: `GridIcon` "Raster", `FocusIcon` "Fokus"; without pictures `GridIcon` "Raster", `RoomIcon` "Raum" (§3.5, GEL-205). Hover (unchecked): text colour + bg `--lr-hover` (from `ui.css:487`). Checked: bg surface, inset 1px `--lr-border` shadow, text colour, weight 500. Focus: 2px focus outline offset 2. Arrow keys move+select. Click → `chooseView` |
| Kino button (only `canKino` = staged && width >800) | inline flex, gap 6, height 34, padding 0 12, border 1 `--lr-border`, radius 7, transparent, text colour, 500 13px, `TheaterIcon` 15 + "Kino"; hover bg `--lr-hover` (120ms); tooltip `Kino (K)`. In a header 640 wide or less it gives way to the view menu below; web: the facts move under the header into `.voice-room-summary` as on a phone (`VoiceRoom.tsx` `COMPACT_HEADER`, measured, not the window; design review F16) |
| View menu (a header 640 wide or less in a window wider than 640, as beside the chat, and without pictures on a phone too; GEL-512; web `StageViewMenu.tsx`, native `chips::view_menu_button` and `view_menu`) | one button with the Kino button's look (34 high, padding 0 12, border 1 `--lr-border`, radius 7, gap 6): the current view's icon 15 and name ("Raster" / "Fokus", 500 13px text colour), then `ChevronIcon` 12 muted; accessible name "Ansicht: {view}" / "View: {view}", tooltip "Ansicht", `aria-haspopup="menu"` and `aria-expanded` (native: AccessKit `has_popup` Menu and `expanded`). It opens a menu (popover bottom-end, 272 wide, entries as `.voice-menu-item`): `GridIcon` 17 "Raster" and `FocusIcon` 17 "Fokus" as radio entries, the chosen one with `CheckIcon` 17 at the end; where Kino is offered (`canKino`), `TheaterIcon` 17 "Kino" with the key `K` at the end; then the entries of the stage options below. A choice or Esc closes the menu and gives the focus back to its button; "Kino" enters Kino as its button does, and leaving Kino gives the focus back to the menu's button. Keys ↑ ↓ Home End (from outside the entries ↓ the first, ↑ the last). K starts Kino and closes the menu on the web; natively the open menu has the focus and keeps K, as any focused control does. A menu the header stops drawing (Kino, the chat closed, a wider window) is closed and does not open again by itself |
| Stage options (GEL-180; the same component; with pictures, and while the own picture is hidden) | beside the view switch and Kino a button with `MoreIcon` 16 (34 high, padding 0 8), "Bühne anpassen" / "Adjust the stage", right of Kino; in a narrow header the view menu holds its entries, on a phone the button stands alone before the members. Entries: `ExpandIcon` 17 "Bühne im Vollbild" (§4.5; with pictures, and where the browser gives an element the full screen, so not on an iPhone); under a rule (1px `--lr-border`, 4 above and below) the switches (`menuitemcheckbox`, label in line with the others', track 32x18 at the end) "Eigenes Bild ausblenden" and "Nur Personen mit Bild". A switch keeps the menu open. Both are off by default and kept on the device with the media settings (`hideOwnPicture`, `onlyWithPicture`; native `prefs.rs`, same names) |
| "Leute holen" (v0.25, GEL-202; web `RingDialog.tsx`, native `voice/ring.rs`; in the call, not in a preview) | left of the view switch, with the Kino button's look and `UsersIcon` 15; in a header 640 wide or less an icon button 32 with the icon 18. Opens the dialog "Leute holen": the shell's picker over whoever may still join, by name; whoever was rung is disabled with "Angefragt" at the row's end for two minutes. Footer, with `create_invites`: ghost button `LinkIcon` "Per Link einladen", which opens the invite dialog. |

What the stage leaves out (GEL-180; web `VoiceRoom.tsx`, `stage.ts` `stagePeople`; native `session::Room`, `chips::LeftOut`):

- A camera hidden in the participant menu (§3.8) has no tile; its owner counts as a person without a camera, with the note "Kamera ausgeblendet".
- "Eigenes Bild ausblenden" leaves out the own camera's tile, and the own chip with it. The own Live stays. The call bar's camera button stays on.
- "Nur Personen mit Bild" leaves out the people without a camera's tile, but for those whose Live is on the stage. Without any picture the people's stage shows everyone.
- `.voice-stage-left-out`, one line under the stage and the people row (gap 12, meta, muted): with the own picture hidden the mark `CameraIcon 14` + "Kamera an" (600, accent-text on selected, padding 2 8, radius full, tooltip "Deine Kamera sendet. Nur du siehst dein Bild hier nicht."), then "{n} Personen ohne Bild ausgeblendet". In Kino it lies over the picture: bottom 24 left 16, padding 6 10, radius 7, bg `rgba(10,12,13,.72)`, white.

Overview variant (`overview=true`, community overview page): heading row `SpeakerIcon 18` + `<h2>` 600 16/1.3 + optional pill "Verbunden" (22 high, padding 0 8, radius full, bg online@14%, online-text, 500 12px, 6px dot before) + optional badge "Live" (radius 3, bg `--lr-live`, ink `--lr-on-live`, padding 2 6, 600 11px) (`VoiceRoom.tsx:428-436`, `room.css:27-33`, `pages/overview.css:78-117`). Overview tiles: spotlight max-height min(50vh,520), filmstrip 192 wide, wrap gap 8, max-width 1100 (`room.css:36-56`). Detailed overview layout belongs to the overview spec.

### 3.5 Stage items

#### Live tile (screen share) — `<li class="voice-stage-item [is-focus|is-strip]">` + `VoiceTile screen live` (`VoiceRoom.tsx:506-527`)
Absolute at rect, border 0 (`room.css:95-107`). The `VoiceTile` figure fills it (height 100%). Video drawn `object-fit: contain` (screen) — letterbox on `#0b0d0e`. Details in §4.

#### Camera tile — `Participant tile camera=…` (`VoiceRoom.tsx:529-539`, `Participant.tsx`)
`<li class="voice-room-participant has-video voice-stage-item ...">`: radius 10 (7 in strip, 0 as Kino focus), overflow hidden, bg `#0b0d0e`, no border, no box-shadow (speaking shown by the tile ring, `room.css:667-682`). Contains a `VoiceTile` (caption off, `mirror` for own camera, `speaking`), then the name pill, then "…".

Name pill on a picture (both the Live caption and the camera's text; `room.css:110-140`):

| Property | Normal / Fokus focus | In Fokus/Kino strip (`room.css:382-405`) |
|---|---|---|
| Position | left 10, bottom 10 | left 6, bottom 6 |
| Size | height 28, padding 0 10, max-width 100%-20 (camera: 100%-58) | auto height, padding 1 6, max-width 100%-12 |
| Look | radius 5, bg `rgba(10,12,13,.62)`, white, 600 13px/1.35, nowrap, name ellipsis | radius 3, 600 11px/1.3 (no uppercase) |
| Content | Live: `"{name} — Live"`. Camera: [marks][name][" (du)" weight 400 opacity .75] | same |
| Gap | 6 | 4 |

Marks inside the pill (`room.css:145-173`): only shown if one of: local-volume chip, locally-muted icon, mic-off icon, headset-off icon. On pictures the green speaker icon is hidden; mic-off/headset-off icons are 14px coloured `#f39b98`. Volume chip: padding 1 6, radius full, bg selected, accent-text, 600 12px tabular, text `"{pct} %"` when local volume ≠100 % and not locally muted (`Participant.tsx:279-288`). Locally muted: `SpeakerOffIcon 16` (`components/UserVolumeControl.tsx:98-105`).

"…" on a camera tile (only others with a member record, `Participant.tsx:94, 207-231`): IconButton xs 28x28, radius 5, bg `rgba(10,12,13,.62)`, white, `MoreIcon 16`, right 10 bottom 10 (strip: right 4 bottom 4), opacity 0 → 1 on li hover / focus-within / menu open (120ms). Opens the participant menu (§3.8). Right click / 500 ms touch long press also open it.

Live badge on a Live tile: see §4.2; strip variant top 6 left 6.

#### Raum (v0.25, GEL-205; web `RoomView.tsx`, `stage.ts` `roomRects`; native `voice/room_view.rs`, `stage::room_rects`)
In the call, without pictures, the people may sit on seats around a table in place of the people's tiles. "Raum" is never picked by itself, holds for the call and comes back when the last picture ends. It is offered while everyone in the channel has a seat (protocol-gateway §5.2.4): not with more than 24 people.

| Part | Spec |
|---|---|
| Seats | numbered clockwise from the top centre, DOM and Tab order the same: seats 1–12 on a 7-column grid, 5 over the table, 1 right, 5 under, 1 left; the second row, 13–24, at the half columns, 6 over and 6 under. It shows with more than 12 people or while someone sits in it. Cell 84 to 148 either way, gap 8; a row's ends come forward by 16 % of the height |
| 696x648, 12 seats | cell 92x148; seat 1 at (302,94), 3 at (502,118), 4 at (602,250), 7 at (302,406), 10 at (2,250); table 446x100 at (125,274) |
| Table | bg `--lr-surface`, border 1 `--lr-border`, radius full; hidden from screen readers |
| Person | the small tile of the people's stage without its card: avatar 42 % of the height (36 to 64) on a cushion 7 wider (`--lr-selected`), name 600 13px 12 under it; ring, marks, state and "…" as there |
| Free seat | button over the whole cell, "Platz 4 nehmen" / "Take seat 4"; a dashed circle of 75 % of the avatar (1.5px `--lr-border-strong`), hover border `--lr-accent`, bg `--lr-selected` |
| Move | the seat changes when the server says so. The person glides there in 240 ms, ease-out, unless "Bewegung reduzieren" is on. The keyboard's focus goes to the own seat |
| Too small for the cells | a list in seat order, max 480 wide, rows 48 high, gap 4: avatar 36, name, state, marks and "…"; a free seat with its words |

The list "Plätze im Raum" / "Seats in the room" holds the seats.

#### Strip person (no camera) in Fokus/Kino (`VoiceRoom.tsx:542-550`, `room.css:406-440`)
Absolute at its strip rect (Fokus 171x96 or narrower; Kino 90x90): card bg surface, border 0 (`.voice-stage > .voice-stage-item {border:0}`), radius 7, flex column centred, gap 6, padding 8. Avatar 40px (initials 15px, 600); connection dot hidden; name 600 12px/1.4, self suffix `" (du)"` at weight 400 opacity .75 (`room.css:141-144` matches everything inside `.voice-stage`); status hidden; marks top 6 left 6: green speaker icon and empty slots hidden, mic-off/headset-off icons coloured `#f39b98` (the rule `room.css:172-174` `.voice-stage .voice-room-participant-marks .voice-state-icons svg` matches strip persons too — NOT muted colour), volume chip / locally-muted icon as usual; "…" top 4 right 4. Speaking in Fokus: avatar ring+glow AND the card's `box-shadow: 0 0 0 1px speaking` (`room.css:623-626`; only `.has-video` removes it) — a 1 px green outline outside the card (border-colour change is invisible since border is 0). Kino: bg panel@92%, border-colour transparent, shadow `0 6px 18px rgba(0,0,0,.45)` which overrides the 1 px speaking ring (higher specificity, `room.css:296-300`), fades with idle (§3.7).

Fokus strip interactions: `.is-selectable` tiles get `cursor:pointer`, hover `filter: brightness(1.08)` (`room.css:379-381`); click on picture (not on a button) → `pinPicture(id)` → becomes focus (`VoiceRoom.tsx:376-377`).

#### People row (Raster, ≥641 px) — `<ul class="voice-room-participants voice-stage-people" aria-label="Ohne Kamera">` (`VoiceRoom.tsx:620-631`, `room.css:456-530`)
Shown when no focus and at least one occupant has no camera. Flex wrap, gap 8. Chip:

| Part | Spec |
|---|---|
| Chip | flex row, align center, gap 10, height 44, padding 0 14 0 5, radius 999, border 1 `--lr-border`, bg surface; speaking: border speaking + 1px ring |
| Avatar | 32px circle, initials 13px 600 on tint (or panel), image cover; ring when speaking |
| Name | 600 13px/1.35 single line (`strong > button`), `" (du)"` suffix for self in the SAME style (600, opacity 1): `.voice-room-self` is only restyled inside `.voice-stage` (`room.css:141`), and the people row is outside it; status line hidden (sr-only), but shown under the name (meta, muted) where the person's camera is hidden here: "Im Raum · Kamera ausgeblendet" (GEL-180) |
| Marks | inline, only volume chip / local mute / mic-off / headset-off (muted colour, 14px) |
| "…" | 28x28 xs IconButton, collapsed to width 0 (margin-left -10, margin-right -8, overflow hidden) and expands to 28 (margin-left 0) on chip hover/focus-within/menu open; 120ms width+margin transition |

### 3.6 Not-staged room content (channel page)

Room padding 20 / 28 / 28 / 28 (`room.css:4-12`).

People grid `<ul class="voice-room-participants" aria-label="Teilnehmer im Sprachkanal">` (`room.css:532-540`): grid `repeat(auto-fill, minmax(min(100%,200px), 1fr))`, gap 12, max-width 1100, margin-top 16. Column math: `cols = floor((W+12)/212)`, tile width `(W-12*(cols-1))/cols`, height = width*10/16.

| Viewport | Inner width W | Columns | Card |
|---|---|---|---|
| 1280x800 (member panel visible) | 688 | 3 | 221.33 x 138.33 |
| 1280x800 (panel hidden) | 936 | 4 | 225 x 140.6 |
| 1600x900 (panel visible) | 1008 | 4 | 243 x 151.9 |
| 1600x900 (panel hidden) | 1256 → capped 1100 | 5 | 210.4 x 131.5 |

Person card (`Participant.tsx`, `room.css:541-664`):

| Part | Spec |
|---|---|
| Card | flex column, centre/centre, gap 2, aspect 16:10, padding 14 12 12, border 1 `--lr-border`, radius 10, bg surface; border-colour/box-shadow transition .15s ease-out |
| Avatar button | 64px circle (initials 20px 600, bg tint else panel, text colour); hover `brightness(1.1)`, pointer; click → profile dialog (disabled when no member) |
| Connection dot | 15x15 circle, bottom 2% right 2% of the avatar, 2px border surface, fill online |
| Text block | margin-top 6, column, centred; name 600 13px/1.35 (button, wraps anywhere; hover `brightness(1.1)`, pointer, disabled without member — `room.css:584-590`) + `" (du)"` in the same 600 style; status line 400 12px/1.4 muted: `Taub` / `Stumm` / `Spricht` / `Im Raum` + optional ` · Live` / ` · Kamera an` + optional ` · Kamera ausgeblendet`; speaking → online-text |
| Marks | absolute top 8 left 8, gap 4, muted: volume chip, locally muted icon, `VoiceStateIcons` (slot 1: `MicOffIcon 14` if muted/deafened else `SpeakerIcon 14` in `--lr-online`; slot 2: `HeadsetOffIcon 14` if deafened; slots 14x14, gap 2) (`components/VoiceStateIcons.tsx`) |
| "…" | xs 28x28 ghost IconButton, top 6 right 6, opacity 0 → 1 on hover/focus/open; muted, hover bg hover + text |

Free seat (`VoiceRoom.tsx:648-653`, `room.css:730-737`): same box as a card but no border/background; circle 64px with `1.5px dashed --lr-border-strong`, margin-bottom 6; text `Beitreten` 400 12px subtle. A way in for the pointer (GEL-167): a click anywhere on the seat joins as `Beitreten` in the actions row does (the label is a button stretched over the seat; native: the seat senses the click); under the pointer the text is `--lr-text`, the circle's dashes `--lr-accent`, cursor pointer. Out of the accessibility tree and the Tab order: the keyboard and screen readers keep the one `Beitreten` button.

Switch note (`VoiceRoom.tsx:656-660`): when in another call: `Du verlässt dabei {voice.channelName ?? "deinen Sprachkanal"}.` 400 12px muted, margin-top 16.

Actions row (`VoiceRoom.tsx:661-686`, `room.css:738-751`): flex wrap, gap 8, margin-top 20; only when not here.

| Control | Spec |
|---|---|
| Join | Button primary lg: min-height 44, padding 0 20, radius 5, bg accent, ink `#111111`, 600 14px, gap 8, `SpeakerIcon 20`, min-width 180; text `Beitreten` or (in another call) `Hierher wechseln`; hover `brightness(1.07)`, active scale .97 (`components/ui/ui.css:12-56`) |
| Denied (no `join_voice`) | `Keine Berechtigung für Sprachkanäle.` 400 13px muted instead of the button |
| Mic test | IconButton secondary md: 36x36, radius 5, border 1 border-strong, bg surface, text colour, `MicIcon 18`, tooltip `Mikrofon testen`; hover bg hover → opens MicrophoneTest modal |
| Quick settings | `QuickCallSettingsButton variant=secondary` (same 36x36 secondary look, `GearIcon 17`, label `Anrufeinstellungen`) → popover §6.2 |

Join behaviour (`session.ts:1206-1279`): state flips to joined immediately (connection "connecting"), sends `{op:"sig",t:"j",s,c}` (+ `t:"m"`/`"d"` with `on:true` if carried over), then media starts in background. Switching calls sends `t:"l"` for the old one.

### 3.7 Kino (`VoiceRoom.tsx:260-316, 553-576`; `room.css:251-373`)

| Aspect | Spec |
|---|---|
| Enter | button, or key `K` (no Ctrl/Alt/Meta/Shift, not repeat, not the PTT key, not while typing in a text field or with a modal open) (`stage.ts:239-266`) |
| Leave | `Esc`, `K` again, or the exit chip |
| Availability | only staged and window >800 wide; leaves automatically otherwise |
| Shell | hides rail+sidebar (`.workspace-navigation`), channel header, member drawer and its trigger; call bar from x=0 |
| Room | padding 0, bg `#0b0d0e`, position relative; cursor hidden while not awake |
| Focus tile | radius 0; its own caption, Live badge, name pill and "…" hidden; actions top 12 right 16, buttons 34x34, radius 7, bg `rgba(10,12,13,.72)` — constant: the Kino rule (`room.css:283-289`) has the same specificity as the stage hover/pressed rule (`room.css:187-190`) and comes later, so hover and pressed do NOT darken to .82 (pressed icon still accent); no "Anheften" on the focus; while awake the actions are opacity 1 even without hover (`room.css:290-292`) |
| Thumbs | strip items z-index 1, shadow `0 6px 18px rgba(0,0,0,.45)`, opacity transition 180ms |
| Idle | `awake` true for 3000 ms after pointer move/down, key, focus (`useWake.ts`); when not awake: thumbs not hovered/focused → opacity 0 & no pointer events; focus actions (unless focused) opacity 0 |
| Kino bar | absolute top 24 left 16, z 3, flex gap 10, max-width 100%-160 |
| Exit chip | inline flex, gap 8, height 34, padding 0 12, radius 7, bg `rgba(10,12,13,.72)` (hover .88), white 500 13px: `TheaterExitIcon 15` + `Kino verlassen` + `<kbd>Esc</kbd>` (padding 1 5, border 1 `rgba(255,255,255,.25)`, radius 3, colour `#c9cdd0`, 400 11px/1.4) |
| Label chip | same chip box, weight 600, ellipsis: optional mini badge `Live` (padding 1 5, radius 3, `--lr-live`, ink `--lr-on-live`, 600 10px/1.3) + `<strong>{nameOf(focus.userId)}</strong>` (no own font rule, so Tailwind preflight `font-weight: bolder` turns the inherited 600 into **900**) + `· {channelName}` (`#c9cdd0`, 400). Kino exit chip text and label chip text are 13px/1.35 (`--lr-type-ui`). `nameOf` for self is `"{name} (du)"` |
| Focus moves | after entering by button, focus goes to the exit chip; after leaving, back to the Kino button (in a header 640 wide or less the view menu's button; natively where Kino's way out or nothing had it) |

### 3.8 Participant menu (`Participant.tsx:236-276`, `room.css:712-728`)
Popover (role dialog) anchored bottom-end of "…", 6 px gap, kept 8 px inside the window (`components/ui/popoverPosition.ts:9-10`): width 288, padding 12, radius 10, border 1 border, bg elevated, shadow-1; opens scale .96→1 + opacity over 180ms.
Content: name 600 13px, margin-bottom 10 → `UserVolumeControl` → ghost sm buttons `Kamera ausblenden` / `Kamera einblenden` (GEL-180) and `Profil ansehen` (full width +24, margin 8 -12 0, left aligned).

A hidden camera (GEL-180) is kept with the person's volume, per account on the device (`cameraHidden: true`, absent otherwise; web `userVolume.ts`, native `volume.rs`), and holds in every server; nobody is told. The media service stops sending that camera (§11); the Live and the voice go on.

`UserVolumeControl` (`components/UserVolumeControl.tsx:28-90`, `index.css:2173-2217`): grid gap 10; row `Lautstärke` / `{pct} %` (14px, value muted tabular); range slider 0–200 positions (§6.4 mapping); row: checkbox `Lokal stummschalten` + text button `Zurücksetzen` (accent-text 13px; disabled muted when 100 %, not muted and the camera shown; it shows a hidden camera again); hint `Nur für dich hörbar. Live-Ton bleibt unverändert.` 12px muted.

---

## 4. VoiceTile (`voice/VoiceTile.tsx`, `voice/viewer.css`)

### 4.1 Box
`<figure class="voice-video-tile">` (`viewer.css:3-14`): relative, overflow hidden, width 100%, aspect 16:9 (on the stage: fills the item), radius 10, bg `#0b0d0e`, colour white, `isolation`. `is-selectable` → pointer cursor. Video fit: `contain` if screen OR spotlight/focus OR fullscreen; else `cover` (`VoiceTile.tsx:391`). Own camera mirrored horizontally (`-scale-x-100`).

Native path (desktop app): frames come from `media_view_*` (§12); a tile draws them where the browser has `<video>`; until the first frame is painted the surface is transparent (`opacity-0`).

### 4.2 Overlays (z-order bottom→top)

| Overlay | Condition | Spec |
|---|---|---|
| Blocked overlay | browser refused autoplay | full cover, bg `rgba(0,0,0,.65)`, column centred, gap 8, padding 12, 500 13px: `Die Videowiedergabe ist blockiert.` + primary sm button `Wiedergabe starten` (`VoiceTile.tsx:502-509`, `viewer.css:44-62`) |
| Watch overlay | Live with source-watch support and not watching | centred button `Zuschauen`: padding 9 14, radius 5, bg accent, ink, 600 13px (`viewer.css:331-347`) |
| Own-Live sound tag | own Live | `.voice-video-sound` beside the Live badge in `.voice-video-tags` (top 8 left 8, flex gap 4, z 1): inline-flex gap 4, padding 2 6, radius 3, bg `--lr-bg` 82%, colour `--lr-text`, caps 11px, nowrap. `SpeakerIcon 12` + `Mit Ton` while sharing; else `SpeakerOffIcon 12` in `--lr-warning` + `Ohne Ton` (`.voice-video-sound--off`). The full sentence is its tooltip and screen-reader text (role status). Hidden in the strip and on Kino's focus, like the Live badge (`room.css`). Sentences (`VoiceRoom.tsx:213-231`): desktop `Live-Ton nicht aufgenommen · Video läuft weiter` / browser `Kein Live-Ton freigegeben · Video läuft weiter` (unavailable); `Live-Ton beendet · Video läuft weiter` (ended); `Kein Ton von „{app}“` (silent); `Ton wird mitgesendet` (sharing) |
| Own-Live preview tag (GEL-222) | own Live, `Vorschaubild zeigen` on | beside the sound tag, in its look: `EyeIcon 12` + `Vorschau sichtbar für Mitglieder`, ellipsis where there is no room; also its tooltip. In the strip only the icon. Not in the desktop's floating view |
| Placeholder | no picture yet | column centred, gap 8, padding 12, 500 13px, `rgba(255,255,255,.72)`. idle (stream null): the label; after 300 ms: spinner (16px ring, 2px `rgba(255,255,255,.25)`, top `#fff`, 0.9s linear) + `Video wird geladen …`; after 8 s: `Kein Bild empfangen` + sm button `Neu laden` (re-watch or reattach). Native window: `Läuft im eigenen Fenster.` (12px) + sm `Fenster schließen`; the web's own window (GEL-238): `In eigenem Fenster` + sm `Zurückholen` |
| Caption (non-stage) | `caption && !immersive` | bottom strip, padding 4 8, bg `rgba(0,0,0,.5)`, 400 12px/1.4, ellipsis. On the stage it becomes the pill of §3.5 |
| Stutter hint | a Live with a known cause | bottom centre, above the name pill, the buttons and Kino's strip; see below |
| Live badge | `live` | in `.voice-video-tags` (top 8 left 8), padding 2 6, radius 3, bg `--lr-live`, ink `--lr-on-live`, 600 11px/1.3, text `Live` |
| Low quality | – | not in the native app: it draws every picture through its wgpu pipeline, which it builds before the first frame (GEL-451) |
| Speaking ring | §1.5 | |
| Scrim (non-stage) | hover | top 56px gradient `rgba(0,0,0,.55)`→transparent; hidden on the stage (`room.css:196-198`) |
| Actions | hover / focus-within / awake | §4.3 |

Stutter hint (GEL-226; `PictureHint.tsx`, `liveCauses.ts`; native `picture_hint.rs`, `live_causes.rs`): says on a Live why it stutters, with the step that helps. Never on cameras. One at a time, the first that applies:

| Cause | Text | Buttons |
|---|---|---|
| own Live: the hardware encoder failed | `Die Videokodierung deiner Hardware ist ausgefallen` | `Video nur in Software kodieren` (the setting of §6.5) |
| own Live: the encoder reports `cpu` | `Dein Gerät kommt nicht mit` | `Qualität senken`, `Flüssig statt scharf` |
| own Live: the encoder reports `bandwidth`, and the picture is under 80 % of the captured pixels or 75 % of the frame rate it could have | `Deine Leitung bremst das Live` | the same |
| watched Live: the picture froze and at least 2 % of its packets were lost here | `Deine Verbindung bremst das Bild` | `Bildqualität: Flüssig` |
| watched Live: its owner sent `q` with `cpu` | `Das Gerät von {name} kommt nicht mit` | – |
| watched Live: its owner sent `q` with `bw` | `Die Leitung von {name} bremst das Live` | – |

- Hold: a cause shows after 10 s without a break and goes 10 s after it ended. A freeze or a loss counts for 4 s, as they come in bursts. The owner's `q` has both behind it already.
- `Qualität senken` opens the choice of §4.3 and changes nothing itself. A button whose setting is on already is missing. Nothing changes without a click.
- `Schließen` hides that cause until the Live ends. The encoder's hint comes once per Live.
- Limits the user set are no news: with an upload limit or the economy mode there is no upload hint and no `q`.
- The encoder: web compares with the hardware encoder this Live had before; native also sees one that never started although the device has it. In the web the call bar's warning that the Live carries the call goes before every hint on the own Live.
- Size, by the picture's width: from 280 px words and buttons, from 200 px words, below that the sign alone with the words for screen readers. Screen readers hear a hint once, as it appears.
- Places: the stage, the rows of small pictures, full screen and the floating view. While a Live runs in its own window, the hint stays on its tile.

### 4.3 Hover actions (`VoiceTile.tsx:614-658`)
Container: absolute top 6 right 6, gap 2 (stage: top 10 right 10, gap 6; strip: top 4 right 4, gap 2), opacity 0 → 1 on tile hover/focus-within/awake, 120ms `--lr-ease`. Buttons: IconButton sm 32x32, radius 5 (stage), icon 16, white; non-stage hover/pressed bg `rgba(255,255,255,.18)`; stage bg `rgba(10,12,13,.62)`, hover/pressed `.82`; pressed icon colour accent.

| Order | Label (tooltip) | Icon | Shown when | Action |
|---|---|---|---|---|
| 0 | `Ton und Bild` (pressed = menu open) | Gear 16 | watching someone else's Live | the sound and picture menu below |
| 0 | `Bildoptionen` (pressed = menu open) | Gear 16 | every other picture: cameras and the own Live; not in Fokus's row, Kino's small pictures and the floating view | the same menu with `Technische Angaben` alone, label `Bildoptionen: {name}` (GEL-209) |
| 1 | `Nicht mehr zuschauen` | EyeOff 16 | watching a Live (source watch) | toggle watch off |
| 2 | `Ton aus` (pressed = off; title `Ton aus` / `Ton wieder einschalten`) | Speaker/SpeakerOff 16 | someone else's Live, watched; not in Fokus's row and Kino's small pictures | this Live's own mute (below). While `Live-Ton` is muted for all Lives it shows off too, with the title `Live-Ton für alle Lives wieder einschalten`, and a press ends that mute and this Live's |
| 3 | `Anheften` (pressed = pinned) | Pin 16 | `onTogglePin` (not on Kino focus) | `pinPicture(pinned==id ? null : id)` |
| 4 | `Vollbild` (title `Vollbild (auch per Doppelklick)`) | Expand 16 | always | fullscreen (§4.4). Double-click on the picture toggles too |
| 5 | `Weitere Aktionen` | More 16 | native consumer track | menu: `Eigenes Fenster` / `Fenster schließen` (`media_viewer_open/close`); failure text `Das Videofenster konnte nicht geöffnet werden.` (bottom 28, inset 12, padding 10, radius 5, bg `#16191bf2`). The web has `Eigenes Fenster` in the picture menu instead (below) |

Sound and picture menu (`PictureMenu.tsx`): a popover like the Live menu (`.voice-share-menu`, 320 wide), bottom-end under the gear (top-end over the WatchStrip button), label `Ton und Bild: {name}`, in two sections.

Own window on the web (`popout.ts`, `PopoutHost.tsx`, GEL-238): `Eigenes Fenster` (External 17), above `Technische Angaben`, for someone else's camera or watched Live, also in the floating view's menu; `Zurückholen` while that picture is out. It is missing where the browser has neither document picture-in-picture nor the video's own (Firefox). The first kind is a page of 640 × 360 over all windows: the picture contained on black, the name bottom left (`Jonas — Live`, `Mira`), `Zurückholen` bottom right on hover or focus, title `{label} – Gelabber`. The second has the browser's buttons and no name. One picture at a time: another one takes the window, and the first goes back to the stage. The window stays while other pages are shown, where the floating view leaves this Live out, and through a reconnect. It closes when the Live is watched no more or ends, the camera goes off or is hidden here, the call ends or changes, and on signing out or reloading. The sound stays in the tab. The native windows have no such limit and a zoom of their own; the web's picture there has none.

Sound (`LiveSound.tsx`, GEL-215; native `live_sound.rs`): `Lautstärke` with `{pct} %` and a range 0–200 (a plain percentage; disabled while muted or deafened), the switch `Ton aus`, and while `Live-Ton` is muted for all Lives the note `Der Live-Ton ist für alle Lives stummgeschaltet.` The level belongs to the streamer, applies to their next Live too and is kept on the device per own account, apart from the person's volume (`localStorage["gelabber.live-volumes:<account>"]`, native `live-volumes.json`). A Live plays at `Live-Ton` × its own level, up to 400 %.

Picture quality (GEL-32), under a rule and the heading `Bildqualität`: three `menuitemradio` entries in `.voice-menu-item` look, the chosen one with Check 17 in the icon place (else a 17 px gap), each with its hint: `Wie gesendet` / `Wie beim Senden eingestellt.` (default: follows the owner's `Text scharf halten`), `Text scharf` / `Bei schwacher Verbindung sinkt zuerst die Bildrate.`, `Flüssig` / `Bei schwacher Verbindung sinkt zuerst die Auflösung.` A choice closes the menu and sends `viewMode` (protocol-gateway.md); it holds for this call and is sent again on a new media seat.

Technical details (GEL-209; `PictureStats.tsx`, native `picture_stats.rs`): last in the menu the switch `Technische Angaben`, hint `Auflösung, Bildrate, Codec und Bitrate auf allen großen Bildern.` One choice for all pictures, off by default, kept on the device (`pictureStats` in the voice settings of both clients). While on, every large picture has a line top left, e.g. `1280×720 · 30 fps · VP9 · 2,4 Mbit/s`: 12px with tabular digits, white on `rgba(10,12,13,.82)`, `--lr-radius-xs`.

- Figures: what this device receives; for the own camera and Live the largest layer that is really sent, with the bitrate of all layers. A figure that is not measured is left out; before the first one the line says `Wird gemessen …`.
- Large: at least 480 px wide, the picture in front in Fokus and Kino, fullscreen and the app's own windows from that width on. Never in the rows of small pictures and the floating view.
- Place: under what hangs in the corner already (the Live's tags, the zoom label) and clear of the buttons top right.
- Screen readers read it as `Technische Angaben: …` when they reach it; it is no live region.
- Pace: while a line or the own Live's list is open, one read per second for the whole connection; otherwise nothing is read for it. Lives are read at that pace as long as one is sent or watched, for the stutter hint (§4.2).

### 4.4 Fullscreen / large view + WatchStrip (`VoiceTile.tsx:105-139, 594-611, 702-814`; `viewer.css:125-321`)
Route: element fullscreen where allowed, else a modal "large view" dialog: fixed inset 12 px, border 1 border, radius 12, bg `#0b0d0e`, backdrop `#000000bb`. For egui: open the tile in a fullscreen viewport (bg `#000`, video contain), with the WatchStrip; no caption, no hover actions. Keys while immersive: `M` or `Space` (not on a button/field) → `toggleMute()` when joined; Esc leaves.

WatchStrip: absolute, centred horizontally, bottom 16; flex gap 8; max-width 100%-24; padding 6 8 6 14; border 1 `rgba(255,255,255,.14)`; radius 10; bg `rgba(18,20,21,.92)`; shadow `0 18px 48px rgba(0,0,0,.5)`; white. Hides (opacity 0, 180ms) after 3 s idle unless hovered/focused; cursor hidden then.

| Part | Spec |
|---|---|
| Label | `<strong>` 600 13px, ellipsis, margin-right 4 |
| Group (joined only) | left border 1 `rgba(255,255,255,.14)`, padding-left 8, gap 4: mute + deafen toggles (36x36, padding 0 9, transparent, white; hover `rgba(255,255,255,.14)`; off: bg danger-bg@45% alpha, white) |
| Volume (someone else's Live) | group: mute button (Speaker/SpeakerOff 17) + range 112 px (disabled when muted/deafened). Over a watched Live it is that Live's `Ton aus` and `Lautstärke dieses Lives` (0–200); over the whole stage (§4.5) `Live-Ton stummschalten` and `Live-Ton-Lautstärke` |
| `Ton und Bild` (someone else's watched Live) | same button as the next, Gear 16; opens the sound and picture menu of §4.3 above it |
| `Nicht mehr zuschauen` | button min-height 36, padding 0 12, radius 5, bg `rgba(255,255,255,.12)` (hover .2), 500 13px, gap 6, EyeOff 16 |
| `Vollbild beenden` | same button, Collapse 16 |

#### Zoom in a watched Live (GEL-218; `zoom.ts`, `useLiveZoom.ts`; native `zoom.rs`)

Someone else's watched Live can be zoomed from 100 to 400 % in Fokus, Kino, full screen and a window of its own; cameras, the own Live, small tiles and the floating view cannot. The zoom stays on this device, is not stored, and the server is not asked for another picture. Native asks its own core for a multiple of the tile's size meanwhile, as the core shrinks the picture to the tile.

| Input | Does |
|---|---|
| Ctrl or ⌘ + wheel over the picture | 25 % per step towards the pointer; a trackpad's pinch as far as the fingers go |
| Drag while zoomed | moves the visible part, up to the picture's edges; not a click |
| `+` `-`, arrows, `0` with the picture focused | zoom, move by a tenth of the tile, whole picture; not with Ctrl, ⌘ or Alt |
| Two fingers (web) | pinch and move; one finger scrolls the page, in full screen it moves the zoomed picture |

Above 100 % a label at the top left says `200 %` with the button `Ganze Ansicht`; on a tile under 480 px it goes below the actions, in Kino below the way out. Full screen and back keep the zoom, and a new size pulls the visible part inside the edges. It ends with the Live and when another picture comes to the front; a window of its own has its own zoom. A press focuses the picture; push-to-talk, K, C, M, Space and typing into the chat work as without a focus.

### 4.5 The stage in full screen (GEL-180; `VoiceRoom.tsx` `data-full`; native `page.rs` `full_stage`)
"Bühne im Vollbild" shows the room's stage in element fullscreen (native: the window in full screen, the stage over all of it): bg `--lr-bg`, padding 16 24, always the Raster with the people row and the left-out line, whatever the view. Tiles have no "Anheften". The WatchStrip of §4.4 lies over it with the channel's name, mute and deafen, the Live sound while a Live is watched, and "Vollbild beenden"; it and the cursor hide after 3 s idle. `M` and `Space` mute, `K` does nothing, Esc or the button leaves, with the focus back on the menu's button. It ends by itself with the last picture. A picture's own full screen opens over it and comes back to it.

#### Places of the voices ("Räumlicher Klang", GEL-194; `stage.ts` `panFor`, `voicePlaces.ts`; native `stage::pan_for`, `Call::place_voices`)

With the switch on (§6.5), a voice plays from the middle of its person's tile: -0.6 at the stage's left edge, 0 in the middle, 0.6 at the right edge. The camera, the person's own tile or their seat (Raum, §3.5) counts, else the Live. Who has none (the row "Ohne Kamera", left out, the seats as a list) and a single other person play from the centre; so do a Live's sound and the app's own sounds. A new place is reached in about 200 ms. While the stage is closed everyone keeps the last place, and who joins meanwhile plays from the centre.

---

## 5. Call bar (`components/VoiceSessionControls.tsx`, `components/VoiceControls.tsx`, `room.css:924-1302`)

### 5.1 Dock box
Visible while joined, while playback is blocked, or after a lost call. `<section class="voice-session-dock" aria-label="Aktive Medien">` (`room.css:936-996`): fixed bottom, z 40, `left: 288` (≥801), right 0; flex column gap 6; min-height 56; max-height min(220, 50vh) (scrolls); padding 8 16 8 16; border-top 1 `--lr-border`; bg panel; text colour; base font 12px. Enter: translateY 100%→0 over 240ms `--lr-ease`; exit 170ms exit ease (kept mounted with last content).

Width: 1280 → 992 (inner 960); 1600 → 1312 (inner 1280); Kino → full width.

### 5.2 Main row `.voice-session-call` — flex, align center, gap 6. Left→right:

| # | Part | Spec | Source |
|---|---|---|---|
| 1 | Status head | flex `0 1 340px`, gap 8, min-width 96 | `room.css:1003-1024` |
| 1a | Quality bars (connected) | button 36x36, radius 7, hover bg hover; 4 bars 3px wide, radius 1, gap 2, bottom-aligned, heights 4/7/10/13; unlit opacity .28; colour by level: 4,3 online; 2 warning; 1 danger; 0 muted. Lit = first `level` bars. Tooltip `callQualitySummary` e.g. `Verbindung: gut · 38 ms · 0 % Verlust`; unmeasured `Verbindung: wird gemessen …` | `room.css:1109-1157`; `VoiceSessionControls.tsx:281-355` |
| 1a' | Signal icon (connecting/reconnecting) | `SignalIcon 16`, margin-left 2, muted; connecting pulses opacity 1↔.35 1.2s; reconnecting warning colour | `room.css:1053-1071` |
| 1a'' | Warning icon (failed) | `WarningIcon 16`, danger | |
| 1b | Link (→ channel page) | column, flex 1, line-height 1.3; line 1 `<strong>` 600 12px: `Verbunden` (online-text) / `Verbinde …` (muted) / `Verbindung wird wiederhergestellt …` (warning-text mix) / `Verbindung verloren` (danger); line 2 400 12px muted `{channel} · {server}` (just `{channel}` while the server name is unknown; channel fallback `Sprachkanal`); both nowrap + ellipsis; hover: line 2 text colour + underline; aria-label `{state}: {where}` | `room.css:1072-1107`; `VoiceSessionControls.tsx:225-277` |
| 1c | Retry (failed) | Button secondary md `Erneut versuchen`, radius 7 in dock | |
| 2 | People | button, margin-inline auto (centred), min-height 36, padding 2 6, radius 7, hover bg; up to 3 avatars 24px (initials 10px, bg tint else surface, ring `0 0 0 2px panel`, overlap -5px), speakers first then alphabetical (de), then sorted alphabetically; `+N` 600 12px/1.4 muted margin-left 4. Tooltip (`title`) = `{names}` joined with `", "` (all people, alphabetical, fallback name `Jemand`); aria-label `Im Anruf: {names}`. Hidden entirely when nobody is in the roster yet. Speaking avatar: glow `::after` of §1.5 (the 2px ring stays panel-coloured because room.css wins the cascade) | `room.css:1253-1279`; `VoiceSessionControls.tsx:357-466` |
| 3 | Controls | flex nowrap, gap 4 (§5.3) | |
| 4 | Leave | §5.3 | |

People popover (`Im Anruf`, placement top-start): list gap 14, min-width 260, padding 4; row: flex, gap 8, margin-bottom 6 (0 if only one person): avatar 32 (initials 12px 600, speaking ring+glow), name 600 13px/1.35 flex 1 (+` (du)`), `spricht` 400 12px/1.4 online-text; under each other person a `UserVolumeControl` (`room.css:1280-1306`).

Quality popover (`Verbindung`, top-start, width 340): compact `ConnectionStatus` (4 signal bars 4px wide, gap 2, radius 1, heights 6/10/15/20 px, box 20 high, same level colours/opacity .28 as the dock bars (`voice/connection.css:47-90, 172-197`); head gap 12; h3 600 13px `Verbindung {gut|ordentlich|schwach|schlecht}` / `Verbindung wird gemessen …` / `Keine laufende Messung`; meta `direkt verbunden`/`über Relay`; figures `Ping` ms / `Paketverlust` % at 600 20px; ping trace 30 bars height 32) + rows `↑ Du sendest` / `↓ Du empfängst` (bitrate `formatBps`, `–` if unknown) + (14 below; no volumes, GEL-515) buttons ghost sm `Einstellungen` (opens dialog audio tab) and sm `Alle Details` (diagnostics tab) (`VoiceSessionControls.tsx:314-352`, `voice/ConnectionStatus.tsx`, `voice/connection.css:1-260`). Levels: rtt limits [150,300,500] ms, loss [2,5,10] % → level = 4 - max(steps) (`diagnostics.ts:1246-1311`).

### 5.3 Buttons (`.voice-control.voice-control-compact` in the dock)

Base (`room.css:752-777, 1161-1179`): inline flex centred, gap 4, min-width 36, height 36, padding 0 8, radius 7, border 1 transparent, transparent bg, muted colour, 600 13px; hover bg hover + text colour; active scale .97. Icons 17 px; new icon fades/scales in (opacity 0→1, scale .6→1, 120ms).

| Order | Button | Normal | Pressed / state | Label + tooltip | Source |
|---|---|---|---|---|---|
| 1 | Mic | `MicIcon 17` | muted or deafened: `MicOffIcon 17`, class is-off → danger colour, bg danger-bg@16%. PTT active & not muted: badge `PTT` (600 11px, letter-spacing .04em); PTT key held: colour speaking; PTT idle: icon opacity .55. Silent microphone (GEL-169, not muted): the warning dot of 1', also after its notice was put away, until a signal comes | aria `Stummschalten`; title `Stummschalten (Strg+Umschalt+M)` / `Stummschaltung aufheben (Strg+Umschalt+M)` + ` · Push-to-Talk`; silent: detail `Dein Mikrofon sendet keinen Ton · …` and the same as aria-description. Without `speak` (GEL-84): locked, `MicOffIcon 17` + `Stumm` in the muted colours, disabled, title and aria-description `Du darfst in diesem Server nicht sprechen.`; no microphone is captured, the shortcut and the push-to-talk key do nothing. Held `speak` but left out of the channel's "Sprechen" list (GEL-92): locked the same way, with `Nur {Rollen} können hier sprechen.` (role names in the server's role order, "A, B und C"; none left: `Nur Administratoren können hier sprechen.`) | `VoiceControls.tsx` |
| 1a | Mic arrow (also beside 1') | `ChevronIcon 12` rotated 180°, full muted colour (the bar's icons' colour), 24×36 (44×44 under a coarse pointer), 2px after its button (`.voice-control-split` gap 2); web: the keyboard ring of each button in the pair (the arrow and its button 1 or 2) stays inside it (outline-offset −2), off the neighbour 2px away | open (aria-expanded): hover fill and text colour, chevron unrotated (pointing down to the open popover) | `Eingabeeinstellungen` → popover §6.2 (microphone) | `VoiceControls.tsx` `CallSettingsArrow` |
| 1' | Mic problem (mic unavailable/denied) | `MicOffIcon 17` + 8px warning dot (top 6, left 20, 1.5px panel border) + text `Kein Mikrofon` (500 13px); colour text | — | title/aria `Kein Mikrofon`; popover `Kein Mikrofon` (placement top-start, max-width 320): `<p>` 400 14px/1.5, margin-bottom 12: unavailable `Mikrofon nicht gefunden oder belegt.`; denied: desktop `Kein Zugriff auf das Mikrofon. Erlaube ihn in den Systemeinstellungen.` / browser `Der Browser blockiert das Mikrofon. Erlaube den Zugriff in den Website-Einstellungen.`; actions flex wrap gap 8: sm (secondary) `Erneut versuchen` → `retryMicrophone()`, ghost sm `Mikrofon wählen` → popover §6.2 (microphone) at its arrow, as the silent microphone's notice (GEL-515); Settings → Audio where there is no arrow | `VoiceControls.tsx:119-184`; `room.css:1488-1499` |
| 2 | Deafen | `HeadsetIcon 17` | deafened: `HeadsetOffIcon 17`, is-off | `Taubschalten`; title `Taubschalten (Strg+Umschalt+D)` / `Taubschaltung aufheben (…)` | |
| 2a | Headset arrow | as 1a | | `Ausgabeeinstellungen` → popover §6.2 (output) | |
| 3 | Camera (if capable or on; not without `camera`, GEL-84) | `CameraOffIcon 17` | on: `CameraIcon 17`, is-on → bg selected, accent-text | `Kamera`; title `Kamera einschalten` / `Kamera ausschalten`. Turning on opens the preview first while `Vorschau vor dem Einschalten` is on (§8); turning off never asks. Desktop without camera: opacity .5, title+toast `Diese Desktop-App kann keine Kamera nutzen.` | `VoiceControls.tsx:231-250` |
| 4 | Live | `LiveIcon 17` + text `Live` (+ `ChevronIcon 12` rotated 180°, opacity .75, when it is a menu) | live: bg `--lr-live`, ink `--lr-on-live` | `Live gehen`; title `Du bist live` / `Live gehen (Strg+Umschalt+L)` (menu; GEL-234) or `Live beenden` / `Live gehen – sehen alle im Sprachkanal` (plain toggle). Unavailable: opacity .5, reason `Diese Desktop-App kann nicht live gehen.` / `In diesem Server darfst du nicht live gehen.` | `VoiceControls.tsx:258-339` |
| 4' | Live on a phone or tablet whose browser shares no screen (GEL-352; web only, over HTTPS; elsewhere without screen sharing there is no button) | `LiveIcon 17` alone, `aria-disabled`, opacity .6; it can be focused and pressed | — | aria/title `Live gehen, nur am Computer`; a press opens the sheet `Live gehen` with `Live gehen geht nur am Computer: in der Desktop-App oder in einem Browser dort.`, whatever the user's rights. It goes first where the bar is too narrow (`.voice-live-spare`): in one row before the status is narrower than 140 | `VoiceControls.tsx` `LiveNeedsComputer` |
| 4a | End the Live (GEL-234, only while live; 2px after 4, `.voice-control-split`) | stop icon 17 + `Beenden` (below a window width of 1280 the icon alone) | | aria/title `Live beenden`, with ` (Strg+Umschalt+L)`. One press ends the own Live, without a question; the focus goes to 4. 4 still opens the list of watchers with its own `Live beenden` | `VoiceControls.tsx` |
| 4b | Call view on a phone (GEL-350; web only: touch screen under 640 wide or 500 high), between the people and 1 | `ChevronIcon 18` turned up, 44 wide | | `Anrufansicht öffnen` → sheet titled with the channel: `Gerade spricht: …` or `Gerade spricht niemand.`, the people with `Stumm`/`Taub`, the speaker where it can be chosen, hold-to-talk, and 1, 2 and 7 at 56. It goes where the bar has no room (`.voice-call-view-spare`) | `CallScreen.tsx` |
| 5 | Stream sound (while watching someone's Live) | `SpeakerIcon 17` / `SpeakerOffIcon 17` (is-off) | | `Live-Ton` → popover §6.3 | `QuickCallSettings.tsx` `CallSoundButton` |
| 7 | Leave | `HangUpIcon 18` + `Verlassen` (500 13px) | margin-left 4, padding 0 12, bg danger-bg, white; hover mix §1.1 | aria/title `Verlassen` | `VoiceSessionControls.tsx:468-481`; `room.css:1231-1240` |

Live menu (`Live gehen`, role menu, placement top-end, width 320) (`VoiceControls.tsx:399-484`, `room.css:1308-1500`): entries 100% wide, flex, gap 10, min-height 36, padding 8 10, radius 5; icon 17 muted, margin-top 1; title 500 13px; hint 400 12px muted, margin-top 2; hover bg hover; disabled title+icon subtle; danger (Live beenden) title+icon danger. Keys ↑ ↓ Home End.
1. `Live gehen` (LiveIcon) hint `Sehen alle im Sprachkanal` or the unavailable reason; or `Live beenden` (danger) while live.
   Under it, only when the right to go live came after the seat (GEL-234): `Neu beitreten` (SpeakerIcon), hint `Der Ton setzt dabei kurz aus.` (rights paragraph below).
2. separator 1px border, margin 4 0.
3. Switch item `Text scharf halten` (GEL-26, same look as the next one; every client that can go live): hint `Bei schwacher Verbindung sinkt zuerst die Bildrate. Gut für Office und Terminal.` when on, `Bei schwacher Verbindung sinkt zuerst die Auflösung. Gut für Spiele und Videos.` when off (default). Applies at once, also to a running Live; the own Live's watcher list shows it too. The client also tells the media gateway (`screenMode`, GEL-32), which then keeps viewers with a weak download at full size before frame rate. Each viewer can choose otherwise for itself under `Bildqualität` on the Live (below).
4. Switch item `Vorschaubild zeigen` (GEL-222, off by default, per device; protocol-gateway.md §5.2.6): hint `Mitglieder des Servers, die dem Kanal beitreten dürfen, sehen ein Bild deines Bildschirms, jede Minute ein neues.` Applies at once, also to a running Live: on sends a picture, off deletes it. It stays on for the next Live; the own Live's watcher list shows it too.
5. Switch item `Ton mitsenden` (only where app audio possible) (role menuitemcheckbox, align center, space-between), label padded 27 px; hint in a browser `Wähle den Ton im Freigabedialog des Browsers aus.` + optional `Ab dem nächsten Live.`, joined with spaces; none in the desktop app, where the next entry says whose sound it is. Track 32x18, radius full, border 1 border-strong, bg surface; knob 12x12 muted at 2,2; on: border+bg accent, knob accent-ink moved 14 px.
6. Desktop: `Ton von: {Anwendung}` (GEL-230, `voice/sound_app.rs`; title wraps, `ChevronIcon 12` at the end), or `Ton von: Alle Anwendungen außer Gelabber`. A press opens the list of `Ton von` in the settings (§ Video tab) under the entry, or above it where there is no room; the menu stays open. Hint 400 12px muted:
   - the running Live shows a window whose application is known: its sound is sent, for this source only and without changing the saved choice; `Die Anwendung des geteilten Fensters.` Windows' picker gives a title and no window, so the application is known only when every open window of that title belongs to one program and none to the host that draws Store apps (`native/src/window_program.h`).
   - the running Live shows any other source (a screen, a title that fits none or several programs, everything on Linux, whose portal names nothing): the saved choice applies; `Das System nennt keine Anwendung zu dieser Quelle. Es gilt deine gespeicherte Auswahl.`
   - before a Live on Windows: `Teilst du ein Fenster, gilt dessen Anwendung, wenn Gelabber sie erkennt.`
   - no hint once an application was chosen here: that is saved as in the settings and wins over the window's until the Live ends, also when the source is switched.
7. Under a separator the heading `Qualität` (GEL-209; `LiveQuality.tsx`, native `settings::media::live_quality`): the fields of Settings → Video → Live, one row each with the label left and a 172 px select right, writing the same setting. The popover is a dialog with the menu above inside it, since selects are no menu items.

While live the button lists who watches instead (`LiveWatchersPopover`, native `watchers::list`), and under `Live beenden` come `Quelle wechseln` (ScreenIcon 16 muted, same row as `Live beenden` in `--lr-text`; only while the own source runs and the device can share a screen), the switches and, on the desktop, `Ton von: …`, then `Qualität` with a line on what is sent: `Sendet 1280×720 · 30 fps` (measured, the largest layer really sent), with ` · niemand empfängt es` while nobody watches, `Niemand empfängt das Live`, `Das gesendete Bild wird gemessen …` or `Sendet gerade kein Bild` without a figure. A change applies to the running Live at once; where the source refuses it, `Gilt ab dem nächsten Live.` stands under the fields. `Quelle wechseln` closes the list and opens the picker (GEL-212): the new source takes over the same producer once it has shown a picture, viewers get no end and no start, and a picker called off changes nothing. A source that fails leaves the old one running with `Die Quelle konnte nicht gewechselt werden. Dein Live läuft mit der bisherigen weiter.`

Below the main row (`VoiceSessionControls.tsx:144-196`):
- A row below the main row makes the bar taller; where the bar shares its strip with the user panel (≥801px, channel list not folded, not Kino), the user panel grows to the bar's height, so their top lines meet, and keeps its own row in the strip's first 56px, beside the controls (GEL-515; web `--lr-media-space`, desktop `shell::show`).
- Lost call row: `WarningIcon 16` + `Verbindung verloren` / channel name, button `Erneut versuchen`, IconButton `Schließen` (CloseIcon 16).
- Playback blocked: row padding 6 8, radius 7, bg accent14%+panel, `Der Browser blockiert den Ton.` + primary compact button `Ton starten` (not in desktop app normally).
- Silent microphone (GEL-169, `voice/silentMic.ts`, desktop `logic::SilentMic`): the open microphone's capture stays below −80 dBFS for 8 s on the clock, whoever else is in the call or speaks (GEL-515; with push-to-talk only while its key holds the microphone open; time no sample measured, such as a hidden tab, is not counted). Shown before any other notice, as a notice with an action: text colour at 500 13px (`.has-action`), `WarningIcon 15` warning, the words at their natural width (web: `text-wrap: pretty`, no lone last word), sm button `Mikrofon wählen` 12px after them (→ popover §6.2 microphone), the close at the end. Text `Niemand hört dich: Dein Mikrofon sendet keinen Ton. Prüfe den Stummschalter am Headset oder wähle ein anderes.` It goes with the first signal. Another microphone chosen meanwhile keeps it until that one sends. `Hinweis schließen` puts the words away until a signal comes or the device changes; the mark on the mic button (1) stays until a signal comes. Said once to screen readers (web: through the announcement region below; desktop: the words are a status). After a signal it may come again in the same call, after a new silent stretch of 8 s. Known limit: Windows does not name its default microphone, so a notice put away there does not come back when another dead microphone becomes the system default; it comes back after the next signal and silent stretch.
- Microphone sending again (GEL-515): when a signal ends the silent microphone's notice (also one put away), the row says `Mikrofon sendet wieder` for 4 s (`SILENT_MIC_BACK_MS`, desktop `SILENT_MIC_BACK`) in its place (`.voice-session-notice.is-confirmation`): `CheckIcon 15` in online-text, the words in text colour at 500 13px, no action and no close, the row at least as tall as the notice's action (32), so the bar keeps its height until the row goes where the notice took one line (a notice wrapped on a narrow bar is taller). Muting ends it at once. Said once to screen readers like the notice.
- One notice: flex gap 8, padding-left 4, 400 12px/1.4 muted, `WarningIcon 15` warning + text (flex 1) + xs IconButton `Hinweis schließen` (CloseIcon 14). Only the first not-dismissed notice shows; a dismissed one comes back when its text changes. Texts from `dockNotices` in priority order (`voice/callBar.ts:20-96`):
  1. `unavailable`: browser `Der Browser hat keinen Live-Ton freigegeben. Das Video läuft weiter.`; desktop without app audio `Diese Desktop-App kann keinen Ton von Anwendungen teilen. Das Video läuft weiter.`; desktop `Der Live-Ton konnte nicht aufgenommen werden ({failed}). Das Video läuft weiter.` or, without a reason, `Der Live-Ton konnte nicht aufgenommen werden. Das Video läuft weiter.`
  2. `Der Live-Ton wurde beendet. Das Video läuft weiter.`
  3. `Kein Ton von „{silent}“.`
  4. while sharing with no chosen app: `Dein Stream sendet den {scope}.` (the application in effect, not the saved one; scope = `Ton aller Anwendungen außer Gelabber` / `Ton aller Anwendungen`), plus, if the app version carries the call audio, ` Diese App-Version sendet mit dem Live-Ton auch den Ton des Anrufs; ein Update der Desktop-App behebt das.` (`SOURCE_AUDIO_CARRIES_CALL`, `voice/settings.ts:673-674`)
  5. browser only: `Ton ab dem nächsten Live.`
  6. browser only, before all others (GEL-230): `Andere hören ihre Stimmen in deinem Live.` while a whole screen is shared with sound in a browser that cannot leave this page out of it (`restrictOwnAudio`; where it is missing the picker is asked not to offer system sound, `systemAudio: "exclude"`). `.has-action` with the sm button `Ton ausschalten`, which ends this Live's sound and leaves `Ton mitsenden` as it is. Once closed it stays away until the Live ends.

Screen-reader announcements (not visual): `Verbindung verloren`, `Getrennt`, `Verbindung wiederhergestellt`, `Mit {channel ?? "dem Sprachkanal"} verbunden`, `Verbindung wird wiederhergestellt` (`voice/callBar.ts:104-124`), the silent microphone's notice text when it comes, and `Mikrofon sendet wieder`.

Focus ring for every button in the room, the dock and the call controls: `outline: 2px solid --lr-focus; outline-offset: 3px` (`room.css:1625-1631`); exceptions: view chips and Kino button/exit offset 2 (`room.css:225-250`), tile/watch-strip buttons offset 2 (`viewer.css:118-123`), sidebar participant rows offset -2 (inset), settings tabs offset -2.

Shortcuts while joined (`callShortcuts.ts`, `pushToTalk.ts:273-314`): Ctrl+Shift+M mute, Ctrl+Shift+D deafen (exactly one of Ctrl/Meta, no Alt, not repeat, not the PTT key). Ctrl+Shift+L (GEL-234), by the same rules: while live it ends the own Live, otherwise it opens the Live menu, with the reason there when going live is not possible. It does nothing under an open dialog or where the client cannot share a screen; web: in full screen it leaves that first, so the menu can be seen. A browser or an extension may take the keys before the page. Desktop: while the window has the focus.

Toggle semantics (`session.ts:1312-1356`): mute toggles `muted = !(muted||deafened)`; unmuting while deafened also undeafens. Deafen on also mutes; off restores the pre-deafen mute. Each sends `{op:"sig",t:"m"|"d",s,c,on}` on change.

What the call's server allows (GEL-84; desktop `Server::voice_rights`, held as `CallState::rights` and followed once per frame, so a role change during the call takes effect at once): without `speak` the call joins and stays muted (the seat says so on the gateway), captures and sends no microphone, and nothing unmutes it; undeafening keeps it muted. The person's own mute choice for the next join stays. Without `camera` the camera button is gone and a running camera stops. Without `voice_activity` push-to-talk holds in that server whatever the person chose: the window key, the global hook and the side buttons follow it, and the `Senden` choice (settings) and the quick settings' chips give way to `In diesem Server gilt nur Push-to-Talk. Deine Wahl gilt wieder in Servern, die Sprachaktivierung erlauben.`; the stored choice is not changed. `speak` or `camera` given back during the call builds a new seat, whose ticket carries it; the microphone stays muted until the person opens it.

`go_live` (GEL-234; web `VoiceState.liveSeat`, desktop `CallState::live_seat`): the client remembers whether it held the right when it asked for the seat's ticket, and never renews the seat by itself for a Live. Before any picker the Live menu says what is missing: without the right `In diesem Server darfst du nicht live gehen.`; with the right but an older seat `Dein Recht, live zu gehen, gilt erst nach einem neuen Beitritt.` and the entry `Neu beitreten`, which builds a new seat in the same call the way `speak` given back does (mute, deafen and watched Lives stay). Meanwhile `Live gehen` is disabled with `Du trittst gerade neu bei …`; afterwards the person presses it themselves. A failed try says `Der Sprachkanal ließ sich nicht neu betreten. Gelabber versucht es weiter.` and opens no picker. A Live the media server refuses all the same (`forbidden`) marks the seat as older than the right.

The call's channel (GEL-92; desktop `ServerDetail::talks_in`, passed to `Server::voice_rights`): a voice channel's "Sprechen" list lets only the owner, administrators and holders of one of its roles speak. Left out, one who holds `speak` is held exactly as without it (joins muted, no microphone, locked control), and the control names the list's roles. The list is followed once per frame like the server's flags, so a change during the call (the list, or a role given or taken) takes effect at once, and opened again builds a new seat as `speak` given back does. A channel from a server before v0.19 has no list. In the server's AFK channel (GEL-198) nobody speaks, the owner included: the same locked control, with `Im AFK-Kanal kann niemand sprechen.` Leaving it brings back the mute chosen before. The microphone beside `Hierher wechseln` shows that choice, and a press there changes only it. Someone moved there for inactivity sees the notice `Du wurdest wegen Inaktivität in {Kanal} verschoben.`

---

## 6. Popovers and dialogs

### 6.1 Popover base (`components/ui/ui.css:636-666`)
Fixed, z 60, min-width 180, max-width min(360, 100vw-16), max-height 100vh-16 (784 @800, 884 @900) with `overflow:auto`, padding 8, border 1 border, radius 10, bg elevated, text colour, shadow-1, 6 px from anchor, 8 px from window edges (`popoverPosition.ts:9-10`); flips above/below to fit. Enter 180ms `--lr-ease` (opacity 0→1, scale .96→1, origin at the anchor); exit 130ms exit ease.

### 6.2 Quick settings (width 312) (`QuickCallSettings.tsx`, `room.css:1317-1413`)
In a call each arrow of the call bar opens its own popover (placement top-end, named after the arrow), each with the column, fields and ghost button described below:
- Focus (GEL-515): opened from the keyboard, the first field takes the focus (`Mikrofon`, `Lautsprecher`). Web: opened with the pointer, the popover itself holds it, so no field shows a focus ring. Desktop: the first field takes it either way; its ring shows only after a key (`keyboard_focus`).
- `Eingabeeinstellungen` (`MicrophoneSettings`): `Mikrofon` select; with exactly one microphone listed besides the system's own picks (web: once the list is there with names), under it the muted note `Kein weiteres Mikrofon gefunden.` (`.voice-quick-note`, 400 12px/1.4 muted); and, while the microphone is silent, under it `WarningIcon 14` warning + `Kein Signal von diesem Gerät.` (400 12px/1.4 text colour, gap 6); while the microphone is live, caption `Pegel, den die anderen hören` (600 12px muted) over the send-level meter; volume row `Mikrofonverstärkung` 0–200 % (linear); caption `Sprachübertragung` over the chips; `Rauschfilter` select with its status line (§ noise filter, `noiseFilterStatus`); under one rule, ghost rows `Mikrofon testen` (→ §6.6) and `Alle Audioeinstellungen →`.
- `Ausgabeeinstellungen` (`OutputSettings`): `Lautsprecher` select (where it can be chosen; desktop always), then the volumes as in §6.3 (`Anrufe`, `Live-Ton` with its mute, off while deafened with `Taubgeschaltet.`), then `Alle Audioeinstellungen →`.
- Device choices: the default reads with the name first, `{Name} (Systemstandard)` on desktop where the system names it (PulseAudio lists it first, id "" and name `default: {Name}`), else `Systemstandard`; web `{Name} (Standard)` (GEL-515).

Before a call, the voice room's gear opens `Anrufeinstellungen` (`QuickCallSettings`, placement top-end): column gap 14, padding 6 6 2. Fields (label 600 12px/1.4 muted, gap 6): `Mikrofon` select, with the note `Kein weiteres Mikrofon gefunden.` under it as in `Eingabeeinstellungen`; (browser only, while joined and mic live) send-level meter 6px high, radius full, track `--lr-border`, fill `--lr-online-text`; `Lautsprecher` select (desktop always, `capabilities.ts:44-50`); `Kamera` select (if camera capable); volume `Anrufe`; volume `Live-Ton` (disabled when stream muted); ChipGroup (aria `Sprachübertragung`) `Sprachaktivierung` / `Push-to-Talk` in the default chip look (`ui.css:463-498`: flex wrap gap 8; chip min-height 32, padding 0 12, border 1 border-strong, radius full, transparent, text colour, 500 13px/1.35; hover bg hover; checked border accent + bg selected + 600; active scale .97); note `Keine Taste festgelegt. Das Mikrofon bleibt stumm.` if PTT without key (400 12px/1.4 muted, margin-top -6); ghost sm full-width button `Alle Einstellungen …` (left aligned, 32 high, padding 0 12, 500 13px, border-top 1 border, radius 0) → closes popover, opens dialog (`room.css:1322-1412`, `QuickCallSettings.tsx:149-284`).
Volume row (`room.css:1373-1395`): grid `1fr auto`, align center, gap 6 (row) 8 (column): label, output `{pct} %` 400 12px/1.4 tabular (text colour), slider (§6.4) spans both columns. With a mute action (`CallSound`): grid `1fr auto auto`, the button 30x30, padding 0, margin-block -6, `voice-control-compact` look (transparent, muted, radius 7; is-off danger + 16% danger-bg), icon 16.

### 6.3 Call volumes (`CallSound`): volumes `Anrufe` (disabled when deafened) and `Live-Ton` with a 30x30 mute toggle after the percentage; note `Taubgeschaltet.` when deafened. They sit in `Ausgabeeinstellungen` (§6.2) and nowhere else in a call (GEL-515, F20; before a call also in the voice room's gear `Anrufeinstellungen`).

Stream sound popover `Live-Ton` (width 264; GEL-515, F20: no volumes, those live in the headset's arrow): the switch row `Live-Ton stummschalten` (`.ui-choice-row--between`, 36 high, label 500 13px text left, the 38x22 switch right; the whole row toggles it), then, while the viewer hid a watched Live's floating view, `Bild einblenden`.

### 6.4 Playback slider mapping (`voice/settings.ts:347-387`)
`MAX_PLAYBACK_VOLUME = 4`, slider 0..200, half = 100:
`position(v) = round(v<=1 ? v*100 : 100 + (v-1)/3*100)`; `volume(p) = round100(p<=100 ? p/100 : 1 + (p-100)/100*3)`; fill % = position/2. Range look (`index.css:2071-2121`): height 20, track 4px radius 2, filled accent, rest text@18%; thumb 14px accent with 3px accent@22% ring; disabled opacity .45.

### 6.5 VoiceSettingsDialog `Audio & Video` (`components/VoiceSettingsDialog.tsx`, `components/Modal.tsx`, `ui.css:740-858`, `voice/quality.css`)

> Since #570 the dialog is gone: Settings → Audio and Video are the one place for the call's settings, its ways in (the quick popover's "Alle Audioeinstellungen →", the connection popover's "Einstellungen" and "Alle Details", the diagnostics' tip) navigate there while the call goes on, and the diagnostics are a section ("Diagnose", 28px under the form, group head then 12px) at the end of Settings → Audio. The form spec below still holds for the page; modal, footer and tabs no longer exist.

| Part | Spec |
|---|---|
| Modal | width calc(100%-32), max-width 640 (`large`), max-height 100vh-32 (768 @800, 868 @900), radius 14, border 1, bg elevated, shadow-2; backdrop `--lr-backdrop`; enter 240ms opacity+scale .97 |
| Header | padding 20 64 12 24; h2 600 16/1.3 `Audio & Video`; close IconButton md 36 top 12 right 12 `CloseIcon 18` (`Schließen`) |
| Body | column, gap 20, padding 8 24 24, 400 14/1.5, scrolls |
| Footer | border-top 1, padding 12 24 16, right aligned: ghost button `Fertig` |
| Tabs | sticky top, flex gap 4, margin -8 0 20, padding-top 8, border-bottom 1, bg elevated. Tab: min-height 36, padding 0 12, 2px transparent bottom border (overlapping by 1), 500 13px muted; hover text; selected: accent bottom border, text, 600. Tabs `Audio`, `Video & Live`, `Diagnose`; ←/→ move |
| Group head | flex baseline, space-between, padding-top 6; h3 600 12px subtle; optional badge padding 2 8, radius 5, bg selected, accent-text 12px |
| Row | grid `136px | 1fr`, column gap 16, row gap 6, padding 12 0, border-bottom 1 (none on last); label padding-top 8, 500 13px text; stacks when the form is ≤480 wide (not at 592) |
| Hints | 400 12px/1.4 muted |
| Slider row | grid `1fr auto`, gap 4/12, min-height 36; output min-width 5ch 500 13px muted tabular right; scale labels 12px subtle |
| Disclosure | border 1, radius 7; summary min-height 44, padding 0 14, 600 13px, 6px chevron (2px borders) rotating -45°→45°, small text right 12px subtle |

Audio tab (`VoiceSettings.tsx:99-338`), desktop wording:
- Group `Eingabe`: `Mikrofon` (select, first entry system default); `Mikrofonverstärkung` slider 0–200 %, scale `0 % / 100 % / 200 %`, hint `100 % fügt keine Verstärkung hinzu.`; `Senden` ChipGroup `Sprachaktivierung` / `Push-to-Talk` + hint `Das Mikrofon sendet, sobald du sprichst.` / `Das Mikrofon sendet nur, solange du die Taste hältst.`; (PTT) `Taste` button `Taste festlegen` / key label / `Taste oder Maustaste drücken … (Esc bricht ab)` + status; (PTT) `Nachlaufzeit` slider step 50 ms, hint `So lange sendet das Mikrofon nach dem Loslassen weiter.` (`PushToTalkSettings.tsx`); `Rauschfilter` radio cards (one name for the setting everywhere, GEL-515; the options say only which): `Standard` (`Lokale Rauschunterdrückung (RNNoise)`), `Stark` (`Entfernt mehr Tippen und Klicken (DeepFilterNet3). Braucht mehr Rechenleistung, 10 ms mehr Verzögerung; Standard als Ersatz`; GEL-28), `WebRTC-Filter` (`Rauschunterdrückung und Auto-Gain von WebRTC`), `Aus (Original / Musik)` (`Stereo sofern unterstützt, ohne Rauschfilter, Auto-Gain oder Sprechpausen-Erkennung`) + status (e.g. `Desktop-App: RNNoise im nativen Kern`; in Stark `Desktop-App: DeepFilterNet3 im nativen Kern`, or while it loads, failed or is too slow, RNNoise standing in: `… lädt, bis dahin RNNoise`, `… nicht verfügbar, RNNoise als Ersatz`, `… zu langsam für dieses Gerät, RNNoise als Ersatz`) + sm button `Mikrofon testen`.
- Group `Ausgabe`: `Lautsprecher` select; `Anrufe` slider (playback mapping, scale `0 % / 100 % / 400 %`, hint `Über 100 % wird der Ton digital verstärkt.`); `Live-Ton` slider (hint `Der Ton von Lives hat eine eigene Lautstärke. Taub schaltet auch diesen Ton aus.`) + switch `Live-Ton stummschalten`; `Live-Ton absenken, wenn jemand spricht` switch line (GEL-215, off by default; `liveDucking`) `Lives werden leiser, solange du jemanden im Anruf sprechen hörst. Stimmen und Signaltöne bleiben gleich laut.`, chips `Leicht` / `Mittel` / `Stark` (−6, −12, −18 dB; `liveDuckingStrength`, default `medium`) and the switch `Auch wenn du selbst sprichst` (`liveDuckingOwn`, off), both disabled while the first is off; `Andere Programme leiser stellen, wenn jemand spricht` switch line (GEL-263, only the desktop app on Windows and Linux, off by default; `programDucking`) `Spiele, Musik und andere Programme werden leiser, solange du jemanden im Anruf sprechen hörst. …` with the same chips (`programDuckingStrength`), without PipeWire disabled with `Nicht verfügbar. Unter Linux muss dafür PipeWire laufen.`; `Räumlicher Klang` switch line (GEL-194, off by default; `spatialAudio`) `Jede Stimme kommt etwas von links oder rechts, passend zu ihrem Platz auf der Bühne. Mit einem Mono-Gerät hörst du keinen Unterschied.`, in a browser that cannot send Web Audio to a chosen speaker disabled while one is chosen, with `Dieser Browser kann das nur über den Standardlautsprecher.`; `Signaltöne` switch line `Unten wählst du, welche Töne du im Anruf hörst.` + field `Lautstärke der Signaltöne` (0–1 step .05, hint `Nutzt die Wiedergabelautstärke. Signaltöne spielen auf dem gewählten Ausgabegerät.`) + the groups of §10, each a switch (disabled while `Signaltöne` is off) over a wrapping row of sm buttons with a play icon, one per sound, named `„{sound}“ abspielen` (plays whatever the switches say; disabled if a volume is 0).
- Disclosure `Echo und WebRTC-Filter` / small `Für Musik oder Lautsprecher`: `Echo` (`Echo-Unterdrückung (AEC). Bei Lautsprechern empfohlen. Für Musik mit Kopfhörern kannst du sie ausschalten.`), only the desktop app on Windows (GEL-263, both off by default) `Echo-Unterdrückung für den ganzen Systemton` (`systemEcho`, disabled while `Echo` is off; `Der Systemton lässt sich gerade nicht lesen. …` while the app's own sound stands in) and `System-Tonverarbeitung umgehen` (`rawMicrophone`; `Für dieses Mikrofon nicht verfügbar.` where the chosen microphone has no raw mode or refused it), `Rauschunterdrückung` (only mode browser: `Rauschunterdrückung von WebRTC.`; GEL-515: not a second "Rauschfilter"), `Auto-Gain` (not in original: `Auto-Gain von WebRTC. Gleicht leise und laute Mikrofone auf einen hörbaren Pegel an.`).

Video tab (`VoiceSettings.tsx:340-510`): group `Kamera` (badge `Automatisch` or `1080p · 60 FPS`, 2160 → `4K`): `Gerät`, `Vorschau` (GEL-170; only with a camera listed or on air: the own picture 16:9, radius md, mirrored and whole, hint `Nur du siehst dieses Bild.`; the camera runs only while the page is open and follows device and quality; on failure the reason and `Erneut versuchen`), `Vorschau vor dem Einschalten` switch line (on by default, per device; hint `Die Kamerataste zeigt dir zuerst dein Bild. Die anderen sehen es erst, wenn du bestätigst.`), `Qualität` (selects `Auflösung` [`Auto (bis 1080p)`, 480p…1440p, `4K · 2160p`] and `Bildrate` [`Auto (bis 30 FPS)` only when auto, 15/24/30/45/60 FPS], 2 columns gap 12; apply note `Auf den laufenden Stream angewendet.` / `Bitrate und FPS-Limit gelten sofort. Die Auflösung gilt ab dem nächsten Stream.`); group `Live` (same + hint `Höhere Werte brauchen mehr Rechenleistung und Upload. Die erreichbare Qualität hängt von Quelle, Gerät und Verbindung ab.`; native (GEL-212): a running Live takes a new quality at once, without the picker, and only where its source cannot does `Gilt ab dem nächsten Live.` stand under the hint as a status; `Text scharf halten` switch line (GEL-26, off by default; hint as in the Live menu plus `Gilt sofort, auch im laufenden Live.`); `Neue Lives automatisch ansehen` switch line (GEL-222, off by default; `autoWatchLives`; hint `Startet im Anruf jemand ein Live, siehst du es sofort, höchstens vier zugleich. Laufende Lives und der Ton bleiben, wie sie sind.`; §9); `Ton mitsenden` switch line (desktop text with feature `app-audio-excludes-self`: `Gilt auch während du live bist. Mitgesendet wird der Ton anderer Anwendungen, nie dein Mikrofon oder der Ton des Anrufs. Der Live-Ton wird als Stereo-Musik übertragen, ohne Mikrofonfilter.`), `Ton von` select (default `Alle Anwendungen außer Gelabber`; quiet saved app `{name} (gerade still)`; list from `media_audio_apps`, refreshed on focus)); group `Upload` (badge bitrate or `ohne Limit`): `Sparmodus` switch, `Video-Limit` radio pills (`Ohne Limit`/`Sparmodus (2,5 Mbit/s)`, `Eigenes Limit` + number field `Mbit/s für alle Videos zusammen`, named `Eigenes gemeinsames Video-Limit (Mbit/s)`; it takes 0,5 to 100 Mbit/s, and once it is left or Enter is pressed while it holds no such value (empty, 0, out of range) it turns red and says underneath `Erlaubt sind 0,5 bis 100 Mbit/s. Bis dahin gilt weiter {limit}.` as an alert, the stored limit staying, until it is typed in again; a limit stored before the range keeps applying and showing it is no error (GEL-109)), hint; footer note `Änderungen gelten beim nächsten Start und werden, soweit unterstützt, auch auf laufende Streams angewendet.`

Both tabs end with the collapsed group `Fehlerbehebung` (`voice/Troubleshooting.tsx`, v0.25, GEL-190). Video: switch `Video nur in Software kodieren` (the native app skips its hardware encoders, a browser only loses the preference for them) and `Bevorzugter Codec` (`Automatisch` and what this device can send of VP8, H.264, AV1; the room's allowed list wins, and a note says so). Both: `Auf Standard zurücksetzen`, after a question, for both tabs together; the chosen devices, the camera background (GEL-184: a running camera would show the room at once), push-to-talk and the volumes of individual people stay.

Diagnose tab: `VoiceDiagnostics.tsx` (580 lines) — sections `Übertragung` (table), `Mikrofon`, disclosure with `Video auf diesem Gerät`, `Verbindungen`, `Spuren einzeln`, `Verlauf`, `Ereignisse`. NOT specified in detail here (gap).

### 6.6 MicrophoneTest modal `Mikrofon testen` (`voice/MicrophoneTest.tsx`, `room.css:1577-1614`)
Default modal width 448. Column gap 14: `MicIcon 36` accent-text; muted text `Der Test läuft lokal, ohne Übertragung. Aufnahmen dauern höchstens acht Sekunden und werden beim Schließen gelöscht.`; in a call also `Solange der Test läuft, bist du im Anruf stummgeschaltet.`; `Eingangspegel` meter, `Nach dem Rauschfilter` meter (24 high, accent); fieldset `Rauschfilter` (legend 600 13px; radios 500→400 13px, min-height 32, gap 8 16) with the four modes (Standard, Stark, WebRTC-Filter/Browserfilter, Aus (Original / Musik)); while running, after 8 s below −80 dBFS, under the `Eingangspegel` meter `WarningIcon 14` + `Dein Mikrofon sendet keinen Ton. Prüfe das Gerät oder wähle ein anderes.` (as the quick popover's warning; a status on both clients), while the status line keeps saying which filter runs (`Prüfe dein Mikrofon und vergleiche die Rauschfilter.`, `Mikrofon wird gestartet.` …; GEL-515); web: a `Mikrofon` select under the intro, which restarts a running test on the new device; clipping `Übersteuerung erkannt. Verringere die Mikrofonverstärkung oder den Gerätepegel.`; buttons primary `Test starten` / `Test beenden`, while it runs `A/B-Aufnahme starten` / `Aufnahme beenden`, ghost `Schließen` (a second row where they do not fit); while recording the status `Lokale Aufnahme läuft (maximal acht Sekunden).`; then one player each for the input (web `Eingang (einschließlich Browser-Capture)`, desktop `Eingang, unbearbeitet`) and `Nach dem Rauschfilter`, and ghost `Aufnahmen löschen`; last the muted note `Ein Wechsel des Rauschfilters startet den Test neu und löscht die Aufnahmen.` Desktop: the core hands the raw and the processed signal of the monitored microphone to one sink (`gm_audio_set_test_sink`); the recordings stay in memory and play on the output device of calls.

While the test runs the person is muted for the others (`sig t:"m"`), in both clients; the own mute choice stays as it was and holds again once the test ends, however it ends. The call bar's microphone is locked then, `Stumm` with the reason `Stumm, solange der Mikrofontest läuft`; push-to-talk sends nothing. A moderator's mute comes first and outlasts the test. `Pegel prüfen` (§6.5) mutes nobody. A desktop window that goes to the tray ends the test.

---

## 7. Voice channel occupants in the sidebar (`components/ChannelSidebar.tsx:98-147, 723-777, 862-1000`; `index.css:819-937, 2124-2171`)

Voice channel row (36 px virtual row; row box 34 high, radius 7, 14px, muted; hover bg hover + text; active bg selected + text, icon accent-text): `SpeakerIcon` drawn 17x17, gap 10, padding 0 10, name ellipsis. In own call (`is-in-voice`): text colour, icon online-text, tooltip `{name} · verbunden`. Live: badge right-aligned `LIVE` (text "Live" uppercase), padding 1 5, radius 5, `--lr-live`, ink `--lr-on-live`, 700 10px, letter-spacing .4px; tooltip `liveSentence` (e.g. `Mia ist live`). From v0.16 the row also shows the state of the channel's chat like a text channel's row (GEL-211): unread → name in text colour, weight 600, and the edge bar; an unread mention → the `@` pill before the `LIVE` badge; muted → no dimming (the mute is the chat's, the room is no less there; a muted text channel's name is at half strength); a draft → the pencil; the row menu ("…", right-click) holds the notification entries for everyone, named after the channel without `#`: "Als gelesen markieren", then one submenu `BellIcon` "Chat-Benachrichtigungen" ▸ ("Chat notifications") with the levels (radio entries as a text channel's), a separator, `BellOffIcon` "Chat stummschalten" ("Mute chat", a mute until it is lifted; the dialog has the timed ones) or, while muted, "Chat-Stummschaltung aufheben" with the end as its second line, a separator and `GearIcon` "Benachrichtigungseinstellungen…" (GEL-512). After the name a row shows two marks at most, in this order: the `@` of an unread mention, `LIVE`, the draft's pencil, the lock; the others are not drawn but still read out (web `channelRowMarks.ts`, native `channel_sidebar.rs` `trailing_marks`; GEL-512). A click on the row while its chat is unread opens the chat with the page (§2.1). Accessible name: `{name}, {unread text}`.

Participant rows (directly under the channel, sorted by name `localeCompare(…,"de")`, name fallback `Jemand`):

| Part | Spec |
|---|---|
| Row (button) | flex, align center, gap 8, width 100%, height 28 (virtual row 28), padding 0 8 0 36, 13px muted, radius 7; hover bg hover; focus 2px focus outline inset; tooltip `Dein Profil` / `Profil und Lautstärke`; click/right-click → profile dialog. Someone else who is live, for whoever may join (GEL-234): an eye button (26×26) at the row's end on hover and focus, `Zuschauen` / `Zum Kanal` (§8, as the pill's action); a right click, Shift+F10 or a long press opens a menu with it and `Profil und Lautstärke`. On touch only the menu |
| Avatar | 20px, initials 9px 600; speaking ring+glow (§1.5) |
| Name | flex 1, ellipsis; speaking → text colour |
| Speaking | `.speaking-bars` only while speaking, between name and Live: 3 bars 3 wide, gap 2, 12 high, radius 1.5, `--lr-online`; each scales 35 % → 100 % over 0.9 s ease-in-out, alternate, offsets 0 / -0.3 / -0.6 s; reduced motion rests at 50 / 100 / 70 %. Hidden text `spricht` (title too) |
| Live | `LiveIcon 13`, `--lr-live-text` |
| Camera | `CameraIcon 13` muted while the camera is on (v0.25, GEL-165); title `Kamera an` |
| Locally muted | `SpeakerOffIcon 16` muted (others only) |
| Mute state | `HeadsetOffIcon 13` if deafened else `MicOffIcon 13` if muted, danger; title `taub` / `stumm` |

Speaking here = detector && not muted/deafened.

Accessible name (the web's hidden texts in order; native accesskit label): `{name}`, then `spricht`, `Live`, `Kamera an`, `taub` or `stumm` as they apply, joined by `, ` (e.g. `Bob, spricht, Live`).

Channel status (v0.25, GEL-162): between the channel's row and its people, 22px high, text inset 36, `META` muted, one line with an ellipsis, the whole text as its tooltip. Plain text, no keyboard stop. The channel row's menu has "Kanalstatus festlegen" for who sits in the channel (on any device) and, while there is a status, "Kanalstatus entfernen" for them and for who manages channels or moderates members. The dialog "Kanalstatus": one field of at most 100 characters, "Abbrechen" and "Speichern"; saved blank it clears the status.

Busy channels (v0.25, GEL-165): with more than 8 people, and "Teilnehmernamen immer anzeigen" off, one row of the same size and inset stands for the participant rows. With "Teilnehmer nur als Avatare" in the server's menu (v0.31, GEL-182) it does so for any number of people, whatever that setting says; the row then also names them, in the tooltip of each avatar and of `+n`, and in its accessible name after the count (`2 Personen: Ada, Bob`).

| Part | Spec |
|---|---|
| Row (button) | one keyboard stop, the same button in both states; click opens the names below it or folds them again, per channel until the page or app is closed; tooltip `Alle mit Namen anzeigen` / `Als Avatare anzeigen` |
| Avatars | the first 8, 20px, each 14px after the one before, a 2px ring in the row's background between them; who is live first, then the list's order; a speaker's ring and glow lie over the neighbours |
| Rest | `+n`, a pill 20 high, at least 20 wide, 10px 600; has the speaking ring while someone behind it speaks |
| Live | `LiveIcon 13` at the right end while anyone there is live |
| Open | `{n} Personen` and `ChevronIcon 14` pointing up in place of the avatars, the participant rows below |

Accessible name: `{n} Personen`, then `{n} sprechen` and `Live` as they apply (e.g. `12 Personen, 2 sprechen, Live`), with the expanded state. Nothing moves but the speaking glow, which rests with reduced motion.

---

## 8. Go Live flow (desktop app)

1. Click Live (menu → `Live gehen`) → `toggleShare()` (`session.ts:1380-1391`): `sharing = true` at once (button turns red), `startLocalVideo("s")`.
2. `captureVideo("s")` (`localVideo.ts:136-195`): await native features; `nativeGetDisplayMedia` (`native/capture.ts:206-264`): `media_source_screen {options:{type:"any", fps, cursor:true, contentHint:"detail"}}` → source id; poll `media_source_state {source}` every 250 ms while `"pending"` (desktop picker open).
3. State `live` → track (width/height from state); `cancelled` (or `failed` after pending without feature `screen-cancel-distinct`) → silently revert `sharing=false`; other failure → toast `Die Bildschirmaufnahme konnte nicht gestartet werden ({reason}).`
4. If sound wanted (`sharesSourceAudio`): `media_source_app_audio {options:{app}}` ("" = every app but Gelabber) → audio track; failures set notice `unavailable` with reason.
5. Profile ladder: constraints applied; fallback → toast (`STREAM_PROFILE_FALLBACK`).
6. On air: play `liveStart`, `localScreen` set (own Live tile appears), `{op:"sig",t:"p",s:serverId,c:channelId,k:"s"}` (and `k:"sa"` for sound) sent (`sendPub`, `voice/sessionState.ts:415-431`), then produce over the send transport.
7. While live, `media_source_state` polled every 1000 ms; any non-`live` state ends the track → `stopLocalVideo("s")`: plays `liveEnd`, sends `t:"u"` for `s` and `sa`, closes producers (`closeSource`), stops source (`media_source_close`).

Camera: `toggleCamera` → `media_source_camera {options:{width,height,fps,device}}` (falls back to `device:""` unless exact); errors → toast `Die Kamera ist nicht verfügbar.` / `Die Kamera unterstützt das Streamprofil nicht.`; on air `cameraOn`, off `cameraOff`.

Before it goes on air (GEL-170; `voice/CameraPreview.tsx`, native `screens/voice/camera_preview.rs`): with `Vorschau vor dem Einschalten` on, the camera button opens the dialog `Kamera einschalten`: the own picture (16:9, mirrored; until there is one `Die Kamera startet …`), `Nur du siehst dieses Bild. Die anderen sehen es, sobald du die Kamera einschaltest.`, the checkbox `Nicht mehr fragen` (turns the setting off, once confirmed), `Abbrechen` and primary `Kamera einschalten`, which waits for the picture. Nothing reaches the server before it; confirmed, the open capture goes on air as it is. A camera that does not open says why in the picture's place (an alert, the words of a call), and the primary button is `Erneut versuchen`. The dialog closes with the call or the right to use the camera. A camera that comes back after a lost connection does not ask.

## 9. Watch (someone else's Live inside the call)
- Lives are only watched in the call's own room; outside, the room/sidebar/LiveHint only say who is live. `LiveHint` pill in channel headers: `Live` badge + names + `in {channel}` + neutral action `Zuschauen` (joins and watches the Lives there; in that call it watches them) / `Zum Kanal` (in another call: only opens the channel). The live toast has the same button and rule (`voice/LiveHint.tsx`, `voice/watchLive.ts`), and so have the row of who is live in the channel list and their profile (GEL-234, `voice/useWatchLive.ts`). For the own Live, from any other page, the pill's action is `Zum Live`, which opens the call's channel.
- Preview pictures of Lives (GEL-222; `voice/LivePreview.tsx`, `voice/livePreviews.ts`; native `voice/live_preview.rs`, `store/live_previews.rs`): where the sender shows one and the user may join the channel, it stands in the header pill (ui-chat.md), on the overview's Live card in place of the avatar and over the `Live` badge of a person in the channel list (ui-tokens-shell.md §5.7). Loaded only by a place that is about to show it, kept in memory only, gone with the Live and at the latest 120 s after it came; until it is there, and without one, the place looks as before. Decoration: screen readers get nothing from it.
- Once the media connection is up, `sourceWatchSupported = true` (`session.ts:1590`). A Live tile then shows the `Zuschauen` overlay until the user watches; `toggleSourceWatch(uid,"s")` (`session.ts:1426-1447`) flips local state and sends seat request `"w" {u, k:"s", on}`; turning off drops the remote stream and its sound. Subscriptions are re-sent after reconnects (`session.ts:1591-1595`).
- `Neue Lives automatisch ansehen` (GEL-222, video settings, off by default; `voice/autoWatch.ts`, native `call/src/auto_watch.rs`): a Live of someone else that starts while this device is in the call is watched without a press, its sound under the usual settings. Not the Lives that ran before the join, nor those a reconnect says again. At most 4 at once are watched this way; those the user chose do not count. One stopped by hand stays stopped until it ends; an owner back within 10 s still has the Live from before.
- Joining the channel left last watches the Lives again that were watched there (GEL-222; `voice/leftCall.ts`, native `call/src/left_call.rs`), as far as they still run: the same Live is one that began at the same time (`ls` of the roster). `Zuschauen` adds its Lives to them. Only the last call is kept, in memory, until the page or app closes or the account signs out.
- While any watched Live plays, the call bar shows the stream-sound button (§5.3 #5) and the focused tile its mute action.
- Floating view (GEL-147; `voice/FloatingLiveHost.tsx`, `voice/FloatingLive.tsx`, `voice/floatingLivePart.ts`, `voice/floatingLive.ts`, `voice/floating.css`; native `screens/voice/floating.rs`): while the call's own page is not on screen, the Live that plays here stays in view in a corner of the app. Which one: the Lives of others that are watched, in the order they went live; the one the viewer stepped to in the view wins, then the one pinned on the stage. The own Live does not float (the call bar says it runs). Box: small `clamp(240px, 30vw, 360px)` or large `clamp(240px, 50vw, 640px)` wide, the room capping either; bg elevated, border 1 border, radius lg, shadow 2, padding 3, gap 3; a 32 px bar: icon button 28 px `Zurück zu {channel}` (`Zurück zum Anruf` while the channel's name is unknown) with a left arrow, then whose Live it is, the bar's strongest words (the `Live` badge of the header's pill, 18 px, and the name in ui 600 text, cut with `…`), with several Lives the step (`Vorheriges Live`, `n/total` in meta muted, `Nächstes Live`; the group named `Live n von total`), the free space with a grip mark (two rows of three 2 px dots, 4 px apart, muted), then icon buttons 28 px `Position und Größe` (move icon) and `Ausblenden` (minimize icon, tooltip `Bild ausblenden, der Ton läuft weiter`). The view is the region `Live von {name} in der schwebenden Ansicht`. `Position und Größe` opens a menu of radio items: `Oben links`, `Oben rechts`, `Unten links`, `Unten rechts`, a separator, `Klein`, `Groß`. Under the bar the tile of §4 without a caption (the bar says whose Live it is), without pin, large view and `Weitere Aktionen`; its actions `Ton und Bild`, `Nicht mehr zuschauen` and `Ton aus` sit at its bottom right, away from `Ausblenden`, the same in both clients. A press on the picture goes back to the call; there is no double click to fullscreen there. The bar between its buttons drags the view (on the web also the label and the picture, past 4 px); dropped, it snaps to the nearest corner. A move or a new size is said to screen readers (`Verschoben: {corner}`, `Größe: {size}`; natively a status node). Motion: the view comes in rising 8 px and fading in over 180 ms (`--lr-dur`), glides from where it was to a new corner or size (also from where a drag let go) over 180 ms, and on `Ausblenden` plays its way out over 130 ms before it goes; under less motion all three are at once. Corner and size are kept per device (`localStorage["gelabber.liveFloat.corner"]` and `["gelabber.liveFloat.size"]`, native `liveFloatCorner` and `liveFloatSize` in the device settings; default `top-right`, `small`). Room: the page column, 16 px in from its sides, 12 px under the 52 px header (on the web under the unread bar while it shows; in a top corner, in both clients, under the new messages' toasts while they show) and 12 px above the typing line, which the toasts' room lies under (without a composer: above the toasts over the call bar); a room too low makes the picture lower, the bar stays. In a bottom corner `Zur neuesten Nachricht` centres in the list's width beside the view. The web composer's attach menu (touch screens) opens over the view. `Ausblenden` hides the picture and keeps the watch and its sound, for that Live: other pages and the call's page keep it hidden, the next Live shows; `Bild einblenden` brings it back from the header's Live pill (narrow: the Live banner) and from the call bar's stream sound popover. `Live auf anderen Seiten` in the voice settings (output; `liveFloat`) turns the view off. A Live that ends while the view shows it says so in an info toast, `Live von {name} ist beendet` (not when the viewer hid it, went back to the call, left the call or stopped watching a Live that still runs). The view's room also starts, in the top right corner, under a voice channel's chat preview card, and on a settings page with unsaved changes ends 12 px above the "unsaved changes" bar wherever it stands, stuck to the bottom of a long form or higher up under a short one (web: measured, `--live-float-save-bar`; an anchor does not reach into the page's scroll container). When the view goes with the focus in it (hidden, back to the call, the Live ending), the web gives the focus to the page (`#workspace-content`), natively the page's composer. Narrow web layout (≤ 800 px): the view docks as a strip under the header in the Live banner's place (picture 96×54, `Live` badge and name, the step, icon buttons `Zurück zu {channel}` and `Ausblenden`); the page keeps room for it under its header. No view on the call's own page (the stage shows the picture) nor for a Live in a window of its own. The picture is the call's one stream: the same `MediaStream` on a second `<video>` only while the stage is unmounted; natively the call's one decoded frame per `VideoKey`, with one size request: while the view shows a Live, the page's tiles of that Live (the overview's card) ask for nothing (`video::prefer`), and in the pass the view stops the tile that gave way has its size asked for (`video::unprefer`).

### 9.1 Calls in DMs and groups (v0.32, GEL-322; `dms/ConversationCall.tsx`, `voice/callPlace.ts`, `voice/callRing.ts`, `voice/ring.ts`; native `screens/voice/conversation.rs`, `store/rings.rs`)

The conversation is the call's server and channel (protocol-gateway §5.2.6). The clients give it a server's shape with one voice channel and draw it with the stage, call bar and floating view of a voice channel.

- **Header:** `Anrufen` (`PhoneIcon` 18, `.lr-header-icon`) after the bell, before the profile or group buttons; natively after the search. Not without `callable`, for someone the user blocks, or while a call runs.
- **Someone else's call:** under the header a notice `Anruf läuft · {n} Personen` with `Beitreten`.
- **In the call:** the stage with the messages beside it, as in a voice channel (§2.1); the chat starts open. No room view, status, invite, `Leute holen` or moderation. A tile says `Im Anruf`.
- **Whom it rings,** for the caller, under the people: avatar, name and `Klingelt …`, then `Keine Antwort`, or `Abgelehnt`, or `Gerade erst angerufen` (not rung again within two minutes). Whoever joins is on the stage instead.
- **Incoming call:** a card with the notices, wherever the user is in the app: the group's name, `{name} ruft an`, `Annehmen`, `Ablehnen`. It stays 30 s, or until another device answers or the call ends. The message sound repeats every 6 s; with `q` it comes silently. Without the focus on the window also a system notification. It takes the keyboard focus only when nothing else has it.
- **Switching:** to or from a conversation's call the client asks `Anruf wechseln?` with `Du verlässt damit den laufenden Anruf ({name}).` and `Wechseln`. Between two voice channels nothing is asked, as before.
- **Closed** by a block or after leaving the group: `Du bist nicht mehr im Anruf.`
- **Line after the call** (`system.kind` `call`): `Anruf von {name} · 12 Min.`, `Verpasster Anruf von {name}`; to the caller `Du hast angerufen · 12 Min.`, `Du hast angerufen · keine Antwort`. Hours and minutes, seconds only under a minute.
- The call shortcut (GEL-210) and the call bar's name open the conversation.

## 10. Call sounds (`voice/callSounds.ts`, `voice/callSoundSynth.ts`)

Cues are synthesised (no files): port `callSoundSynth.ts` (`renderCue(name, rate)`: seeded voices, 1.6 s canvas, room reverb mix .12, normalise to `CUE_LEVELS`, trim tail <0.002, 20 ms fade). Rate 48 kHz for camera cues, 24 kHz otherwise. Playback volume = `callSoundVolume * min(1, outputVolume)`; one cue at a time (a new one cuts the previous). Plays only if `callSounds && callSoundVolume>0 && outputVolume>0` and the cue's group is on (`callSoundGroups`, all on by default; natively `SoundGroups`). While deafened, "remote" cues are suppressed.

Groups (`voice/callSoundGroups.ts`, native `SoundGroup`): `presence` `Kommen und Gehen` (joinSelf, joinOther, leaveSelf, leaveOther), `controls` `Eigene Schalter` (muteSelf, unmuteSelf, deafen, undeafen, cameraOn, cameraOff), `otherMute` `Andere schalten stumm` (muteOther, unmuteOther), `live` `Live` (liveStart, liveEnd), `viewers` `Zuschauer` (viewerJoin, viewerLeave), `ptt` `Push-to-Talk` (pttOn, pttOff). Messages and the notice of a Live elsewhere are in none.

| Cue | Peak | Trigger | Remote? | Source |
|---|---|---|---|---|
| `joinSelf` | .34 | own join echo `j` for a new channel | yes | `session.ts:410-418` |
| `joinOther` | .26 | `j` from someone else not already present, not replay | yes | `session.ts:403-406` |
| `leaveOther` | .24 | `l` from a present participant | yes | `session.ts:433` |
| `leaveSelf` | .32 | `leaveVoice()` after a confirmed join, not when deafened | (plays) | `session.ts:1285` |
| `muteSelf` / `unmuteSelf` | .30 | `toggleMute` | no | `session.ts:1326` |
| `muteOther` / `unmuteOther` | .14 | `m` flag change of a peer settled ≥2000 ms | yes | `session.ts:441-451` |
| `deafen` / `undeafen` | .30 | `toggleDeafen` | no | `session.ts:1354` |
| `liveStart` / `liveEnd` | .32/.26 | own Live on air/off (`localVideo.ts:475,512`); others' `p`/`u` of `s` (start only if settled) | own no / others yes | `session.ts:458-464` |
| `cameraOn` / `cameraOff` | .24/.22 | own camera on air/off | no | `localVideo.ts:475,512` |
| `message` | .18 | message notification (own switch `messageSound`) | — | `useMessageToasts.ts:297` |
| `liveStart` via message player | | someone went live elsewhere (`useLiveNotices.ts:116`) | | |
| `viewerJoin` / `viewerLeave` | .18/.15 | someone starts/stops watching the own Live (`w`, or `l` of a viewer); not from a replay, at most one every 2000 ms, the first of several | yes | `watchers.ts` `LiveViewers` |
| `pttOn` / `pttOff` | .12 | the push-to-talk key opens/closes the own microphone: at the press and at the release, not after the release delay; silent while muted | no | `pushToTalk.ts` `onPushToTalkKey` |

Desktop: cues play on the output device chosen for calls, in a call through its own output.

## 11. Voice signalling used by this UI (gateway WebSocket, `op:"sig"`)
Sent: `{op:"sig",t:"j",s,c}` join; `t:"l"` leave; `t:"m"|"d", on` mute/deafen; `t:"p"|"u", k:"v"|"s"|"sa"` publish/unpublish (`sessionState.ts:415-431`); `t:"w", o, k:"s", on` watch a Live (#521); `t:"q", r` what limits the own Live (GEL-226). Received in room: `j`, `l`, `m`(on), `p`/`u`(k), `w`(the watcher's full set of owners), `q`(r). Media seat requests: `"j" {tk, v}` → router caps; `"w" {u,k,on}` (`k:"s"` watches a Live; `k:"v"` with `on:false` hides a camera, GEL-180); mediasoup requests `capabilities`, `closeProducer`, `closeTransport`, `restartIce`, `consumerReady`, `consumerFailed` (`mediasoupConnection.ts`). Full protocol belongs to the protocol spec.

---

## 12. Native media core: commands the web client calls (the egui app calls `desktop/core` directly)

The page invokes Tauri commands (`voice/native/bridge.ts:53-58`); each was a thin wrapper in `desktop/app/src/media.rs` (the Tauri app, removed in 0.9; see git history) over `gelabber_media_core` (`desktop/core`). Handles are `u64` registry keys in the app; the egui app can hold the core objects directly. "Channel" = an ordered event callback.

| Command | Args (JSON names) | Returns | Core call (`desktop/app/src/media.rs`) | Web caller |
|---|---|---|---|---|
| `media_info` | — | `{abi, version, platform, features[], videoCodecs}`; features on Linux/Windows: `screen, camera, app-audio, app-audio-excludes-self, video-frames, vp9-svc` + `h264-hardware`, `av1-hardware`, `av1-hardware-decode` from codecs | `video_codecs()` `:545-570` | `native/features.ts:146` |
| `media_audio_devices` | — | `{inputs:[{id,name}], outputs:[…], input, output}` | `engine.audio_devices()` `:572` | `native/capture.ts:21` |
| `media_video_devices` | — | `[{id,name}]` | `engine.video_devices()` `:733` | `capture.ts:22` |
| `media_audio_configure` | `options: {input?: id}` / `{output?: id}` / `{inputGain?: n}` | — | `engine.configure_audio` `:577` | `capture.ts:41,45,347`; `tracks.ts:190` |
| `media_audio_levels` | — | `{input, processed, clipping, blocks}` (0..100 meters) | `engine.audio_levels()` `:582` | `microphoneTest.ts:79`; `speaking.ts:263` (own speaking: `processed / NATIVE_METER_SCALE`, only if `blocks` moved) |
| `media_audio_monitor` | `options: {processingMode, inputGain}` to start, `null` to stop | — | `engine.monitor_audio` `:589` | `microphoneTest.ts:50,59` |
| `media_audio_apps` | — | `[{id,name,streams}]` | `engine.audio_apps()` `:717` | `capture.ts:151` |
| `media_source_microphone` | `options: {processingMode, echoCancellation, noiseSuppression, autoGainControl, inputGain}` | source id | `Source::microphone` `:698` | `capture.ts:306` |
| `media_source_camera` | `options: {width, height, fps, device}` | source id | `Source::camera` `:741` | `capture.ts:100,110` |
| `media_source_screen` | `options: {type:"any", fps, cursor:true, contentHint:"detail"}` | source id (opens desktop picker) | `Source::screen` `:708` | `capture.ts:210` |
| `media_source_app_audio` | `options: {app}` | source id | `Source::app_audio` `:724` | `capture.ts:164` |
| `media_source_state` | `source` | `{state:"pending"|"live"|"cancelled"|"ended"|"failed", width?, height?, streams?}` | `source.state()` `:749` | `capture.ts:119,175,217,245` |
| `media_source_set_enabled` | `source, enabled` | — | `source.set_enabled` `:754` | `tracks.ts:59` (track.enabled) |
| `media_source_close` | `source` | — | `close_source` `:767` | `tracks.ts:112`, `capture.ts:223,227` |
| `media_device_load` | `capabilities` (router RTP caps) | `{device, rtpCapabilities, canProduce:{audio,video}}` | `Device::new(engine).load` `:618` | `native/device.ts:500` |
| `media_device_close` | `device` | — | `:634` | `device.ts:539` |
| `media_transport_create` | `device, direction:"send"|"recv", options:{id, iceParameters, iceCandidates, dtlsParameters, iceServers?, iceTransportPolicy?}, events: Channel` | `{transport, id}`; events `{type:"connect",request,dtlsParameters}`, `{type:"produce",request,kind,rtpParameters,appData}`, `{type:"connectionstatechange",state}` | `open_transport` `:644` | `device.ts:260` |
| `media_transport_respond` | `transport, request, result? | error?` (exactly one; produce result `{id}`) | — | `transport.answer` `:659` | `device.ts:284` |
| `media_transport_restart_ice` | `transport, iceParameters` | — | `:676` | `device.ts:465` |
| `media_transport_stats` | `transport` | RTC stats array | `:686` | `device.ts:473` |
| `media_transport_close` | `transport` | — | `:692` | `device.ts:270,481` |
| `media_produce` | `transport, source, options:{codec? (mimeType), encodings?:[{scaleResolutionDownBy?, scalabilityMode?, maxBitrate?, maxFramerate?, active?}], codecOptions?}` | `{producer, id, rtpParameters}` | `transport.produce` `:772` | `device.ts:375` |
| `media_producer_pause` | `producer, paused` | — | `:797` | `device.ts:113` |
| `media_producer_replace_source` | `producer, source` | — | `:808` | `device.ts:140` |
| `media_producer_parameters` | `producer` | `{encodings[], transactionId?}` | `:826` | `device.ts:106` |
| `media_producer_set_parameters` | `producer, parameters:{encodings}` | — | `:833` | `device.ts:93` |
| `media_producer_stats` | `producer` | stats array | `:850` | `device.ts:148` |
| `media_producer_close` | `producer` | — | `:856` | `device.ts:155` |
| `media_consume` | `transport, params:{id, producerId, kind, rtpParameters}` | `{consumer, id}`; audio starts at volume 0 | `transport.consume` + `set_volume(0)` `:872` | `device.ts:435` |
| `media_consumer_pause` | `consumer, paused` | — | `:900` | `device.ts:184` |
| `media_consumer_set_volume` | `consumer, volume` (0..2) | — | `:912` | `tracks.ts:279` (element volume = output × per-user × mute) |
| `media_consumer_stats` | `consumer` | `{rtc?:[], audioLevel?, samplesPlayed?}` | `:923` | `device.ts:198,207` (remote speaking via `audioLevel`) |
| `media_consumer_close` | `consumer` | — | `:1052` | `device.ts:221` |
| `media_view_open` | `consumer? | source?` (exactly one), `maxWidth?, maxHeight?, maxFps?` (physical px; default 1280x720) | `{view}` | `frames.open` `:1110` | `native/videoFeed.ts:323` |
| `media_view_configure` | `view, maxWidth, maxHeight, maxFps?` | — | `:1130` | `videoFeed.ts:525` |
| `media_view_frame` | `view, after?` (last seq) | binary packet "GFR1": 32-byte LE header (magic u32 = `0x31524647`, header len u16 @4 (planes start there; may be >32), max side 16384, chroma planes `((w+1)>>1) x ((h+1)>>1)`, format u8 @6 = 0 I420, flags u8 @7: bit0 BT.709, bits1-2 rotation/90, width u32 @8, height u32 @12, seq u32 @16, timestamp µs i64 @24) + Y, U, V planes (limited range) | `view.pull` `:1148` | `videoFeed.ts:359`; parse `native/frames.ts:35-75` |
| `media_view_close` | `view` | — | `:1170` | `videoFeed.ts:549,553` |
| `media_viewer_open` | `consumer, title:"{label} – Gelabber", events: Channel` (`{type:"height",height}`, `{type:"closed"}`) | — | `Viewer::open` `:1021` | `native/viewer.ts:88` |
| `media_viewer_close` | `consumer` | — | `:1047` | `viewer.ts:101` |
| `ptt_bind` / `ptt_unbind` | `key` (KeyboardEvent.code or `Mouse4/5`), `events` (`{type:"bound",trigger}`, …) | — | global PTT hook (not media) | `voice/pushToTalk.ts:169,198` |

Notes for egui: limited-quality fallback (320x180 @15 fps, `videoFeed.ts:61`) is a webview transport issue and does not apply when drawing core frames directly; frame conversion matrices BT.601 `[1.402, .3441, .7141, 1.772]`, BT.709 `[1.5748, .1873, .4681, 1.8556]`, luma scale 255/219, chroma 255/224 (`frames.ts:78-81`) — or upload I420 to a wgpu texture and convert in a shader. Request view size = drawn tile size in physical pixels (HiDPI aware).

## 13. Strings (verbatim, not listed above)
`Bühne` (stage aria), `Ohne Kamera`, `Teilnehmer im Sprachkanal`, `Übertragungen`, `Ansicht`, `Profil von {name}`, `Optionen für {name}`, `Profil ansehen`, `Lokale Lautstärke` (volume chip title), `Lokal stummgeschaltet`, `Vollbild: {label}`, `Steuerung: {label}`, `Live-Ton-Lautstärke`, `Live-Ton wieder einschalten`, `Lautstärke dieses Lives`, `Keine Vorschau in der Desktop-App.`, `Im Fenster ansehen`, `Video wird geladen …`, `Hinweis schließen`, `Aktive Medien`, `Im Anruf`, `Verbindung`, `Du sendest`, `Du empfängst`, `Pegel, den die anderen hören`, `Zum Sprechen gedrückt halten` / `Du sprichst` (touch PTT), VoiceStateIcons titles `Taub in {channel}`, `Stumm in {channel}`, `In {channel}`.

## 14. Icon geometry (`components/Icons.tsx`, 24-unit viewBox, stroke 2 round)

| Icon (line) | SVG |
|---|---|
| SpeakerIcon (29) | `M11 5 6 9H3v6h3l5 4V5Z` · `M15.5 8.5a5 5 0 0 1 0 7M18.5 5.5a9 9 0 0 1 0 13` |
| SpeakerOffIcon (273) | `M11 5 6 9H3v6h3l5 4V5Z` · `m22 9-6 6M16 9l6 6` |
| MicIcon (97) | `M12 3a3 3 0 0 1 3 3v6a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3Z` · `M19 10v1a7 7 0 0 1-14 0v-1M12 18v3` |
| MicOffIcon (106) | `M9 9v0a3 3 0 0 0 3 3m3-3V6a3 3 0 0 0-4.4-2.6` · `M19 10v1a7 7 0 0 1-9.9 6.4M5 10v1a7 7 0 0 0 4 6.3M12 18v3M4 4l16 16` |
| HeadsetIcon (115) | `M4 14v-2a8 8 0 0 1 16 0v2` · `M4 14a2 2 0 0 0-2 2v1a2 2 0 0 0 2 2h1v-5H4Z` · `M20 14a2 2 0 0 1 2 2v1a2 2 0 0 1-2 2h-1v-5h1Z` |
| HeadsetOffIcon (125) | `M4 14v-2a8 8 0 0 1 12.5-6.6M20 11v3` · `M4 14a2 2 0 0 0-2 2v1a2 2 0 0 0 2 2h1v-5H4Z` · `M20 14h-1v2.5M4 4l16 16` |
| CameraIcon (164) | `M15 9 22 6v12l-7-3` · rect x2 y7 w13 h10 rx2 |
| CameraOffIcon (173) | `M15 9 22 6v12l-7-3M4 4l16 16` · rect x2 y7 w13 h10 rx2 |
| LiveIcon (155) | filled circle cx12 cy12 r3 (no stroke) · `M5 12a7 7 0 0 1 2-4.9M19 12a7 7 0 0 0-2-4.9M8.5 7.5a9 9 0 0 1 7 0M8.5 16.5a9 9 0 0 0 7 0` |
| ChevronIcon (182) | `m6 9 6 6 6-6` |
| ExpandIcon (198) | `M15 3h6v6M9 21H3v-6M21 3l-7 7M3 21l7-7` |
| CollapseIcon (206) | `M21 9h-6V3M3 15h6v6M15 9l6-6M9 15l-6 6` |
| CloseIcon (240) | `M6 6l12 12M18 6 6 18` |
| HangUpIcon (248) | `M3 14.5c5.5-5 12.5-5 18 0l-2.5 2.5-3.5-1.5v-2.5c-2-.7-4-.7-6 0v2.5L5.5 17Z` |
| SignalIcon (256) | `M5 19v-3M10 19v-7M15 19V8M20 19V5` |
| GridIcon (304) | 4 rects: (3,3,8,8,rx1.5) (13,3) (3,13) (13,13) |
| FocusIcon (316) | rect 3,3,18x12 rx1.5; rects 3,17 / 9.5,17 / 16,17 each 5x4 rx1 |
| TheaterIcon (328) | `M8 3H5a2 2 0 0 0-2 2v3M21 8V5a2 2 0 0 0-2-2h-3M3 16v3a2 2 0 0 0 2 2h3M16 21h3a2 2 0 0 0 2-2v-3` |
| TheaterExitIcon (337) | `M8 3v3a2 2 0 0 1-2 2H3M21 8h-3a2 2 0 0 1-2-2V3M3 16h3a2 2 0 0 1 2 2v3M16 21v-3a2 2 0 0 1 2-2h3` |
| MoreIcon (390) | circles r1 at (5,12) (12,12) (19,12) |
| PinIcon (409) | `M12 17v5M9 3h6l-1 6 4 4v2H6v-2l4-4Z` |
| WarningIcon (425) | `M10.3 3.9 2.4 17.6A2 2 0 0 0 4.1 20.6h15.8a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z` · `M12 9v4M12 17h.01` |
| EyeOffIcon (452) | `M9.9 5.2A9.7 9.7 0 0 1 12 5c6.4 0 10 7 10 7a17 17 0 0 1-2.6 3.5M6.6 6.6C3.9 8.3 2 12 2 12s3.6 7 10 7a9.6 9.6 0 0 0 5.4-1.6` · `M9.9 9.9a3 3 0 0 0 4.2 4.2M3 3l18 18` |
| GearIcon (46) | circle cx12 cy12 r3 · `M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1Z` |

## 15. Known gaps / judgement calls
- Diagnose tab (`VoiceDiagnostics.tsx`) only outlined (§6.5).
- Text widths depend on Inter shaping; no per-glyph metrics given.
- Call-bar speaking avatar ring: cascade order makes the 2px ring panel-coloured with the green glow on top; verify against a screenshot.
- Select, Switch, RadioCard, Checkbox, Button primitives are referenced by variant only (`components/ui/ui.css`); their full spec belongs to the UI-primitives spec.
- Mobile/touch variants (≤640, `pointer:coarse`) are noted but not specified for the desktop app.
- Review pass (checked against source): all §1.1 token hexes for both presets were recomputed with the real `fixContrast` + `themeVariables`; every §3.3 rect was recomputed with the real `stage.ts`; derived composites in §1.1 were recomputed by hand. All matched. The corrections from this pass are in §2 (≤1130 member drawer), §3.5 (strip person colours and ring, "(du)" weight), §3.6, §3.7 (Kino label weight, focus actions hover), §5.2–5.3 (people tooltip, compact signal bars, mic problem popover, notices, focus rings), §6.1–6.2, §8, §12 (frame magic) and §14 (gear path).
