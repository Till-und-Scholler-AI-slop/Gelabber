# Spec: auth, settings, overview, DMs, dialogs, overlays (egui port)

Area: `ui-auth-settings-dialogs`. Source of truth: `web/src` on branch `claude/native-foundation`.
All paths below are relative to `web/src/`. `file:N` = line N, `file:N-M` = range.

The desktop app goes its own way in these places since v0.34 (GEL-917); the
sections below describe the web client there:

- §3.3: the account in two steps, first e-mail and password, then name and
  username (`screens/auth/register.rs`).
- §3.7: signed in, an invite link opens "Server beitreten" over the current
  page, with the server under the field (`screens/shell/join.rs`); only
  without a session it has a page.
- §4.1: "Wie heißt dein Server?" with a suggested name; "Erstellen und
  betreten" leads into the new server's room (`screens/shell/home.rs`).
- §4.2: the first steps are the room with the own seat, the way in and the
  invite link (`screens/shell/first_steps.rs`); no invite dialog opens by
  itself.
- `/d/friends` is "Leute": requests, who is in a call, online and offline in
  one list, "Freund hinzufügen" as a dialog (`screens/shell/friends.rs`,
  `add_friend.rs`).
- §5.1 to §5.3: rows with labels alone, a name and one word for the layout
  with "Freunde" chosen first; the picture is set in the server settings.
- §3: links and the invite banner in the text's own colours, sizes from
  `text.rs`; the card glides to another height (`screens/auth/layout.rs`).

Reading rules for implementers

- **px are CSS px at Textgröße "Normal" (zoom 1, the default).** The whole page is `zoom: var(--lr-ui-scale)` (`index.css`): eight steps 0.75, 0.9, Normal 1, 1.125, 1.25, 1.5, 1.75 and 2 (`interface/preferences.ts`). The size drawn is the largest step up to the chosen one that leaves the window at least 320 px wide at that zoom; steps up to 1.25 are never limited (GEL-259). In egui: set the zoom factor to the drawn step; never scale individual widgets. Widths in points are at the drawn size: a window 1280 px wide at 2 is 640 points wide.
- **Box model:** Tailwind preflight → every element `box-sizing: border-box`; headings/paragraphs/lists have margin 0 and inherit font size/weight; `strong`/`b` = weight 700; `html` font-size 16px, `line-height: 1.5` default; lists unstyled.
- **Font:** `"Gelabber Inter"` = Inter 4.1 variable (files `fonts/InterVariable-latin.woff2`, `-latin-ext`, `-Italic-latin`; `index.css:46-78`), antialiased, `font-synthesis: none`. Theme style `terminal` swaps to `ui-monospace, "Cascadia Code", monospace` (`theme/model.ts:370-373`). Default presets are style `clear` → Inter.
- **Line height** given as CSS multiplier; px line box = size × multiplier (e.g. 13px/1.35 = 17.55px).
- Viewport facts used for computed values: rail 64px + sidebar 224px = 288px navigation (`index.css` `:root --lr-rail-width/--lr-sidebar-width`); member list 248px (shown inline only on server overview/channel pages, viewport > 1130px). At **1280×800** main column = 992px (no member list) / 744px (with member list). At **1600×900** main = 1312px / 1064px.
- Breakpoints that matter in this area (all `max-width` unless noted): 1180 (themes layout), 1130 (member list becomes drawer), 800 (navigation drawer, phone), 640/639 (modal → bottom sheet, settings padding), 600 (welcome), 480 (auth card padding, invite panel), 420; `pointer: coarse` (44px targets). **Both 1280 and 1600 are above every one of them** at Normal, so the desktop layout applies everywhere; phone variants are noted only briefly. At a larger text size they apply to the drawn width.
- Desktop app in a narrow window (GEL-259; native `layout.rs`): up to 800 points the channel list is folded to the rail, up to 1130 the member list takes no column beside the page. Their buttons open them for now, one at a time: the channel list over the dimmed page (a click on the page closes it), the member list over the page's end under its header, so its button stays in view. Another page closes either. The user's own choice for a wider window is not changed and comes back once the window is wider. Where a third of the settings column is under 150, the Sprache and Farbschema cards stack one per row; a header's title is cut short with "…" before the close button.

---

## 0. Theme tokens (resolved)

Source: `theme/model.ts:187-391` (`derivedColors`, `themeVariables`), presets `theme/presets.ts:5-21` + `theme/defaults.json`, `fixContrast` applied (`presets.ts:227`, no change for these two). Values below were computed by running `themeVariables(fixContrast(preset))` — they are exact.

Default theme preference is **"dark"** when nothing stored (`theme/theme.ts:11-27`). Built-in ids: `system`, `dark` ("Gelabber Dunkel"), `light` ("Gelabber Hell"), `light-dark-sidebars` ("Gelabber Hell mit dunklen Seitenleisten"), `high-contrast-light` ("Hoher Kontrast hell") and `high-contrast-dark` ("Hoher Kontrast dunkel", both v0.32, GEL-248; ui-tokens-shell.md §1.1), plus 12 palettes (catppuccin … ristretto, `presets.ts:22-225`).

### 0.1 Colour roles

| CSS var | Role | Dark (`Gelabber Dunkel`) | Light (`Gelabber Hell`) |
|---|---|---|---|
| `--lr-bg` | page background, input background | `#17191a` | `#f8f5f0` |
| `--lr-panel` | sidebars, cards | `#1d2021` | `#f4f0e9` |
| `--lr-surface` | secondary button fill, list fills | `#272b2d` | `#ece7df` |
| `--lr-rail` | server rail edge colour | `#131617` | `#eee9e1` |
| `--lr-elevated` | modals, popovers, toasts | `#252829` | `#fcfbf9` |
| `--lr-text` | primary text | `#eef0ee` | `#252829` |
| `--lr-muted` | secondary text | `#a4abb1` | `#5c646b` |
| `--lr-subtle` | tertiary text, disabled text, placeholders | `#93989b` | `#616467` |
| `--lr-border` | hairlines | `#2c3032` | `#dcd6cc` |
| `--lr-border-strong` | input/control borders | `#717475` | `#86837e` |
| `--lr-accent` | fills (primary button, switch on, markers) | `#f3b752` | `#e8a638` |
| `--lr-accent-ink` | text on accent | `#111111` | `#111111` |
| `--lr-accent-text` | accent-coloured text/icons/links | `#f3b752` | `#836026` |
| `--lr-focus` | focus ring / focused border | `#f3b752` | `#836026` |
| `--lr-hover` | hover fill | `#2e3131` | `#e3e0da` |
| `--lr-selected` | selected fill | `#443b2a` | `#f2e3c9` |
| `--lr-online` | online dot, speaking | `#85d69b` | `#287a45` |
| `--lr-online-text` | success text | `#85d69b` | `#277643` |
| `--lr-warning` | away dot, caps-lock hint | `#d8a657` | `#a27e44` |
| `--lr-danger` | error text, danger outline | `#f39b98` | `#a12b29` |
| `--lr-danger-bg` | danger fill | `#8f302d` | `#b33b38` |
| `--lr-on-danger` | text on danger fill | `#ffffff` | `#ffffff` |
| `--lr-backdrop` | modal backdrop | `rgb(9 12 13 / .72)` | `rgb(37 40 41 / .45)` |
| `--lr-tile-1…8` | server/avatar initials tints | `#634336 #635636 #4e6336 #366349 #365d63 #364963 #433663 #633653` | `#ead2c8 #eae0c8 #daeac8 #c8ead6 #c8e5ea #c8d6ea #d2c8ea #eac8dd` |

Derived mixes used below (computed, sRGB `color-mix`, alpha composited on the stated surface):

| Use | Dark | Light |
|---|---|---|
| Primary button hover (`filter: brightness(1.07)` on accent) | `#ffc458` | `#f8b23c` |
| Danger button hover (`brightness(1.1)`) | `#9d3532` | `#c5413e` |
| `.lr-primary` hover (`brightness(1.08)`) | `#ffc659` | `#fbb33c` |
| Form error / load error fill: danger-bg 18% on panel | `#322323` | `#e8cfc9` |
| … same on page bg (welcome error) | `#2d1d1d` | `#ecd4cf` |
| … same on elevated (inside modal) | `#38292a` | `#efd8d6` |
| Danger-outline hover: danger-bg 14% on bg / on elevated | `#281c1d` / `#34292a` | `#eedbd6` / `#f2e0de` |
| Invite banner: accent 14% + panel 86% | `#3b3528` | `#f2e6d0` |
| Accent badge: accent 16% on bg / panel / elevated | `#3a3223` / `#3f3829` / `#463f30` | `#f5e8d3` / `#f2e4cd` / `#f9edda` |
| Profile-card default banner: accent 65% + panel 35% | `#a88241` | `#ecc076` |
| Range track (text 18%) on bg / panel / elevated | `#3e4040` / `#434546` / `#494c4c` | `#d2d0cc` / `#cfccc6` / `#d5d5d4` |
| "Verbunden" pill: online 14% on bg | `#26332c` | `#dbe4d8` |
| Source-audio warning text: warning 70% + text 30% | `#dfbc84` | `#7d643c` |
| Backdrop composited over page bg (for SSIM reference) | `#0d1011` | `#999996` |

### 0.2 Radii, shadows (`theme/model.ts:290-294, 374-389`)

Style `clear` (both defaults): `xs 3px · sm 5px · md 7px · lg 10px · xl 14px`; `--lr-radius` = 7px, `--lr-radius-small` = 5px, `--lr-radius-full` 999px. (Style `soft`: 6/8/12/16/20; `terminal`: 1/2/2/2/3.)

| Shadow | Dark | Light |
|---|---|---|
| `--lr-shadow-1` (popover, menus) | `0 8px 24px rgba(0,0,0,.32)` | `0 8px 24px rgba(60,45,20,.12)` |
| `--lr-shadow-2` (modal, toast, sticky bars) | `0 18px 48px rgba(0,0,0,.5)` | `0 18px 48px rgba(60,45,20,.18)` |
| `--lr-shadow-card` | none (soft style: `0 6px 22px #00000012`) | none |

### 0.3 Type scale (`index.css:96-105`) — `weight size/line-height`

| Token | Value |
|---|---|
| `--lr-type-caps` | 600 11px/1.3 (always with `letter-spacing: .06em; text-transform: uppercase` where used) |
| `--lr-type-meta` | 400 12px/1.4 |
| `--lr-type-ui` | 500 13px/1.35 |
| `--lr-type-body` | 400 14px/1.5 |
| `--lr-type-title-sm` | 600 16px/1.3 |
| `--lr-type-title` | 600 20px/1.25 |
| `--lr-type-page` | 700 28px/1.15 |
| `--lr-type-hero` | 700 `clamp(28px, 3vw, 36px)`/1.1 → **36px at 1280 and 1600** (3vw = 38.4/48 → clamped). Becomes <36 only below 1200px viewport. |

Spacing grid (`index.css:110-120`): 2,4,6,8,12,16,20,24,32,40. Control heights: xs 28, sm 32, md 36 (all 44 under `pointer: coarse`). Header line: 52px (`--lr-header-height`). Motion: micro 100ms, fast 120ms, standard 180ms, large 240ms, exit 130ms, large-exit 170ms; ease `cubic-bezier(.2,.8,.2,1)`, standard `cubic-bezier(.2,0,0,1)`, exit `cubic-bezier(.4,0,1,1)`; press scale .97 (all 0/1 with reduced motion).

### 0.4 Global focus ring (`index.css:235-240`)

Any focused button/link/input/select/summary (keyboard focus; text inputs always): `outline 2px solid --lr-focus`, `outline-offset 2px`, plus `box-shadow 0 0 0 2px --lr-bg` (a page-coloured 2px gap). Exceptions noted per component (`outline-offset:-2px` on list rows/tabs/disclosure summaries; `h1/h2` headings that receive programmatic focus have no outline).

### 0.5 Icons (`components/Icons.tsx:5-19`)

All icons: 24×24 viewBox drawn at `size` px (default 16), `fill none`, `stroke currentColor`, `stroke-width 2`, round caps/joins. Names used in this area: `PlusIcon, LinkIcon, HashIcon, SpeakerIcon, ChatIcon, PencilIcon, CloseIcon, ChevronIcon` (points **down**; rotated where noted), `CheckIcon, WarningIcon, EyeIcon, EyeOffIcon, CopyIcon, ShareIcon, MoreIcon, ReplyIcon, TrashIcon, MicIcon, BellIcon, BellOffIcon, ScreenIcon, DownloadIcon`. Path data: copy from `Icons.tsx` verbatim.

---

## 1. Primitives (used by every screen below)

### 1.1 Button (`components/ui/Button.tsx:39-88`, `components/SubmitButton.tsx:21-37`, CSS `components/ui/ui.css:12-98`)

Layout: inline-flex, centred, `gap 8px`, `border 1px solid transparent`, radius 5px, font `--lr-type-ui` (500 13px/1.35), centred text, optional leading icon (no shrink).

| Size | min-height | padding-x | font |
|---|---|---|---|
| `sm` | 32 | 12 | 13px |
| `md` (default) | 36 | 16 | 13px |
| `lg` | 44 | 20 | **14px** |

| Variant | Rest | Hover (not disabled) |
|---|---|---|
| `primary` | bg accent, text accent-ink, **weight 600** | `brightness(1.07)` → see 0.1 |
| `secondary` (default) | border border-strong, bg surface, text | bg hover |
| `ghost` | transparent, text | bg hover |
| `danger` | bg danger-bg, text `#fff`, weight 600 | brightness(1.1) |
| `danger-outline` | border danger, transparent, text danger | bg danger-bg 14% |

Disabled (and **not** pending): border `--lr-border`, bg surface, text subtle, cursor not-allowed — overrides every variant (`ui.css:90-96`). Pending: label swapped to `pendingLabel`, disabled, but **keeps its variant look** (`aria-busy`). Press: scale .97 for 100ms. `GhostButton` = ghost (`Button.tsx:91-93`). `SubmitButton` = primary submit; while a rate-limit cooldown runs it is disabled (disabled look) and its label is "Erneut versuchen in {n} s". Default variant of `Button`/`buttonClass` is **secondary** (`Button.tsx:40`).

Height note: a md button with one 13px line = 17.55 + 2 border → 36 (min-height wins); lg = 44.

### 1.2 IconButton (`ui/IconButton.tsx:21-51`, `ui.css:101-142`)

Square, transparent, `border 1px transparent`, radius 5, colour muted; hover bg hover + colour text. Sizes xs 28, sm 32, md 36. `variant="secondary"`: border border-strong, bg surface, colour text. `aria-pressed=true`: bg accent, colour accent-ink. Disabled: colour subtle. Tooltip = label (title attr).

### 1.3 Text field (`ui/Input.tsx`, `ui.css:175-233`) and FormField (`ui/FormField.tsx:11-43`)

FormField = column, `gap 6px`: label (`--lr-type-ui`, colour text) → control → one line below: **error** (12px/1.4 colour danger) *or* **hint** (12px/1.4 muted), never both.

Input `.ui-field`: width 100%, min-height 36, padding `7px 11px`, border 1px border-strong, radius 5, bg **`--lr-bg`** (also inside cards/modals), text colour, font 400 14px/1.5 (→ rendered height 37px: 21 line + 14 pad + 2 border). Placeholder colour subtle. Focus: border `--lr-focus` (+ focus ring §0.4). Invalid: border danger. Disabled/readonly: bg surface; disabled text subtle. Textarea: min-height 88, vertical resize. Select (`ui/Select.tsx:13-21`): same field, `padding-right 34px`, `ChevronIcon 14` absolutely at right 11px, vertically centred, colour muted.

### 1.4 PasswordField (`ui/PasswordField.tsx:22-81`, `ui/passwordToggle.ts:2-8`, `ui.css:252-280`)

Input with `padding-right 48px`; toggle IconButton absolutely at right 0, centred, 44×44 but `max-height 100%` (→ 44×37), icon `EyeIcon 18` (hidden) / `EyeOffIcon 18` (shown); accessible name always "Passwort anzeigen", tooltip `title` swaps **"Passwort anzeigen"** (hidden) / **"Passwort verbergen"** (shown), `aria-pressed` = shown; hover/pressed: transparent bg, colour text (not accent fill). Caps-lock line directly below the field (above the FormField error/hint line, so the column gap 6 applies) while CapsLock is on: inline-flex gap 6, `WarningIcon 14` + **"Feststelltaste ist an"**, 12px/1.4 colour warning.

### 1.5 FormError (`components/FormError.tsx:7-14`, `ui.css:518-535`)

Renders nothing when there is no message (no gap is taken in the flex column). With a server fault's reference (§3.9) the block holds the message and, beside it, a ghost sm copy button "Referenz kopieren" (`CopyIcon 14`; "Kopiert" after a copy that worked) that copies the reference alone; only the message is the alert. Block: padding `10px 12px`, `border-left 3px solid danger`, radius 5, bg danger-bg 18% (see 0.1), colour danger, font body 14px/1.5. `LoadError` (`components/LoadError.tsx:3-24`) = same box as column, gap 12, message text colour **text**, then secondary sm button "Erneut versuchen" (pending "Wird geladen…").

### 1.6 InlineStatus (`ui/InlineStatus.tsx`, `ui.css:501-517`)

inline-flex, gap 6, min-height 20 (0 when empty), 12px/1.4 muted. success: colour online-text + `CheckIcon 14`; error: colour danger + `WarningIcon 14`; neutral: muted, no icon. Success and neutral lines clear themselves after **4000 ms**; errors stay until replaced (`ui/useInlineStatus.ts:8-25`).

### 1.7 Switch (`ui/Switch.tsx:13-41`, `ui.css:283-322`)

Track 38×22, border 1 border-strong, radius full, bg surface; knob 14×14 circle at (3,3) inside the border, colour muted. On: track bg+border accent, knob accent-ink, knob moved +16px. Transition 180ms. Disabled opacity .5. With label: `.ui-choice-row--between` row: flex, centre, gap 12, min-height 36, padding-y 4; text column (`.ui-choice-text`: 500 13px/1.35, gap 2) + `<small>` description 12px/1.4 muted; switch on the right.

### 1.8 Checkbox / radio `.ui-check` (`ui.css:323-364`)

20×20, border 1 border-strong, radius 3 (radio: circle), bg page bg. Checked: bg+border accent; check mark = 12×12 polygon `14% 52%, 0 66%, 38% 100%, 100% 22%, 86% 8%, 38% 72%` in accent-ink (radio: 8px dot). Disabled opacity .5.

### 1.9 RadioCard (`ui/RadioCard.tsx:14-27`, `ui.css:391-418`)

Label row: flex, align start, gap 12, min-height 44, padding 12, border 1 border-strong, radius 7, bg panel. Radio (`.ui-check`, margin-top 1) + text column (label 500 13px, description 12px muted). Hover bg hover. Checked: border accent, bg selected. Disabled opacity .6.

### 1.10 Chip / ChipGroup (`ui/ChipGroup.tsx:16-67`, `ui.css:463-498`)

Group: flex wrap, gap 8. Chip: min-height 32, padding 0 12, border 1 border-strong, radius full, transparent, 500 13px; hover bg hover; selected (`aria-checked`): border accent, bg selected, weight 600; disabled colour subtle. Single tab stop, arrow keys move+select.

### 1.11 Badge (`ui/Badge.tsx`, `ui.css:421-462`)

Tag: inline-flex, gap 4, min-height 20, padding 0 6, radius 3, caps 600 11px/1.3, letter-spacing .06em, uppercase, nowrap. Tones: neutral bg surface/text muted; accent bg accent 16% / text accent-text; success online 14% / online-text; warning warning 16% / text; danger danger-bg 18% / danger. `count` (unread pill): min 18×18, padding 0 5, radius full, bg danger-bg, text `#fff`, 700 11px/1, no caps; shows `99+` above 99.

### 1.12 CopyButton (`ui/CopyButton.tsx:13-74`, `ui.css:146-173`)

A Button whose content is `[CopyIcon|CheckIcon](16) + label|"Kopiert"`; both states occupy the same grid cell (width = wider of the two), crossfade 120ms (icons also scale .6↔1). Copied state lasts **1500 ms** (`ui/useCopied.ts:4`); copied icon colour online-text (inherit on primary).

### 1.13 Avatar (`components/Avatar.tsx:21-55`, `index.css:1234-1307`)

Circle; image `object-fit: cover`, else initials (first letter of first two words, uppercased, `?` if blank; `components/initials.ts`) in 600 weight on tint `--lr-tile-N` where N = FNV-1a hash of the name (`initials.ts:43-52`, port exactly), text colour text.

| size | px | initials font |
|---|---|---|
| sm (default) | 32 | 12px |
| md | 36 | 14px |
| lg | 64 | 20px |
| hero/room | 112 | 32px |

PresenceAvatar dot (`index.css:1313-1332`): bottom-right, 23% of avatar (min 10px), 2px border in `--lr-bg` (inside a profile card `--lr-bg` = panel), colours: online `o` online, away `i` warning, offline `x` muted. Decorations (`index.css:1335-1408`): ring = `0 0 0 2px bg, 0 0 0 4px accent`; glow = `0 0 0 2px accent, 0 0 10px 3px accent@55%`; rainbow = conic ring 3px outside (`#ff5f6d,#ffc371,#f9f871,#5ee7a1,#4fb3ff,#a07cff,#ff5f6d`) + 1.5px bg gap; stars = 1.5px bg gap + 3.5px accent ring and two "✦" glyphs (top −14%/right −10% at max(10, 0.36×size); bottom −6%/left −12% at max(8, 0.24×size)). "accent" = the person's `accent_color` else theme accent.

### 1.14 Range slider `.lr-range` (`index.css:2071-2122`) and Slider row (`voice/settingsLayout.tsx:94-147`, `voice/quality.css:160-184`)

Track 4px high radius 2: filled part accent up to value %, rest text 18% (0.1). Thumb 14px circle accent with `0 0 0 3px accent@22%` halo. Input height 20. Disabled opacity .45. Slider row: grid `1fr auto`, gap 4/12, min-height 36: range | value text (`min-width 5ch`, 500 13px muted, tabular, right-aligned) ; optional scale row (three labels spaced between, 12px subtle, tabular) ; optional hint (12px muted) spanning.

### 1.15 Skeletons (`ui/Skeleton.tsx`, `ui.css:537-633`)

Invisible for 150ms then fade in 180ms. Block: radius 5, bg surface with moving 6% text highlight (1.4s linear). Rows: gap 16; line 10px tall, widths cycle 38/86/62/74/48/92%; avatar rows 32px circle + two lines (22% and next width). Card: column gap 12, padding 20, border, radius 10, bg panel, lines 45%×14, 90%, 70%. `MainSkeleton overview`: padding 24, gap 24, one block `min(420px,70%)`×32 then grid of 2 cards (`auto-fill minmax(240px,1fr)`, gap 16).

---

## 2. Overlays

**Native (GEL-962):** the desktop app no longer draws the boxes of this
section. All that floats looks like a window: the fill of the sidebars
(`panel`), one edge (`rim`), inner lines in `border`, one shadow
`0 8 24`, radius 6 / 10 / 0 (Clear / Soft / Terminal), rows and lines from
edge to edge. The parts are in `desktop/ui/src/widgets`, and a screen draws
no menu row, choice or dialog head of its own:

| Part | For |
|---|---|
| `Popover`, `float::Row`, `float::rule`, `float::intro` | menus: rows 28 high, 12 at the sides, icon 16, groups by a line |
| `Modal` (`about`, `rows`, `search`, `bare`), `modal::footer`, `modal::side` | dialogs: head 44 with the subject beside the title, 400 or 520 wide, buttons under a line |
| `float::choice`, `Row::checked`, `float::list` | one or several of a list: rows 34 high, a band and a check mark |
| `float::strip`, `float::strip_of`, `float::actions` | a few short values, or buttons, joined in one frame |
| `TextField::search` | the search over a list: a row 46 high without a box |
| `float::section`, `field::label` | the muted words over a part or a field |

What follows describes the web client; behaviour and texts hold for both
where nothing else is said.

### 2.1 Modal (`components/Modal.tsx:50-167`, `ui.css:737-870`)

Native modal dialog, centred (`margin:auto`).

| Property | Value |
|---|---|
| width | `calc(100% - 32px)`, max **448px** (default) / **512px** (`wide`) / **640px** (`large`) |
| max-height | `100dvh − 32px` → **768px @800**, **868px @900** |
| border | 1px `--lr-border`, radius **14px** (xl) |
| background | `--lr-elevated` (dark `#252829`, light `#fcfbf9`) |
| shadow | `--lr-shadow-2` |
| backdrop | `--lr-backdrop` |
| header | padding `20px 64px 12px 24px`; `<h2>` title 600 16px/1.3, wraps anywhere |
| close button | IconButton md (36×36), `CloseIcon 18`, label "Schließen", absolutely `top 12px; right 12px` |
| body | column, gap **20px**, padding `8px 24px 24px`, scrolls (y), font 400 14px/1.5 |
| footer (optional) | flex wrap, justify end, gap 8, padding `12px 24px 16px`, border-top 1px border |
| enter | opacity 0→1, scale .97→1, 240ms ease-enter; backdrop fades |
| exit | opacity →0, scale .97, 170ms ease-exit |

So the content width of a default modal = 448 − 2 − 48 = **398px**; wide 462; large 590.
Behaviour: Esc / "Schließen" close; backdrop click closes unless `dirty`; when `dirty`, Esc/close asks **"Änderungen verwerfen?"** / "Deine Eingaben gehen verloren." / confirm **"Verwerfen"** (`components/modalClose.ts:25-29`). Focus starts on the first `autoFocus` field, else first focusable; returns to opener.
Under 640px: bottom sheet (full width, radius 14 14 0 0, max-height 90dvh, header padding-x 16/60, close at 8/8, footer buttons flex 1).

### 2.2 Confirm dialog (`components/ConfirmHost.tsx:13-73`, `components/confirm.ts`)

A Modal (448px) with title = request title, body = optional message paragraph (14px/1.5, colour **muted**; without a message the body still renders empty → 32px tall: padding 8 + 24), footer = ghost **"Abbrechen"** + confirm button. Confirm button: `danger` variant (default tone) or `primary` (tone `"neutral"`), label = `confirmLabel`. Initial focus: "Abbrechen" when danger, confirm when neutral. One question at a time (a new one cancels the old). Enter submits.

All confirm texts in this area:

| Where | Title | Message | Button | Tone |
|---|---|---|---|---|
| Dirty modal (`modalClose.ts:25`) | Änderungen verwerfen? | Deine Eingaben gehen verloren. | Verwerfen | danger |
| Profil leave (`pages/ProfileForm.tsx`, `useBlocker`) | Ungespeicherte Änderungen verwerfen? | Deine Änderungen am Profil gehen verloren. | Verwerfen | danger |
| Server settings leave (`pages/unsavedForms.ts`, `useBlocker`, §7) | Änderungen verwerfen? | Deine Eingaben gehen verloren. | Verwerfen | danger |
| Theme draft (`theme/discardDraft.ts:5-7`) | Ungespeicherten Theme-Entwurf verwerfen? | Deine Änderungen an diesem Theme gehen verloren. | Verwerfen | danger |
| Theme pending (`theme/ThemesPanel.tsx:287-292`) | Lokale Änderung verwerfen? | Gelabber lädt dann wieder den Theme-Stand deines Kontos. | Gespeicherten Stand laden | danger |
| Theme delete (`ThemesPanel.tsx:548-551`) | Theme „{name}“ löschen? | — | Löschen | danger |
| Logout all (`pages/ProfilePage.tsx:331-336`) | Auf allen Geräten abmelden? | Auch dieses Gerät. Danach musst du dich überall neu anmelden. | Überall abmelden | danger |
| Revoke invite (`pages/ServerSettingsPage.tsx:443-450`) | Link widerrufen? | Der Link funktioniert danach nicht mehr. Bestehende Mitglieder bleiben. | Widerrufen | danger |
| Unban (`ServerSettingsPage.tsx:556-565`) | {name} wieder zulassen? | Ein Beitritt per Einladungslink ist dann wieder möglich. | Entsperren | **neutral** |
| Leave server (`ServerSettingsPage.tsx:620-624`) | Server „{name}“ verlassen? | — | Verlassen | danger |
| Kick (`components/MemberActions.tsx:38-43`) | {name} vom Server entfernen? | Mit einem neuen Einladungslink ist ein erneuter Beitritt möglich. | Entfernen | danger |
| Ban (`MemberActions.tsx:49-54`) | {name} sperren? | Sie können nicht wieder beitreten, auch nicht mit einem Einladungslink. | Sperren | danger |

German quotes are „…“ (U+201E/U+201C).

**Typed server name** (GEL-134; `servers/ServerNameField.tsx`, native `screens/server_settings/typed_name.rs`). Deleting a server and handing it on are no confirm dialogs: each is a Modal whose danger button stays disabled until the server's name is typed. Field "Name des Servers zur Bestätigung", hint "Gib „{name}“ ein, um zu bestätigen." The name counts without spaces at both ends, otherwise exactly, capitals included. Only the clients check it.

- **Delete server** (`servers/DeleteServerDialog.tsx`; the danger zone, a blocked server's notice, the account's deletion): title "Server „{name}“ endgültig löschen?", hint text "Kanäle, Nachrichten, Einladungen und Mitgliedschaften werden gelöscht.", the field (focused), ghost "Abbrechen", danger "Server löschen".
- **Transfer server** (`servers/TransferDialog.tsx`, native `screens/server_settings/transfer.rs`): title "Server übergeben", hint text "Du bleibst Mitglied und behältst deine Rollen. Löschen und übergeben kann den Server dann nur noch der neue Inhaber. Du kannst das nicht selbst rückgängig machen."; "Neuer Inhaber" with nobody chosen: a picker "Neuen Inhaber suchen" over every member but the owner and deactivated accounts, found by display name, nickname or username, each row with picture, name and @username. Once picked, a bordered row (56px) names them, with sm "Ändern"; then the field; ghost "Abbrechen", danger "Übergeben" (pending "Wird übergeben…"). From a member's actions the row is fixed, without "Ändern".

### 2.3 Toasts (`components/Toasts.tsx`, `components/toasts.ts`, `ui.css:872-961, 1050-1080`)

Stack: fixed, `right 16px`, column, align end, gap 8, width `min(380px, 100vw − 32px)`; info toasts above error toasts (two regions). Vertical position:
- outside the workspace (auth pages): `bottom 16px`;
- in the workspace: anchored **12px above the composer's top edge**, right edge 16px inside the composer's right edge (CSS anchor positioning). On pages without a composer (settings, overview) the anchor fallback gives **bottom 12px, right 16px**. (Engines without anchor support use `bottom 74px`.)
- with an active call dock, the floor rises by the dock height (`--lr-media-space`, 64px default).

Card: flex, centre, gap 12, padding `12px 8px 12px 12px`, border 1 border, radius 10, bg elevated, shadow-2, font 14px/1.5. Error: `border-left 3px danger` + leading `WarningIcon 16` in danger. Message flex 1, wraps anywhere. Optional action: ghost sm button, text accent-text 600, margin-y −6. Close: IconButton sm 32 `CloseIcon 16` "Schließen", margin-y −6.
Timing: info 4000ms, error ≥10000ms; hover/focus pauses; resume ≥1500ms left. Duplicate (same tone+text, no action) suppressed; max 3 errors. Enter: opacity 0 + translateY 8px → 0 over 180ms; exit opacity→0 scale .98 130ms.
Toast texts in this area: "Passwort geändert. Andere Geräte sind abgemeldet." (`pages/ResetPasswordPage.tsx:29`), "E-Mail-Adresse bestätigt." (`pages/VerifyEmailPage.tsx:35`), "Server nicht gefunden oder kein Zugriff." (`pages/WorkspaceLayout.tsx:230`). Error toasts use `notifyError` (`toasts.ts:153-160`): optional prefix + `apiErrorMessage(error)` (§3.9). A server fault that names its reference carries the action "Referenz kopieren": it copies the reference alone and closes the toast; "Kopiert" follows, or the same error toast without the action if the clipboard refused.

### 2.3a New-message toasts (top right) (`components/MessageToasts.tsx:12-91`, `messages/toasts.ts`, `messages/notify.ts:136-170`, `ui.css:915-1046, 1074-1079`)

Missing from the shell/chat specs; shown for chat messages in a channel/DM you are not viewing, when Benachrichtigungen › "Popup bei neuen Nachrichten in anderen Unterhaltungen" is on (default). Separate stack from §2.3.

| Property | Value |
|---|---|
| stack | fixed, **top 64px, right 16px**, column gap 8, width `min(100vw − 32px, 22rem)` → **352px** at 1280 and 1600; newest **last** (bottom); max **4** (oldest dropped) |
| notices under the top bar | the stack lies over them. In a narrow window (≤800px; web also on a coarse pointer) it starts **8px under** what hangs under the top bar where that reaches into its column (GEL-513): web a full-width banner (8px insets) under the header, the docked Live strip (`--lr-live-dock-space`) or the page's Live banner (`anchor(--lr-live-hint bottom)`), and the notices (`anchor(--lr-top-notices bottom)`); native has one column for messages, toasts, errors, the connection and what stands until it is over (`notices.rs`), 60px from the top, under the chat page's Live strip; below 1000×500 it shows one card and "2 weitere" |
| card | relative, flex, align start, gap 12, padding `12px 40px 12px 12px`, border 1 border, radius 10, bg elevated, shadow-2 |
| card hover | bg `color-mix(elevated 92%, text)` → dark **`#353839`**, light **`#ebeae8`** |
| avatar | Avatar sm **32** (initials 12px on tint) of the author |
| text column | the whole card is one button (column, gap 2, left-aligned, no bg/border); each line single-line ellipsis |
| line 1 "where" | 400 12px/1.4 muted: channel label with its server `#{channel} · {server}`, a voice channel's chat `Chat in {voice} · {server}`, each part cut after 20 characters (GEL-514; DM: **"Direktnachricht"**, the author line already names the person; fallback "Kanal", with its server where known); when stacked: `{label} · {n} neu` |
| line 2 "who" | 600 13px/1.35 text: author name; mention adds `<small>` " hat dich erwähnt" (400, muted, same size) |
| line 3 preview | 400 14px/1.5 muted: whitespace-collapsed text, >140 chars → first 137 + "…"; empty → "GIF" / "Spoiler" (an attachment is one, v0.24) / "Datei" (attachment) / "Neue Nachricht"; mentions shown as names |
| close | IconButton **xs 28×28**, `CloseIcon 14`, "Schließen", absolute top 6 / right 6, above the card button |
| request to join (v0.30, GEL-146) | line 1 the server's name, line 2 "Kai möchte beitreten" or "3 neue Beitrittsanfragen", sm **"Ansehen"** to the queue; one card per server |
| own request declined (v0.30, GEL-150) | line 1 the server's name, then "Deine Beitrittsanfrage wurde nicht angenommen. Du kannst ab dem 29. Dezember 2026 wieder anfragen." over up to three lines, sm **"Ansehen"** to `/join-requests`; none on that page |
| timing | hold **6000 ms**; a message in the same channel within **1600 ms** bumps the count and restarts the timer; a new burst in a channel replaces its old card; hover/focus pauses, resume with ≥1500 ms left |
| motion | enter opacity 0 + translateY **−8px** → 0, 180ms ease-enter; exit opacity 0, scale .98, 130ms ease-exit |
| click | dismisses and navigates to `/d/{id}` or `/s/{server}/c/{channel}` |

### 2.4 Popover (anchored panel) (`components/ui/Popover.tsx`, `ui/popoverPosition.ts`, `ui.css:636-661`)

Fixed panel: min-width 180, max-width `min(360px, 100vw − 16px)`, max-height `100dvh − 16px`, padding 8, border 1 border, radius 10, bg elevated, shadow-1, scrolls. Position: below the anchor with **6px gap** (above if it doesn't fit), `bottom-start` aligns left edges, `bottom-end` aligns right edges; clamped 8px inside viewport. Grows from the anchor point: opacity 0/scale .96 → 1 in 180ms; exit 130ms. Esc, outside press, tabbing out close it; focus starts on first focusable inside. (Touch/≤639px: bottom sheet with grip 36×4 and title — not needed on desktop.)

### 2.5 Image lightbox (`components/ImageLightbox.tsx:22-87`, `components/chat.css:1081-1156`)

Full-viewport modal dialog, transparent, padding `56px 16px 16px`, image centred: `max-width/height 100%`, `object-fit: contain`, radius 7. Backdrop `rgba(0,0,0,.85)`. Top bar: ui-chat.md §13.8 (GEL-132); "Herunterladen" shows "Download gestartet" after the click, and the initial focus is on "Schließen". Esc / click outside the image closes. Enter: opacity 0→1 240ms, image scale .97→1.

---

## 3. Front door (auth) screens

### 3.1 Frame (`pages/AuthLayout.tsx:18-30`, `pages/auth.css:2-61`)

| Element | Spec |
|---|---|
| page | full window, bg `--lr-bg`, grid centred both axes, min-height 100vh, padding `32px 16px` |
| artwork (viewport ≥ 800px, i.e. always on desktop) | fixed full-window layer behind content: `public/images/living-room/community-banner.webp` (the app bundles the same file) `cover` centred at **opacity .18**, then over it a radial gradient `ellipse at center: transparent 30% → --lr-bg 95%` |
| column | flex column, **gap 24px**, width `min(100%, 384px)` |
| brand (top, centred) | inline-flex, centre, gap 10: `public/icons/icon-192.png`, or the variant "App-Symbol" (§6.4) chose, drawn **40×40, radius 7** + text **"Gelabber"** 700 20px/1.2, letter-spacing −0.02em, colour text; links to `/` |
| card `.lr-auth-card` | flex column, padding **32px**, border 1 border, radius **10px**, bg panel, colour text → inner width **318px** |
| card `h1` | 700 28px/1.15, letter-spacing −0.03em, wraps anywhere; programmatically focused h1 has no outline |
| `.auth-lead` | margin-top 4, 400 14px/1.5, muted |
| `.auth-form` | column, **gap 20**, margin-top 24 |
| `.auth-result` | column, gap 12, margin-top 20, 14px/1.5 (`.auth-quiet` muted) |
| `.auth-actions` | column, gap 8, margin-top 24 (buttons stretch to 318px; links with `self-start` stay left) |
| `.auth-footer` | margin-top 24, 14px/1.5 |
| `.auth-link` | accent-text, weight 500, underline offset 2px; disabled subtle, no underline |
| `.auth-recovery` | min-height 20, muted, 400 13px/1.4 (line 18.2 → box 20) |
| `.auth-banner` | margin-bottom 16, padding `10px 12px`, border-left 3px border-strong, radius 5, bg surface, 500 13px/1.35 text |
| `.auth-banner--invite` | border-left accent, bg accent 14% over panel (`#3b3528` / `#f2e6d0`) |

Vertical position (login, no banners, mail state known): card = 2 border + 64 padding + h1 32.2 + lead (4 + 21) + form margin 24 + form [email field 60.55 (label 17.55 + gap 6 + input 37) + 20 + password 60.55 + 20 + button 44 + 20 + recovery 20 = 245.1] = **392.3px**; column = brand 40 + gap 24 + 392.3 = **456.3px**. Centred in the 100vh grid → column top **≈172px @800** (card top ≈236), **≈222px @900** (card top ≈286). Horizontal: column centred (x = 448 @1280, 608 @1600).

Banner texts: invite redirect → **"Einladung erhalten. Melde dich an oder registriere dich, um beizutreten."** (`AuthLayout.tsx:33-39`); `?reason=expired` → **"Sitzung abgelaufen. Melde dich erneut an."** (`pages/LoginPage.tsx:71-75`).

### 3.2 Login `/login` (`pages/LoginPage.tsx:20-153`)

Order inside card: [invite banner] [expired banner] **h1 "Anmelden"** → lead → form → [install disclosure: web only, skip in desktop].
Lead: normal: **"Noch kein Konto? "** + link **"Registrieren"**. Invite redirect: lead **"Neu bei Gelabber?"** then secondary **lg** button-link **"Konto anlegen"** (margin-top 12, stretched to card width 318) (`LoginPage.tsx:77-99`).
Form fields:

| # | Field | Label | Type/autocomplete | Notes |
|---|---|---|---|---|
| 1 | email | **E-Mail-Adresse** | email, autofocus | |
| 2 | password | **Passwort** | PasswordField, current-password | |
| 3 | FormError | | | only when set |
| 4 | submit | **Anmelden** (pending **"Anmelden…"**) | primary lg, full width | cooldown label **"Erneut versuchen in {n} s"** |
| 5 | recovery line | link **"Passwort vergessen?"** (passes typed email) if server mail is on; text **"Passwort vergessen? Frag die Person, die diesen Gelabber-Server betreibt."** if off; empty (20px) while unknown | | |

Client validation: email via `validateEmail`, password non-empty → "Passwort: Angabe fehlt.".

Confirmation help (v0.13, GEL-40; `pages/ConfirmationHelp.tsx`): only while server mail is on, between the error line and the submit button. A muted line, a secondary button and an inline status:

- After the form's sign-in answered `email_unverified` (that sign-in just mailed a link): line **"Keine Mail erhalten? Prüfe den Spam-Ordner oder sende den Link erneut."**, button **"Link erneut senden"**, disabled for 60 s from the refusal (**"Erneut senden ({n} s)"**).
- On `?oidc_error=account_unverified` while the form has no newer refusal: the error line reads **"Zu dieser E-Mail-Adresse gibt es schon ein Konto, dessen Adresse nie bestätigt wurde. Bestätige sie, dann klappt auch die Anmeldung über den Anbieter."**; line **"Gib oben deine E-Mail-Adresse ein, dann schicken wir dir einen Bestätigungslink. Weißt du dein Passwort nicht mehr, setz ein neues: Das bestätigt die Adresse auch."**, button **"Bestätigungsmail senden"**, then ghost button-link **"Passwort vergessen?"** to the forgot-password screen (passes the typed email).

The button checks the typed email with `validateEmail` (an error marks the email field, nothing is sent), then `POST /api/auth/verify-email/resend {email}` with the trimmed address. `202` → status **"Falls zu dieser Adresse ein unbestätigtes Konto gehört, ist ein Link unterwegs. Er gilt 24 Stunden."** and 60 s cooldown; `429` with `Retry-After` → that cooldown plus the error message. A new reason restarts the help (and its cooldown).

### 3.3 Register `/register` (`pages/RegisterPage.tsx:32-162`)

[invite banner] **h1 "Konto anlegen"**, lead **"Schon registriert? "** + link **"Anmelden"**. Fields: **Name** (text, nickname, autofocus, maxLength 64, hint **"Für andere sichtbar."**), **Benutzername** (v0.22, GEL-269: suggested from the name until edited, hint **"Andere finden dich damit, zum Beispiel als @lena."**; also in the provider name step), **E-Mail-Adresse**, **Passwort** (new-password, hint **"Mindestens 8 Zeichen."**), v0.22 (GEL-251, `components/RegistrationConsent.tsx`, also in the provider name step): with `min_age` from `GET /api/auth/registration` a required checkbox **"Ich bin mindestens {age} Jahre alt"** (unticked: **"Bestätige dein Alter, um ein Konto anzulegen."** under it); while terms or a privacy policy are published, the muted meta line **"Wenn du ein Konto anlegst, akzeptierst du die <Nutzungsbedingungen> und die <Datenschutzerklärung>"** with links that open in a new tab (the browser on desktop), or only the one page that is published; FormError, submit **"Registrieren"** (pending **"Konto wird angelegt…"**).

"Postfach prüfen" state (`RegisterPage.tsx:168-258`) when the server mailed a link: h1 **"Postfach prüfen"**; result block: "Bestätigungslink an **{email}** gesendet. Er gilt 24 Stunden." · [invite] "Danach geht es weiter zur Einladung." · quiet "Keine Mail erhalten? Prüfe den Spam-Ordner oder sende den Link erneut."; actions: secondary lg **"Link erneut senden"** (disabled with **"Erneut senden ({s} s)"** for a 60s cooldown that starts immediately; pending "Wird gesendet…"), InlineStatus (success **"Neuer Link gesendet."**), ghost lg **"Andere Adresse verwenden"**; footer link **"Zur Anmeldung"**.

### 3.4 Forgot password `/forgot-password` (`pages/ForgotPasswordPage.tsx:18-165`)

h1 **"Passwort vergessen"**, lead **"Du erhältst einen Link, um ein neues Passwort festzulegen."**, field **E-Mail-Adresse** (prefilled from `?email`), submit **"Link schicken"** (pending "Wird gesendet…"), footer link **"Zurück zur Anmeldung"**.
Sent state: h1 **"Postfach prüfen"**, "Falls zu **{email}** ein Konto existiert, wurde ein Link gesendet. Er gilt eine Stunde.", quiet line as 3.3, button **"Erneut senden"** / **"Erneut senden ({s} s)"**, status "Neuer Link gesendet.", ghost **"Andere Adresse verwenden"**, footer **"Zurück zur Anmeldung"**.

### 3.5 Reset password `/reset-password?token=` (`pages/ResetPasswordPage.tsx:17-104`)

h1 **"Neues Passwort"**, lead **"Danach bist du auf allen anderen Geräten abgemeldet."**, PasswordField **"Neues Passwort"** (autofocus, hint "Mindestens 8 Zeichen."), submit **"Passwort speichern"** (pending "Wird gespeichert…"). Dead/empty token → h1 **"Link abgelaufen"**, text "Dieser Link ist abgelaufen oder wurde schon benutzt.", left link **"Neuen Link anfordern"**.

### 3.6 Verify email `/verify-email?token=` (`pages/VerifyEmailPage.tsx:23-112`)

h1 **"E-Mail-Adresse bestätigen"**, lead **"Gib zur Bestätigung dein Passwort ein."**, PasswordField **"Passwort"** (autofocus), submit **"Bestätigen"** (pending "Wird bestätigt…"), recovery line link **"Passwort vergessen?"**. Dead link: h1 "Link abgelaufen", "Dieser Link ist abgelaufen oder wurde schon benutzt.", quiet "Melde dich an, um einen neuen zu erhalten.", link **"Zur Anmeldung"**.

### 3.7 Invite landing `/invite/{code}` (`pages/InvitePage.tsx:34-183`, `auth.css:158-181, 241-245`)

Loading: skeleton card min-height 300, padding 32. Loaded card:

| Element | Spec |
|---|---|
| header block | column, centred, gap 8, text centred |
| tile | 56×56, radius 10, bg `--lr-tile-N` (N = server-id hash, `initials.ts:27-31`), text 600 20px/1, ls .02em; uploaded icon fills tile; fallback = `initials(server.name)` (2 letters), margin-bottom 8. With a banner (v0.30, GEL-130) that goes first: card width at 3:1, radius 7, and the tile overlaps its lower edge by 28 with a 4px ring in the panel colour |
| line 1 | **"Einladung zu"** or **"Du bist bereits Mitglied von"** — 500 13px muted |
| h1 | server name (28px/700) |
| description | v0.30 (GEL-130), only when the server has one: 500 13px text |
| line 2 | "1 Mitglied" / "{n} Mitglieder" + (non-member, link with an end) " · läuft {in 6 Tagen / morgen / in 3 Stunden} ab" (`pages/InvitePage.tsx:131-158`); 500 13px muted |
| actions | `.auth-actions` (column gap 8, margin-top 24): member: primary lg link **"Zum Server"**; else a form (column **gap 12**) with FormError + primary lg **"Beitreten"** (pending "Beitreten…"); then ghost lg link **"Abbrechen"** (→ `/`) |

Data (`servers/types.ts:78-89`, `GET /invites/{code}` preview): `{code, server:{id,name,icon_url?,banner_url,description,member_count}, expires_at: string|null, member: bool}`; joining is `POST /invites/{code}/join` (→ `Server`) and navigates to `/s/{server.id}` (`servers/api.ts:88-92`). Expiry text (`servers/inviteCode.ts:54-73`): "abgelaufen" when past; else largest unit of day/hour/minute with `RelativeTimeFormat('de',{numeric:'auto'})`, e.g. "läuft in 6 Tagen ab", "läuft morgen ab", "läuft in 2 Minuten ab" (min 1).

With `approval` in the preview (v0.30, GEL-153) the page asks instead of joining: "Neue Mitglieder brauchen eine Freigabe. Frag deshalb an, ob du beitreten darfst.", "Bis zur Entscheidung können die Moderatoren des Servers dein Profil sehen und dir schreiben.", the message field of the directory's dialog (the server's question as its label) and primary lg **"Beitritt anfragen"**. Pending: "Deine Anfrage wartet auf eine Antwort." with secondary lg **"Anfrage zurückziehen"**; declined: "Nicht angenommen. Du kannst ab dem {date} wieder anfragen."; in both the ghost link is **"Zu deinen Servern"**. An invite card in a message then has **"Beitritt anfragen"**, "Angefragt" or "Nicht angenommen", which open this page.

Dead invite (not_found/invite_invalid/banned): h1 **"Einladung nicht nutzbar"** (banned: **"Kein Zutritt"**), text "Dieser Einladungslink existiert nicht oder wurde widerrufen." (not_found) else errorMessage, quiet "Frag nach einem neuen Link." (not for banned), secondary lg link **"Zu deinen Servern"**. Other load error: h1 **"Einladung konnte nicht geladen werden"**, lead = errorMessage, primary lg **"Erneut versuchen"** (pending "Wird geladen…"), ghost lg **"Zu deinen Servern"**.

Without a session (v0.30, GEL-123; `GET /invites/{code}/public`): the same block with "Einladung zu", the tile tinted by the code as the answer names no server id, then primary lg **"Konto anlegen und beitreten"** (→ `/register`) and secondary lg **"Anmelden"** (→ `/login`), both with `?redirect=/invite/{code}`. With `needs_approval` (GEL-153) the text above goes first and the button is **"Konto anlegen und Beitritt anfragen"**. Dead: "Dieser Einladungslink ist falsch, abgelaufen oder aufgebraucht." and secondary lg **"Zur Anmeldung"**; other errors keep "Erneut versuchen" with ghost **"Zur Anmeldung"**.

### 3.7a Template link `/template/{code}` (`pages/TemplatePage.tsx`, native `screens/auth/template.rs`)

v0.30 (GEL-142), only with a session: signed out it leads to `/login?redirect=/template/{code}`. The auth card with h1 **"Servervorlage"**, lead "Ein Server aus dieser Vorlage bekommt diese Kanäle und Rollen.", the structure (`LayoutPreview`: box with border and radius md, padding 12/16, at most 320 high, then it scrolls, also with the arrow keys), "Stand vom {date}", primary lg **"Server aus dieser Vorlage erstellen"** (§5.2 with this code), web in a browser on desktop also secondary lg "In der Desktop-App öffnen", ghost lg **"Abbrechen"** → `/`.

The structure: h2 "Kanäle", each category in 12px muted with its channels under it (icon 14, 26 high), channels without a category first, a lock ("Nur für bestimmte Rollen") on what not every member sees; h2 "Rollen", each with dot and emoji, and under the name the labels of its permissions.

A link that does not work (`template_invalid`): h1 **"Vorlage nicht nutzbar"**, "Dieser Vorlagenlink funktioniert nicht.", secondary lg **"Zu deinen Servern"**. Other errors: h1 **"Vorlage konnte nicht geladen werden"**, the message, primary lg **"Erneut versuchen"**, ghost lg **"Zu deinen Servern"**.

### 3.8 Misc front-door states

- Not found (`pages/NotFoundPage.tsx:6-28`): auth card centred `max-width 384`, h1 **"Seite nicht gefunden"**, lead **"Diese Adresse gibt es in Gelabber nicht. Vielleicht ist der Link alt oder vertippt."**, footer links **"Zurück"** (only with a page before it in the tab) and **"Zur Startseite"**, 24px apart. Whole page: container max 768, padding 40/24.
- Boot placeholder (`AuthLayout.tsx:49-64`, `auth.css:184-215`): centred grid gap 12: icon 48×48 radius 12, **"Gelabber"** 700 20px/1.2 ls −.02em, **"Verbinde…"** 500 13px muted. Non-first appearance fades in after 300ms (span after 600ms).
- Session check failed (`components/SessionRecoveryNotice.tsx:50-109`): auth frame card, h1 **"Server antwortet nicht"** (offline: **"Keine Verbindung zu Gelabber"**), lead "Gelabber ist nicht erreichbar. Möglicherweise startet der Server neu." / "Dein Gerät ist offline. Sobald es wieder verbunden ist, geht es weiter.", status line (min-height 20, margin-top 12, 13px muted): "Wird geprüft…" or "Neuer Versuch in {s} s", primary lg **"Jetzt erneut versuchen"**.
- Logout failed strip (`SessionRecoveryNotice.tsx:112-138`, `auth.css:223-236`): margin 12/16, padding 12/16, border 1 border + left 3px warning, radius 7, bg elevated, 13px; message + sm **"Erneut abmelden"** (pending "Wird abgemeldet…").

### 3.9 Validation and error copy (`auth/rules.ts:314-422`, `auth/useFormErrors.ts`)

Field limits (`auth/rules.ts:8-15`): password 8–128 chars; name ≤64 (trimmed, no control chars); username 2–32 (protocol-rest-auth §3.1a); email ≤254, one `@`, domain with an inner dot; avatar URL ≤2048 `https://…`; bio ≤300; pronouns ≤40; status ≤80; server/category/channel name ≤100 (`servers/rules.ts`).

`fieldMessage(field, code)` — label table: email "E-Mail-Adresse", password "Passwort", current_password "Aktuelles Passwort", name "Name", avatar_url "Avatar-URL", bio "Über mich", pronouns "Pronomen", status_text "Statustext", accent_color "Akzentfarbe", banner_color "Bannerfarbe", banner_url "Banner", avatar_decoration "Avatar-Rahmen", profile_effect "Effekt", card_frame "Kartenrahmen", card_tinted "Karte einfärben", kind "Kanaltyp", category_id "Kategorie", member_permissions "Rechte", max_uses "Wie oft nutzbar", expires_in_hours "Läuft ab nach", expires_in_days "Gültig", content/message/text "Nachricht", details "Details", reason "Grund", description "Beschreibung", language "Sprache", note "Notiz", filename "Dateiname", content_type "Dateityp", size "Datei", attachment_ids "Anhang", gif "GIF", q "Suche", token "Link". Fields no form shows get a sentence without a label: before/after/limit/offset/filter → "Diese Liste konnte nicht geladen werden."; user_id → "Diese Person wurde nicht gefunden."; any other field → "Die Anfrage war ungültig." (`auth/rules.ts:280-311`).

| code | message |
|---|---|
| required | "{Label}: Angabe fehlt." (invitation: "Zum Registrieren brauchst du eine Einladung."; size: "Die Datei ist leer.") |
| too_short | password: "Mindestens 8 Zeichen." else "{Label}: zu kurz." |
| too_common | "Dieses Passwort ist zu verbreitet. Wähle ein anderes." (v0.22) |
| too_long | "{Label}: zu lang." (size: "Die Datei ist zu groß (max. {limit})." with the server's limit, such as "25 MB", or "Die Datei ist größer, als dieser Server erlaubt." when the server refused it; attachment_ids: "Höchstens 10 Dateien pro Nachricht."; attachment_ids.N: "Das Bild hat zu viele Pixel (max. 16384 px pro Seite, 64 Megapixel).") |
| too_large | "Alle Dateien zusammen sind zu groß (max. {limit})." with the server's message limit, or "Alle Dateien zusammen sind größer, als dieser Server erlaubt." when the server refused it |
| mismatch | "Der Inhalt der Datei passt nicht zu ihrem Typ." |
| exclusive / unavailable / not_editable | "Ein GIF wird ohne Text und Anhang gesendet." / "GIFs sind auf diesem Server nicht eingerichtet." / "Ein GIF lässt sich nicht bearbeiten." |
| taken | "Diese E-Mail-Adresse ist schon registriert." |
| wrong | "Das Passwort stimmt nicht." |
| stale | "Dein Bild wurde inzwischen woanders geändert. Lade die Seite neu." |
| invalid | email "Das sieht nicht wie eine E-Mail-Adresse aus."; avatar_url "Bitte eine vollständige https-URL angeben."; colours "Bitte eine Farbe im Format #rrggbb wählen."; bio "Nur Text und Zeilenumbrüche, keine Steuerzeichen."; pronouns/status "Nur eine Zeile Text, keine Steuerzeichen."; content_type "Dieser Dateityp ist nicht erlaubt."; else "{Label}: ungültige Angabe." |

`apiErrorMessage(error)` (form-level) is `errorMessage(code)`, except that a server fault whose body names a `request_id` and whose code has no sentence of its own reads "Auf dem Server ist etwas schiefgelaufen. Referenz: {request_id}" (`shownReference`: the same rule shows the copy button). `errorMessage(code)`: invalid_credentials "E-Mail oder Passwort ist falsch." · email_taken "Diese E-Mail-Adresse ist schon registriert." · email_unverified "Bitte bestätige zuerst deine E-Mail-Adresse. Wir haben dir gerade einen neuen Link geschickt." · token_invalid "Dieser Link ist abgelaufen oder wurde schon benutzt." · unauthenticated "Bitte melde dich erneut an." · csrf_invalid "Sicherheits-Token abgelaufen. Bitte noch einmal versuchen." · insecure_transport "Anmelden geht nur über eine verschlüsselte Verbindung. Öffne Gelabber mit https:// (oder auf diesem Rechner über http://localhost)." · forbidden "Dafür fehlt dir die Berechtigung." · not_found "Das gibt es nicht (mehr)." · invite_invalid "Diese Einladung ist abgelaufen oder aufgebraucht." · template_invalid "Dieser Vorlagenlink funktioniert nicht." · banned "Du bist auf diesem Server gesperrt." · rate_limited "Zu viele Anfragen. Bitte kurz warten und noch einmal versuchen." · theme_conflict "Auf einem anderen Gerät geändert. Bitte erneut versuchen." · validation_failed "Bitte die markierten Felder prüfen." · timeout "Der Server antwortet nicht. Bitte noch einmal versuchen." · network "Keine Verbindung zum Server." · bad_request/internal "Da ist etwas schiefgelaufen. Bitte noch einmal versuchen." · quota_exceeded "Tageslimit für Uploads erreicht." · upstream_unavailable "Der GIF-Dienst antwortet gerade nicht. Bitte gleich noch einmal versuchen." · upstream_quota "Dieser Server hat sein GIF-Kontingent gerade aufgebraucht. Bitte später noch einmal versuchen." (`auth/rules.ts:368-412`).

Form behaviour (`auth/useFormErrors.ts:40-90`): ≥2 field errors → FormError "Bitte die markierten Felder prüfen."; one field error → no FormError, focus jumps to that field. Rate limit with Retry-After → FormError **"Zu viele Versuche. Bitte {n} Sekunden warten."** and the submit counts down "Erneut versuchen in {n} s". Typing in a field clears its error and the form error.

---

## 4. Workspace screens (main column only; rail/sidebar/user panel belong to the shell spec)

Shared page header `.lr-channel-header` (`components/chat.css:4-28`): height 52, flex centre, gap 10, padding `0 12px 0 20px`, border-bottom 1 border, bg page bg; `h1` 650 15px (line-height 1.5), ls −0.1px, single line ellipsis; svg muted.

### 4.1 First run: `/` without servers (`pages/WorkspaceIndexPage.tsx:23-111`, `pages/welcome.css:2-96`)

Sidebar (`pages/WorkspaceLayout.tsx` `Workspace`): brand line 52px **"Gelabber"** (16px 700, ls −0.3px, padding 0 16, border-bottom) and, once the list is known to be empty, `.sidebar-empty` (padding 24/22, 14px/1.6 muted): **"Keine Server. Erstelle einen über + in der Serverleiste oder öffne einen Einladungslink."**

Main (`.welcome`): scrolls, padding `40px 32px 32px`.

| Element | Spec |
|---|---|
| h1 | **"Willkommen, {name}"** (or "Willkommen"), 700 **36px**/1.1 (hero clamp at both viewports), ls −0.035em, balanced wrap |
| load error (optional) | flex wrap, centre, gap 12, margin-top 20, max-width 736, padding 10/12, left 3px danger, radius 5, bg danger-bg 18% on page bg, 14px danger: "Die Server konnten nicht geladen werden." + sm secondary "Erneut versuchen" |
| choices | grid 2 columns × `minmax(0,360px)`, gap 16, margin-top 32 → two 360px cards (left x = 288+32) |
| card | column gap 8, padding 20, border 1 border, radius 10, bg panel; h2 600 16px/1.3; p 14px/1.5 muted, margin-bottom 12; action pinned to bottom (margin-top auto) |
| card 1 | h2 **"Eigenen Server erstellen"**, p **"Mit #allgemein und einem Sprachkanal."**, primary lg full-width **"Server erstellen"** → CreateServerDialog |
| card 2 | h2 **"Server beitreten"**, inline JoinServerForm (§5.3): field + secondary md **"Beitreten"** beside it, the button in the input's row, label and example over the whole width; the form's Discover link under them |
| next row | margin-top 24, max-width 736, 13px; link **"Profilbild festlegen ›"** (muted, hover text) only if no avatar. The desktop app, whose card 2 only opens the dialog, has the Discover link of §5.3 here |

≤600px: single column, padding 32/16/24.

### 4.2 Server overview `/s/{id}` (`pages/CommunityOverview.tsx:41-220`, `pages/overview.css:1-157`)

Layout: overview column (scrolls) + member list (248px, forced visible). Overview column width: **744px @1280**, **1064px @1600**.

| Element | Spec |
|---|---|
| bar | height 52, padding 0 24, flex gap 10, border-bottom, 600 15px/1.3 text: `ChatIcon 18` (muted) + **"Übersicht"** |
| body | column, gap **32**, width 100%, max-width **760**, padding **32** (left-aligned, not centred) → content width **680 @1280**, **696 @1600** |
| head | column gap 6: h1 server name 700 28px/1.15 ls −0.01em; p 400 13px/1.4 muted: **"{n} Mitglied(er)"** + optionally **" · {k} im Sprachkanal"** / **" · {k} in Sprachkanälen"** (`servers/overview.ts` `overviewLine`) |
| Beitrittsanfragen (v0.30, GEL-146) | only while requests wait and the viewer answers them: h2 "Beitrittsanfragen" over one row in the calls' card: `UserPlusIcon 16` muted, "2 Personen möchten beitreten" (ui 13px), sm secondary **"Ansehen"** to the queue (§7) |
| welcome text (v0.30, GEL-156; first block under the greeting, for every member when the server has one) | card: padding 12 12 12 16, border, radius lg, surface bg. Header: server picture **32×32**, server name 600 14px, sm ghost **"Einklappen"** / **"Willkommenstext anzeigen"**, which leaves the header alone. Below, the text in a message's formatting (ui-chat §11): no picture, preview or mention. More than **320px** is cut off with a fade and **"Mehr anzeigen"** / **"Weniger anzeigen"** under it; a focused link in the hidden part shows all of it. The device keeps `updated_at` of a collapsed text per server, so a changed text shows again. Without a text, whoever has `manage_server` sees sm ghost **"Willkommenstext hinzufügen"** (server settings, Allgemein) unless the first steps show; everyone else sees nothing |
| rules (v0.30, GEL-160; under the welcome text, for every member while the server has rules) | sm ghost `FileIcon` **"Regeln"**: opens the dialog of §8.6 |
| first steps (v0.30, GEL-115; the owner, while the server is younger than 30 days, until all are done or **"Ausblenden"**) | h2 **"Erste Schritte"**; one button each: **"Leute einladen"** (InviteDialog; done with a second member), **"Serverbild festlegen"** (server settings; done with a picture), **"Willkommenstext hinzufügen"** (server settings; done with a text; missing on a server without the field), **"Kanal erstellen"** (channel dialog; done with a channel beyond the first ones), **"Einstellungen öffnen"** (server settings; done once opened). A done step is ticked and reads "Erledigt". Hiding and the last tick are kept on the device |
| alone row (exactly 1 member, not where first steps show or were hidden) | margin-top 10, flex wrap gap 8/16: p **"Noch keine weiteren Mitglieder."** + sm secondary **"Einladen"** (opens InviteDialog) |
| no voice channel | column gap 6: h2 (flex gap 10, min-height 28, 600 16px) `SpeakerIcon 18` muted + **"Kein Sprachkanal"**; p (manage_channels only) **"Erstelle einen Sprachkanal in der Seitenleiste."** |

Voice card (the chosen room: current call → last visited → occupied → first; `overview.ts` `overviewRoom`), rendered by `voice/VoiceRoom.tsx` with `overview` (`VoiceRoom.tsx:428-436, 632-689`; CSS `voice/room.css`, overrides `overview.css:78-157`):

| Element | Spec |
|---|---|
| section | padding 0 |
| heading | flex wrap, centre, gap 10, min-height 28: `SpeakerIcon 18` (muted; **online** colour when you are in it), h2 room name 600 16px/1.3, pill **"Verbunden"** when joined (inline-flex gap 6, height 22, padding 0 8, radius full, bg online 14%, colour online-text, 500 12px, leading 6px dot), coral **"Live"** badge when someone is live (radius 3, bg `--lr-live`, ink `--lr-on-live`, padding 2/6, caps 11px) |
| participants | margin-top 12, flex wrap gap 12; each tile **168×136**, padding 12, border 1 border, radius 10, bg surface, column centred: avatar **56×56** (initials 20px on tint, else panel), name margin-top 8 600 13px/1.35, status line only for "Kamera an"/"Live" (12px muted). Speaking: border + 1px ring in online colour. Mute icons top-left 8/8 (muted); "…" button top-right 6/6 visible on hover. Connection dot and speaker icon hidden here. |
| live/camera stage | above participants: spotlight full width + filmstrip (see voice spec) |
| switch note | when in another room: 12px muted "Du verlässt dabei {Raum}." |
| actions (not joined) | margin-top 16, flex wrap gap 8: primary lg (44px, min-width 180) `SpeakerIcon 20` + **"Beitreten"** / **"Hierher wechseln"**; or text **"Keine Berechtigung für Sprachkanäle."** (500 13px muted); then IconButton secondary 36 `MicIcon 18` "Mikrofon testen"; IconButton secondary 36 `GearIcon 17` "Anrufeinstellungen" |

**"Events"** (v0.32, GEL-280; `events/EventsSection.tsx`, `events/EventDialog.tsx`; native `shell/events.rs`; under the calls and Lives, over what was missed). Only with an event to show, or for who holds `manage_channels` while the server has a voice channel.

| Element | Spec |
|---|---|
| heading | h2 **"Events"**; right with `manage_channels` sm secondary `PlusIcon` **"Event erstellen"**. Without events 13px muted **"Es ist kein Event geplant."** |
| list | the calls' card, rows divided by 1px, padding 12/12/12/16 |
| row | title 600 14px; 13px muted: the time in the reader's zone and format ("Heute, 20:00 – 22:00", the end's day only when it is another one), once begun **"Läuft"** 600 in the online ink, `SpeakerIcon 13` and the voice channel, "von {Name}" or "von dir"; the description 13px; the first five avatars 24 and "+{rest} · {n} dabei" |
| buttons | right, in a list 560 wide or less under the text: sm ghost **"Bearbeiten"** (creator, `manage_channels`), sm secondary **"Dabei"** (a toggle; on with `CheckIcon`; shown at once and taken back with a toast when it fails), once begun sm primary `SpeakerIcon` **"Beitreten"** unless this device sits there already |
| dialog | **"Event erstellen"** / **"Event bearbeiten"**: "Titel", "Beginn", "Ende (optional)", "Sprachkanal", "Beschreibung (optional)". Opens with the next full hour at least an hour ahead. An end time that is not after the start is on the next day until its day is picked. Editing also has **"Event absagen"**, which asks first |

News of an event one is going to (frame `ev`) is a message toast (§2.3a) with the server's name: "{Titel} beginnt" with **"Beitreten"** and "Ansehen" for 60 s; "{Titel} wurde verschoben. Neue Zeit: …" and "{Titel} wurde abgesagt" with "Ansehen" as long as a mention. It shows on "Nicht stören" too, but then without a sound and a system notification.

"Ungelesen" list (only when ≥1 unread text channel; max 5; newest first) (`CommunityOverview.tsx:112-220`, `overview.css:160-245`):

| Element | Spec |
|---|---|
| block | column gap 10 |
| title | **"UNGELESEN"** caps 600 11px/1.3, ls .06em, muted |
| list | border 1 border, radius 10, bg **surface**, clip; rows separated by 1px border |
| row (a link) | grid columns `18px 120px 1fr auto minmax(18px,auto)`, column-gap 12, min-height 52, padding 0 14, text colour; hover bg hover; focus: 2px focus outline inset (−2px) |
| col 1 | `HashIcon 18` muted |
| col 2 | channel name 600 14px, ellipsis; + `PencilIcon 13` muted if a draft exists |
| col 3 | preview 13px muted, one line ellipsis: "{author}: " in text colour (author "Du" for self) + text (mentions as names; "GIF"/"Anhang" fallback) |
| col 4 | time 12px subtle tabular: "18:28" today, "Gestern", "21.10.", other year "21.10.25" (`overview.ts` `shortWhen`) |
| col 5 | unread count pill (§1.11) right-aligned |

### 4.3 Direct messages

**Sidebar** (`components/DmSidebar.tsx:25-191`, `index.css:974-1022`): `.channel-sidebar` (224px, bg panel, border-right).

| Element | Spec |
|---|---|
| header | height 52, flex, gap 2, padding `0 8px 0 16px`, border-bottom; h2 **"Nachrichten"** 600 15px/1.3, ellipsis; IconButton sm 32 `SearchIcon 18` label **"Springen zu …"** (v0.31, GEL-196; the quick switcher, §4.4); IconButton sm 32 `PlusIcon 18` label **"Neue Nachricht"** |
| empty | padding 24/22, column gap 12, 14px/1.6 muted: **"Noch keine Unterhaltungen."** + sm secondary button `PlusIcon 16` **"Neue Nachricht"** |
| list | scroll area padding `8px 8px 12px` (`index.css:776-783, 994-996`); virtual rows every **48px** (`DmSidebar.tsx:23`), i.e. 4px between 44px rows |
| row | height **44**, flex centre, gap 10, padding 0 10, radius 7, 14px muted: PresenceAvatar 32 + name (flex 1, ellipsis) + `PencilIcon 13` (draft, not on active row) + count pill |
| hover | bg hover, text colour — declared after `.is-active`, so hovering the **active** row shows the hover fill, not selected (`index.css:1015-1022`) |
| active | bg selected, text colour |
| unread | name colour text, weight 600; accent bar 3×16 at x = −8px (in the list gutter), radius 0 3 3 0, vertically centred |
| muted conversation | avatar + name at opacity .5 |

User panel at the bottom (shell spec).

**`/d` index** (`pages/DmIndexPage.tsx:25-111`, `index.css:1023-1045`): main column, `.dm-index-hint` centred in both axes: column, centre, gap 14, max-width 460, padding 32, muted, centred text. With conversations: p **"Wähle eine Unterhaltung."** (16px/1.5) + secondary md button `PlusIcon 16` **"Neue Nachricht"**. None: h1 **"Keine Unterhaltungen"** (600 20px/1.25, text colour) + **primary** md button "Neue Nachricht". Error: LoadError "Die Direktnachrichten konnten nicht geladen werden." in padding 24.

**`/d/friends`, "Gerade aktiv"** (v0.26, GEL-241; `friends/ActiveCalls.tsx`, `voice/activeCalls.ts`, native `screens/shell/active_calls.rs`, `store/active_calls.rs`): the running calls of all the user's servers, at the top of the tab "Alle"; without a call nothing.
- Row (min-height 56): `SpeakerIcon 18` in `--lr-online-text`; the channel (600) with the LIVE tag, under it "{server} · {n} Personen" (12px muted); up to five 24px avatars, gap 4; a small secondary button. Five rows, then the ghost "Alle anzeigen" / "Weniger anzeigen".
- Order: with a Live, with a friend, the fuller ones. Avatars: who is live, friends, by name; people the viewer blocks are only counted.
- Button: "Zum Anruf" in the own call; "Öffnen" without `join_voice`; "Zuschauen" / "Zum Kanal" when someone else who is not blocked is live (ui-voice §8); otherwise "Beitreten", in another call "Hierher wechseln". Each opens the channel's page.
- The calls come from the gateway's voice rosters, the names from each server's detail: a row waits for it, and a channel it does not list has none. Such a channel makes the client read that detail again, once. Servers an operator blocked are left out, muted ones are not.
- While the pointer or the focus is on the rows they keep their places: an ended call stays, muted, as "{server} · Beendet" with "Öffnen"; a new one comes last.
- A friend's row says after the status where they are: "@lena · Online · In {channel} · {server}".

**`/d/{id}`** (`pages/DmChannelPage.tsx:70-141`): the regular message pane (chat spec) whose header title is a button `.dm-peer-button` (`chat.css:29-42`): inline-flex gap 10, margin-left −6, padding 4/6, radius 7, hover bg hover; PresenceAvatar 32 + h1 peer name (650 15px). Tooltip "Profil von {name}"; opens UserProfileDialog (§8.2). Error: LoadError "Diese Unterhaltung konnte nicht geladen werden.".

**New message dialog** (`components/NewMessageDialog.tsx:20-86`): Modal **"Neue Nachricht"** containing a Picker (§4.4): label "Person", placeholder **"Name suchen"**, options = avatar 28 (initials 11px) + name + detail (**"Unterhaltung fortsetzen"** if a DM exists, else comma-joined shared server names). Empty texts: **"Wird geladen…"**, **"Keine Personen. Direktnachrichten gehen an Mitglieder deiner Server."**, **"Niemand gefunden für „{query}“."**

### 4.4 Picker, QuickSwitcher, shortcut sheet (`components/Picker.tsx:23-140`, `components/QuickSwitcher.tsx:33-194`, `components/shell.css:58-182`)

Picker: column gap 8: search input (`.ui-field`, full width, no visible label) → listbox: max-height `min(360px, 55vh)` (= 360 at both viewports), margin 0 −8 (bleeds 8px into modal padding), scrolls. Option: flex centre gap 10, min-height 44, padding 4/8, radius 5; highlighted (mouse move or ↑/↓) bg selected; icon box 28×28 centred muted; text column: label 500 13px ellipsis, detail 12px muted ellipsis; trailing badge. Empty: p padding 16/0, 500 13px muted centred.

QuickSwitcher (Strg/⌘+K): Modal **"Wechseln zu"**, picker (screen-reader label "Server, Kanal, Person oder Einstellung", placeholder **"Server, Kanal, Person oder Einstellung suchen"**; 6px under the field, 12px/1.4 muted and read out as its description, **"Beginne mit # für Textkanäle, ! für Sprachkanäle, * für Server oder @ für Personen."**), then hint (12px/1.4 muted) **"↑ ↓ auswählen · Enter öffnen · Esc schließen"** — picker and hint are both direct children of the modal body, so the hint sits **20 (body gap) + 12 (margin-top) = 32px** below the list (`QuickSwitcher.tsx:116-130`). DM entry avatar is forced to 28px with 11px initials (`shell.css:92-95`). Entries: text channel label "#{name}" icon `HashIcon 18`, voice `SpeakerIcon 18`, detail = server name; DM avatar, detail **"Direktnachricht"**; server tile 28×28 radius 5 tint bg, 600 12px initials (`tileInitials`: one-word names keep 2nd letter lower-case, "Gaming"→"Ga"), detail **"Server"**. An invite as `parseInvite` (§5.3) reads it adds an entry (v0.30, GEL-119): **"Einladung öffnen"**, `LinkIcon 18`, detail the code, opens `/invite/{code}` without asking the server before; first for a link, last for a bare code, which an ordinary word can look like. A template link adds **"Vorlage öffnen"** the same way (v0.30, GEL-142). Another instance's invite leads with **"{host} im Browser öffnen"**, `ExternalIcon 18`, detail "Dieser Link gehört zu einem anderen Gelabber-Server.". Empty **"Nichts gefunden für „{q}“."** The page open now (channel, DM or server overview) is left out.

Order and prefixes (v0.31, GEL-196, GEL-734; `components/quickSwitch.ts`, `overlays/switcher.rs`): with nothing typed the unread places, **"Alles als gelesen markieren"** (`CheckCheckIcon 18`, while something is unread), up to 8 of the channels and DMs opened last, newest first, then the rest. Without an unread mark (only the open place or muted ones have something) the recent places lead, or the first of the rest, and the action follows them. A server's badge here leaves out the open channel. A first character `#`, `!`, `*` or `@` narrows to text channels, voice channels, servers or people (DMs, then those without one), without the action; alone it lists its kind in the same order. A typed word ranks by the match alone, unread first among equals. The last 20 visits are kept per account on the device (`servers/recentPlaces.ts`, `native-state.json`); overviews and settings are no visits.

People and settings (v0.31, GEL-200) come once something is typed. People: friends and the members of shared servers without a listed DM, avatar with the presence dot, detail **"Freund"** or one shared server; found by the account's name, username, server nicknames and the viewer's nickname, which a DM is too. At most 10 for a word, more with `@`; whom the viewer blocks is left out. Enter opens the DM as "Neue Nachricht" does: the switcher stays until it is there, a refusal is a toast. Settings: every area the navigation lists and the sections people look for (`pages/settingsSearch.ts`, `settings/search.rs`), `GearIcon 18`, detail **"Einstellungen"** or **"Einstellungen › {area}"**; found by name and keywords in both languages (`settingsSearch`, `settings_search`), a keyword only from the start of a word. Enter opens the area at the section's address (§6.1). At most 50 entries in all.

Shortcut sheet (Strg/⌘+/, account menu **"Tastenkürzel"**, v0.31, GEL-206): Modal **"Tastenkürzel"**, rows (padding 10/0, border-bottom except last, space-between, gap 16) in groups with caps headings (gap 20): **"Allgemein"**, **"Im Sprachkanal"**, **"Beim Schreiben"**, **"In der Nachrichtenliste"**, **"In Menüs und Listen"**, **"In der Bildansicht"**. Description (500 13px) left, keys right as `kbd` (min-width 26, padding 2/7, border 1 border-strong with 2px bottom, radius 3, bg surface, 600 12px/1.4); non-mac keys "Strg"/"Alt"/"Umschalt", mac "⌘"/"⌥"/"⇧". The rows and their labels are one table per client: `components/shortcutSheet.ts` and `overlays/shortcut_sheet.rs`. The desktop app adds under "Allgemein" Strg Umschalt S, Alt ← / → and the text size. "Diese Übersicht" names its key by the interface language: Strg Umschalt 7 in German, Ctrl / in English.

Keys of v0.31 (GEL-210), listed in the sheet; with an open dialog they do nothing, and keys of one's own cannot take them (GEL-256): Strg Alt (⌘ ⌥) with Y shows or hides the member list, in a DM the profile; V opens the running call's voice channel; O the emoji picker, G the GIF search, A the file dialog, each as the composer's button does and nothing where that is off or missing. Strg , opens the settings (ui-tokens-shell §9); on a Mac it is Strg , in the browser, whose own settings are ⌘ , and ⌘ , in the desktop app. Which letters browsers and systems leave free: `components/shellShortcuts.ts`.

---

## 5. Server dialogs (`components/ServerDialogs.tsx`, `components/invite.css`)

All are default 448px Modals; forms are columns with **gap 20**; button rows `flex justify-end gap 8` at the end of the body (not in the modal footer).

### 5.1 Add server (rail "+") (`ServerDialogs.tsx:48-109`, `invite.css:81-122`)

Title **"Server hinzufügen"** → two choice buttons (grid gap 8). Choice: flex, align start, gap 12, min-height 64, padding 12/16, border 1 border-strong, radius 7, bg panel, left-aligned; hover: border accent + bg hover. Icon 20 in accent-text, margin-top 2. Text column gap 2: strong 600 **14px**/1.3; small 12px/1.4 muted.
1. `PlusIcon` **"Server erstellen"** / "Mit #allgemein und einem Sprachkanal."
2. `LinkIcon` **"Server beitreten"** / "Mit einem Einladungslink oder Code. Vorlagenlinks gehen auch." (v0.30, GEL-142)
Choosing switches the title to "Server erstellen" / "Server beitreten" and shows the form with a **"Zurück"** ghost button.

### 5.2 Create server (`ServerDialogs.tsx:111-192`)

Title **"Server erstellen"**. Field **"Name"** (autofocus, maxLength 100, hint "Mit #allgemein und einem Sprachkanal."), FormError, optional picture (v0.30, GEL-115; picked and cropped as in server settings, **"Entfernen"** drops it), buttons ghost **"Abbrechen"** (or "Zurück", which keeps name and picture) + primary **"Erstellen"** (pending "Erstellen…"). The server is created first and the picture uploaded after; if the upload fails, one toast says so and the server stays. On success navigates to the server and opens the InviteDialog automatically.

Between name and picture (v0.30, GEL-142): **"Vorlage"**, a RadioCard per layout of `GET /api/templates`, "Leer" chosen first: "Leer", "Freunde", "Spielegruppe", "Lerngruppe". Under the name its channels (web: with their icons; native: "#allgemein, Wohnzimmer") and "Rollen: {names}". The name's hint shows only without layouts: while they load and when loading fails. From a template link (§3.7a) there is no choice, and "Abbrechen" closes the dialog.

### 5.3 Join server form (`ServerDialogs.tsx:199-265`, `invite.css:125-137`)

Field **"Einladungslink oder Code"**, placeholder **"Link oder Code einfügen"** (no autocorrect), hint **"Zum Beispiel: {origin}/invite/abcd2345efgh oder abcd2345efgh"** with this instance's address. Under it, only once `GET /api/directory` answered `enabled`, the link **"Keine Einladung? Server entdecken"** → `/discover` (v0.30, GEL-119). Dialog variant: buttons [ghost "Zurück"] + primary **"Weiter"**. Inline variant (welcome card): grid `1fr auto`, column gap 8, input + secondary **"Beitreten"**. Accepts full URL, host/invite/…, `/invite/<code>`, or a bare 12-char code from `abcdefghjkmnpqrstuvwxyz23456789`. Errors: empty "Bitte einen Einladungslink oder Code eingeben."; foreign host "Dieser Link gehört zu einem anderen Gelabber-Server."; else "Das sieht nicht wie ein Einladungslink aus." (`servers/inviteCode.ts:43-52`; parsing `inviteCode.ts:5-41`, codes are lower-cased first). Valid → navigate to `/invite/{code}` (§3.7). A template link (v0.30, GEL-142; full, without scheme or as a path) goes in the same field → `/template/{code}` (§3.7a); a bare code is always an invite's. For `http(s)://<host>/invite/<code>` of another host the error comes with a button **"{host} im Browser öffnen"** (v0.30, GEL-119): the host in punycode, over 32 characters without its start, the opened address only scheme, host and code; the web opens a new tab with `noopener`, the desktop app the system browser. Nothing is loaded from the other instance.

### 5.4 Category dialog (`ServerDialogs.tsx:272-348`)

Title **"Kategorie erstellen"** / **"Kategorie bearbeiten"**; field **"Name"** (autofocus, max 100); then (GEL-95, only for a server from v0.19 on) the channel dialog's **"Zugriff"** field (§5.5 3a, with its "Nur Inhaber" row but without "Einzelne Mitglieder" and "Sehen den Kanal": a category has no single members) with the hint "Neue Kanäle in dieser Kategorie übernehmen diese Auswahl." and a field **"Schreiben und Sprechen"** (the "Schreiben"/"Sprechen" trigger and checklist of §5.5 3b) with the hint "Für neue Kanäle: wer in Textkanälen schreibt und in Sprachkanälen spricht."; while editing, when channels of the category differ from those two selections in either list, an unchecked checkbox **"Auch auf {n} Kanäle übertragen"** ("Auch auf 1 Kanal übertragen") above a list of exactly those channels (a channel with single members differs, as applying drops them, GEL-99) (`HashIcon`/`SpeakerIcon` 12 + name); buttons "Abbrechen" + primary **"Erstellen"** / **"Speichern"**. Closes immediately (optimistic). Create sends `POST /servers/{id}/categories` `{name, limited?, role_ids?, send_limited?, send_role_ids?}`, editing `PATCH /categories/{id}` with only what changed, a list with its flag and roles (GEL-99); a checked box then sends `POST /categories/{id}/apply-access` `{channel_ids}` with the listed channels. Channels never follow the category later by themselves.

### 5.5 Channel dialog (`ServerDialogs.tsx:356-500`)

Title **"Kanal erstellen"** / **"Kanal bearbeiten"**.
1. (create only) fieldset: legend **"Kanaltyp"** (500 13px, margin-bottom 8) + grid 2 equal columns gap 8 of RadioCards (§1.9): `HashIcon 14` + **"Text"** / "Nachrichten, Dateien"; `SpeakerIcon 14` + **"Sprache"** / "Reden, Kamera, Live" (icon–label gap 6).
2. Field **"Name"** (autofocus, max 100); for text channels a live hint **"Wird gespeichert als #{slug}"** when the slug differs (lower-case, spaces/underscores → `-`, `#` dropped, runs collapsed). While what would be saved is the name of another channel of the server that the user sees, of either kind and whatever the case (GEL-178), the hint **"Es gibt schon einen Kanal mit diesem Namen"**, after " · " where the first one shows too; it is no error and does not hold back saving.
2a. (v0.31, GEL-186) Field **"Thema"**, for text and voice channels: the message editor of the welcome text, at least 2 rows, max 1024 characters with its counter, hint "Steht oben im Chat des Kanals. Formatierung, Links, @Namen, #Kanäle und Emoji gehen wie in Nachrichten, benachrichtigt wird niemand." Its suggestions for @, # and : open under the field, over the rest of the dialog; Esc closes them before the dialog. A blank one is no topic. Editing sends it only when it changed.
3. Select **"Kategorie"**: first option **"Ohne Kategorie"**, then categories.
3'. (v0.32, GEL-264) Select **"Inhaltswarnung"**, for text and voice channels: "Keine", "Spoiler", "18+", hint "Bevor jemand den Kanal zum ersten Mal öffnet, erscheint ein Hinweis." Editing sends it only when it changed.
3-voice. (GEL-158, editing or duplicating a voice channel) Field **"Benutzerlimit"** (digits, placeholder "Kein Limit"; blank is none), hint "1 bis 99 Personen, leer für kein Limit. Wer Mitglieder moderieren darf, kommt immer hinein.", error "Gib eine Zahl von 1 bis 99 ein oder lass das Feld leer."; then select **"Audioqualität"**: "Standard", "Hoch", "Musik", with what the chosen one sends as its hint (128, 192, 256 kbit/s; "Musik" says that stereo needs the own mode "Original / Musik"). Only what changed is sent.
3a. Field **"Zugriff"** (`ChannelAccessField.tsx`; desktop `screens/shell/access.rs`): a trigger drawn like the select that reads **"Alle Mitglieder"**, the chosen role names by position and then the single members' names joined with ", ", or **"Nur Inhaber"** (limited to nobody, or every chosen role deleted and member gone); it opens a checklist of "Alle Mitglieder" (muted dot), **"Nur Inhaber"** (no dot; GEL-99), and the roles with their dots; under them always "Rollen legst du in den Servereinstellungen an.", a link to Server settings > Rollen (web `/s/{id}/settings#server-settings-rollen`, desktop the same route and section; the dialog closes) for whom that section shows (`manage_server`), else plain text. Choosing a role clears "Alle Mitglieder"; unchecking the last role leaves "Nur Inhaber" (or the single members) and never opens the channel. Hint: "Nur diese Rollen sehen den Kanal. Mit „Alle Mitglieder“ sieht ihn jeder auf dem Server."
3a'. (GEL-99, from v0.19, while "Zugriff" is limited) **"Einzelne Mitglieder"**, hint "Sehen den Kanal auch ohne eine der Rollen.": the members added apart from the roles, one 48px row each (avatar 32, name, `CloseIcon` button "{name} entfernen"; the role editor's member row), then a search field "Mitglieder suchen" that, once it holds text, lists the server's members whose name holds it (accents and case ignored) as 36px rows (avatar 24, name; button "{name} hinzufügen", at most 6 rows high, then it scrolls) or "Niemand gefunden."; it never offers who already sees the channel (owner, administrators, holders of a chosen role, those added), nor a member without `view_channels` (GEL-103), who would not see it once added. A press, or Enter for the first, adds the member and empties the search.
3a''. (GEL-99) **"Sehen den Kanal"** with the count (muted, 6 after the label): who sees the channel with the dialog's unsaved choice, updating as rows are ticked: the owner (crown, `--lr-warning`) first, then administrators ("Administrator", 12px muted after the name), then the rest, each by name; 36px rows (avatar 24, name), at most 6 rows high, then it scrolls; at most 50 rows, then "und {n} weitere". With "Alle Mitglieder" it says "Alle {n} Mitglieder" instead of the rows, as long as every member holds `view_channels` (GEL-103); otherwise it lists who does.
3b. (GEL-92, only for a server from v0.19 on; one that has not named its version counts as older) Field **"Schreiben"** for a text channel, **"Sprechen"** for a voice channel (it follows "Kanaltyp" while creating): the same trigger and checklist, whose first row is **"Alle, die den Kanal sehen"**; all roles deleted reads **"Nur Administratoren"**. Hint: "Nur diese Rollen schreiben im Kanal. Mit „Alle, die den Kanal sehen“ schreibt jeder, der ihn sieht." / "Nur diese Rollen sprechen im Kanal. Mit „Alle, die den Kanal sehen“ spricht jeder, der ihn sieht." The owner and administrators always write and speak; `send_messages` and `speak` still apply on top.
4. FormError, then buttons ghost "Abbrechen" + primary "Erstellen"/"Speichern" (no pending label; dialog closes optimistically). While creating, "Zugriff" and "Schreiben"/"Sprechen" start with the chosen category's selections (GEL-95; "Zugriff" with no single members) and follow a change of "Kategorie" until either field is edited. Create sends `POST /servers/{id}/channels` `{name, kind: "text"|"voice", category_id: string|null}` (`ServerDialogs.tsx:420`, `servers/api.ts:55-60`) with both lists as shown; editing sends `PATCH /channels/{id}` with each list only when it changed (as sets). A list sent goes with all its fields (GEL-99): `limited`, `role_ids` and `member_ids` for "Zugriff", `send_limited` and `send_role_ids` for "Schreiben"/"Sprechen"; open is the flag `false` with empty ids, "Nur Inhaber" the flag `true` with empty ids. Roles deleted and members gone since the dialog opened drop out, the flag stays `true`. The type fieldset is a column gap 8 whose legend (500 13px/1.35) has margin-bottom 8 (`ServerDialogs.tsx:428-456`).

Once the server answers (GEL-178), a new text channel opens; a new voice channel is shown in the channel list: its category unfolds, its row scrolls into view and takes the focus with its ring, and nobody joins. On a phone the drawer closes for a text channel and opens for a voice channel, as a narrow desktop window opens its list. If the user has gone to another page before the answer, or the create failed, they stay where they are.

"Kanal duplizieren" (row menu, GEL-178) opens the create dialog with the channel's kind, category, topic, content warning, both access lists with single members, user limit and audio quality, all of them changeable. The name starts as the old one with "-2" (text) or " 2" (voice), or the next free number. The create request carries the lists, the topic and the content warning, so the copy of a limited channel is never open; a limit and a quality other than the default follow in a `PATCH /channels/{id}`. If that one fails, the channel stays and a toast says so.

### 5.6 Invite dialog (`components/InviteDialog.tsx:39-260`, `invite.css:1-78`)

Title **"Zu {server} einladen"**. Panel column gap 12:

| Row | Spec |
|---|---|
| link | flex gap 8: readonly input (`.ui-field`, flex 1, monospace `ui-monospace, SFMono-Regular, Menlo, Consolas` 13px, ellipsis, selects all on focus; shows "Link wird erstellt…" while creating) + primary CopyButton **"Link kopieren"** (initial focus) |
| status | flex, min-height 20: either InlineStatus or the terms summary 12px muted, e.g. **"gültig 7 Tage · unbegrenzt nutzbar"** (`servers/inviteTerms.ts:46-57`) |
| approval | v0.30 (GEL-153), where new members need approval and the link does not admit directly: 12px muted "Wer diesen Link öffnet, fragt den Beitritt erst an." |
| share | secondary button `ShareIcon 16` **"Teilen…"** only where a system share sheet exists (skip on desktop) |
| new-link error | 12px danger "Der neue Link konnte nicht erstellt werden. Der bisherige gilt weiter." |
| disclosure | margin-top 4, border-top 1, padding-top 12; summary inline-flex gap 4, min-height 32, 500 13px muted (hover text): **"Link-Optionen ändern"** + `ChevronIcon 14` rotated −90° (closed) / 0° (open) |
| chips | column gap 8, margin-top 8: caps label **"LÄUFT AB NACH"** (margin-top 8), ChipGroup "1 Stunde", "24 Stunden", "7 Tage" (default), "Nie"; caps **"WIE OFT NUTZBAR"**, ChipGroup "1", "5", "25", "Unbegrenzt" (default) |
| roles (v0.30, GEL-127) | only with `manage_server` and at least one role to give: caps label **"ROLLEN VERGEBEN"** (margin-top 8), a list of max-height 200 with one checkbox row each (min-height 36: box 20, role dot, name 13px), in role order: the roles below the own highest one whose flags one holds, never an administrator role. With one checked, 12px below the list "Wer diesen Link hat, bekommt diese Rollen."; where new members wait (GEL-157) also "Mitglieder mit einer Rolle haben keine Wartezeit.", unless members can pick every checked role themselves (GEL-163) |
| friends (v0.30, GEL-123) | border-top 1; caps label **"AN FREUNDE SENDEN"**; from nine friends on a search field; rows of min-height 48 in a list of max-height 250: avatar 32, name 600 13px over `@username` 12px muted, then sm **"Senden"**, or muted 13px **"Gesendet"** or **"Mitglied"** (already in the server). Deactivated friends are left out, the whole block without friends. "Senden" opens or creates the DM and posts the link as a message; the link then stays when the dialog closes, like a copied one. A failure puts its reason in place of the username, and "Senden" sends the same message (`nonce`) again |

Status messages: copied "Link kopiert · {summary}" (success), "Link wird erstellt…", "Kopieren fehlgeschlagen. Kopiere den Link manuell." (error), after a terms change "Neuer Link · {summary}". Summary words: expiry "gültig 1 Stunde/24 Stunden/7 Tage" or "unbegrenzt gültig"; uses "{n}-mal nutzbar" or "unbegrenzt nutzbar"; roles "vergibt 1 Rolle" / "vergibt {n} Rollen", left out without any. Create failure: LoadError "Der Einladungslink konnte nicht erstellt werden. {errorMessage}". Request: `POST /servers/{id}/invites` with body from `inviteInput` (`inviteTerms.ts:37-44`, `servers/api.ts:82-83`): `expires_in_hours` 1 / 24 / 168 (omitted for "Nie") and `max_uses` 1 / 5 / 25 (omitted for "Unbegrenzt"), and `role_ids` when roles are checked — default terms send `{"expires_in_hours":168}`. The summary is replaced by the InlineStatus while one is shown (`InviteDialog.tsx:208-211`).

---

## 6. Personal settings `/settings/{area}`

### 6.1 Frame (`pages/UserSettingsPage.tsx:42-185`, `pages/settings.css:1-127`, `pages/settingsAreas.ts`)

Sidebar `.settings-sidebar` (224px, panel, border-right):

| Element | Spec |
|---|---|
| brand line | 52px, padding 0 16, border-bottom, **"Einstellungen"** 700 16px ls −0.3px |
| scroll | padding `4px 8px 12px` |
| group heading | height 34, items aligned to bottom, padding `0 10px 7px`, caps 600 11px ls .06em muted: **"KONTO"**, **"APP"**; second group margin-top 8 |
| link | min-height 34, flex space-between, padding 0 10, radius 7, 14px muted |
| hover | bg hover, text |
| current | bg selected, text, weight 600, plus accent bar: 3px wide, from y=7 to bottom−7, at x=0, radius 0 3 3 0 |

Areas (order; `settingsAreas.ts:15-76`): Konto (`account`) → **Profil** (`profile`; v0.15, GEL-101: holds the former Profilkarte), **Sicherheit** (`security`), **Feedback** (`feedback`, v0.10: only while `GET /api/feedback/status` says `enabled`; while a reply is unread its row carries the 8px accent `.unread-dot` at its right end, padding 10, and its name gains ", neue Antwort"; native `screens/settings/mod.rs` `AREAS: [Area; 10]`); App → **Darstellung** (`appearance`, default for `/settings`), **Chat** (`chat`, v0.23, GEL-344), **Themes** (`themes`), **Audio** (`audio`), **Video** (`video`), **Benachrichtigungen** (`notifications`), **App** (`app`) (only when installable — hidden in the desktop app). User panel at bottom (shell spec). The addresses of v0.16 and earlier (`profil`, `profilkarte`, `konto`, `blockiert`, `darstellung`, `benachrichtigungen`) forward to these with `replace`, keeping query and fragment, so mails already sent still land (GEL-257).

Main: `.settings-screen` column: header `.lr-channel-header` with h1 **"Einstellungen"** (gap 4); beside the sidebar the h1 is `sr-only` (the sidebar title names the page) and the header is an empty 52px bar with its bottom rule; on a phone (list first) it shows with the back button, then a scroll area containing `.settings-area`: max-width **1040**, padding **32 40 48** (left-aligned). Content width **912 @1280**, **960 @1600** (1312 − 80 > 1040 − 80).

Area heading (margin-bottom 24): title row flex wrap gap 8/12: h2 label 600 **20px**/1.25 ls −0.01em + scope badge (§1.11; accent tone **"FÜR DEIN KONTO"** or neutral **"NUR DIESES GERÄT"**); description p margin-top 6, max 60ch, 14px/1.5 muted.

| Area | Badge | Description |
|---|---|---|
| Profil | Für dein Konto | Name, Bild und Profilkarte: so sehen dich andere. |
| Sicherheit | Für dein Konto | Passwort ändern und überall abmelden. |
| Darstellung | — (per group) | Farbschema, Textgröße und Bewegung. |
| Chat (`chat`, v0.23) | none, its groups say it | Nachrichten schreiben und lesen. (Group **"Beim Schreiben"**, Nur dieses Gerät, with the switch **"Emoticons wie :) in Emojis umwandeln"**, off by default, hint "Beim Senden, für :) :D ;) :( und <3."; web only (GEL-100): group **"Reaktionen"**, Nur dieses Gerät, with the row **"Standardreaktion"**, hint "Auf Touchscreens reagiert ein Doppeltipp auf eine Nachricht damit.", and a 44x44 button with the emoji, 👍 by default, that opens the emoji picker; group **"Meine Tippanzeige"** (GEL-81), Für dein Konto: "Punkte" / "Pulsieren" / "Stehende Punkte", below them the line others see, "{name} tippt…" with its dots, and the hint "So sehen andere, dass du schreibst."; not shown on a v0.22 server; group **"Spoiler anzeigen"** (GEL-112), Nur dieses Gerät: see ui-chat §13.10) |
| Themes | Für dein Konto | Farbpaletten und eigene Themes. |
| Audio | Nur dieses Gerät | Mikrofon, Lautsprecher und Lautstärke. |
| Video | Nur dieses Gerät | Kamera, Live gehen und Bildqualität. |
| Benachrichtigungen | — (per group) | Hinweise auf neue Nachrichten. |
| Feedback | Für dein Konto | Was du geschickt hast und die Antworten darauf. |
| Erweitert (`advanced`, v0.22) | Für dein Konto | Konto-ID für Support-Anfragen. (The account ID with **"Konto-ID kopieren"**.) |
| App | — | Gelabber als App installieren. (Native app: listed when it has content; subtitle "Updates und was beim Schließen des Fensters passiert.", without a tray "Updates dieser App."; the update switch, state and install, and close-to-tray with a tray.) |

Shared building blocks (`settings.css:129-270`): `.settings-form` column gap 20, max-width 560. Group (`components/SettingsGroup.tsx`): fieldset, legend flex wrap gap 6/10, margin-bottom 8, 600 16px/1.3 + scope badge; consecutive groups 32px apart. `.settings-row` (a Switch row): min-height 64, padding-y 12, border-bottom 1 border, gap 18; description small line-height 1.5, margin-top 2. `.settings-hint` 12px/1.5 muted. `.settings-actions` flex wrap centre gap 8/12. `.settings-row-noted`: a switch row with a note boxed under it (padding-bottom 12, border-bottom 1 border; the switch row inside has no rule); `.settings-row-note`: padding 10/12, radius md, bg surface, muted meta 12px/1.5, and the switch is `aria-describedby` its status line. `.settings-danger`: max 560, margin-top 40, padding-top 24, border-top. Loading area body: 4 skeleton rows; load failure "Dieser Bereich konnte nicht geladen werden.".

Sections with an address (v0.31, GEL-210; `pages/settingsSection.ts`, native `settings/section.rs`): `/settings/audio#` with `input`, `output`, `voice-processing` (opens the disclosure), `diagnostics`; `/settings/security#` with `password`, `passkeys`, `two-factor`, `devices`, `delete-account`. Since GEL-200 also `/settings/appearance#` with `language`, `color-scheme`, `view`; `/settings/video#` with `camera`, `live`; `/settings/notifications#` with `messages`, `reactions`, `live`, `servers`, `lock-screen`; `/settings/privacy#` with `requests`, `trusted-domains`. The page scrolls the section's heading to the top (margin 16) and focuses it, also when it loads later or what is above it still grows, until the reader scrolls, clicks or types.

### 6.2 Profil (`pages/ProfileForm.tsx`, native `screens/settings/card.rs`; `settings.css:219-261, 366-492, 653-699`)

Container ≥760px (true at 1280 and 1600): grid `minmax(0,1fr) 320px`, gap 40; form left (**552px @1280**, 600 @1600), preview right **320px**, sticky top 24. ("Ganze Karte" toggle hidden on desktop.)

Preview = ProfileCardView (§8.1) of the form state.

Form (`.settings-form`, gap 20). One rule for images: uploading or removing the picture (upload or link alike) or the banner saves at once with an InlineStatus; every text field, the avatar link included, waits for the save bar.
1. Field **"Name"** (max 64); the preview shows the typed name. Then (v0.22) field **"Benutzername"**, hint "Andere finden dich damit. Du kannst ihn zweimal in 7 Tagen ändern. Der alte bleibt 30 Tage für dich reserviert."; the limit's error names when it goes again.
2. **"Profilbild"** label, then a row (flex centre gap 16): Avatar **lg 64** (the typed link after 400ms, else initials) + sm secondary **"Bild hochladen"** (pending "Lädt hoch…"; png/jpeg/webp/gif), when a picture is saved sm ghost **"Entfernen"** (pending "Entfernt…"), InlineStatus **"Profilbild gespeichert."**. Image errors: "Das Bild ist zu groß (höchstens 20 MB)." / "Dieses Bild kann der Browser nicht lesen. PNG, JPEG, WebP oder GIF gehen." (`auth/avatarImage.ts`). Native: a file dropped on the banner block is the banner, anywhere else on the page the picture.
3. Field **"Avatar-URL"** (type url, placeholder "https://…" or "Hochgeladenes Bild"); hint "Eine URL hier ersetzt das hochgeladene Bild." (uploaded) / "Wird bei jedem Aufruf von der fremden Seite geladen."
4. **"Banner"** label, then actions: sm secondary **"Bannerbild hochladen"** (pending "Lädt hoch…"), sm ghost **"Bannerbild entfernen"** (if set), InlineStatus "Banner gespeichert."; hint **"Wird auf 3 : 1 zugeschnitten und sofort gespeichert."**
5. Two columns (gap 20): colour fields **"Bannerfarbe"** and **"Akzentfarbe"**: swatch button 48×36 (padding 2, border 1 border-strong, radius 5, colour picker), value text (12px muted) `#rrggbb` or **"Standard"**, and when set an IconButton sm `CloseIcon 16` "{Label} zurücksetzen". Unset swatch shows what the card uses (banner: accent colour or accent 65%/panel mix; accent: theme accent). Picker start colour when unset `#7c6cf2`.
6. fieldset **"Avatar-Rahmen"**: grid `repeat(auto-fill, minmax(76px,1fr))` gap 8; option: column centre gap 8, padding 12/6/8, border 1 border, radius 7, 12px; avatar md 36 with the decoration; label **"Keiner"**, **"Ring"**, **"Leuchten"**, **"Regenbogen"**, **"Sterne"**; hover bg hover; checked border accent + 1px accent ring.
   Then (GEL-335) chips **"Effekt"** (**"Keiner"**, **"Schimmer"**, **"Sterne"**, **"Konfetti"**; hint "Läuft einmal, wenn jemand dein Profil öffnet."), chips **"Kartenrahmen"** (**"Keiner"**, **"Linie"**, **"Doppellinie"**, **"Verlauf"**) and the switch **"Karte einfärben"** ("Mischt deine Akzentfarbe in Hintergrund und Rand."; without an accent colour "Wirkt erst, wenn du oben eine Akzentfarbe gewählt hast."). A value the client does not know shows as "Keiner" and stays until another is picked. In the preview the effect rests.
7. Field **"Pronomen"** (max 40, placeholder "z. B. sie/ihr").
8. Field **"Status"** (max 80, hint "Steht in der Mitgliederliste unter deinem Namen.").
9. **"Über mich"** textarea, `rows=4` → **100px** tall (4×21 + 14 padding + 2 border, above the 88 min), vertical resize; then optional field error, then a row with the counter "{n} / 300 Zeichen" (12px/1.4 muted; danger colour when over) and at its end the 32px icon button "Emoji einfügen", which opens the emoji picker with the standard emoji only; a pick replaces the selection or goes in at the caret, and Shift keeps the picker open (GEL-87) (`ProfileForm.tsx`).
10. FormError.
11. Save bar: when dirty becomes sticky bottom 12, padding 10/12/10/16, border, radius 10, bg elevated, shadow-2, flex wrap gap 8/12: text **"Ungespeicherte Änderungen"** (500 13px, flex 1) + ghost **"Verwerfen"** + primary **"Speichern"** (pending "Speichern…"); InlineStatus "Gespeichert." after save.
Leaving the area while dirty → confirm (§2.2).

At the end of the area **"Abzeichen"** (v0.29, GEL-106, `components/ProfileBadges.tsx` `BadgeOverview`, desktop `screens/settings/badges.rs`): margin-top 16, padding 16, border 1, radius 10; h2 title-sm, the hint muted, then every badge there is, also those the person does not have, gap 12: the badge centred in 36, gap 12, its name 600 14px/24 and under it how one gets it, 13px muted.

### 6.3 Sicherheit (`ProfilePage.tsx:297-408`)

Form: hint "Angemeldet als **{email}**" (email 600 text colour); PasswordField **"Aktuelles Passwort"**; PasswordField **"Neues Passwort"** (hint "Andere Geräte werden dabei abgemeldet."); FormError; primary **"Passwort ändern"** (pending "Ändern…") + InlineStatus "Geändert. Andere Geräte sind abgemeldet.". Danger section: h3 **"Überall abmelden"** (600 16px), hint "Beendet jede Anmeldung, auch auf diesem Gerät." (margin 4 0 12) + danger-outline **"Auf allen Geräten abmelden"** (confirm §2.2).

### 6.4 Darstellung (`pages/AppearanceSettings.tsx:16-154`, `settings.css:272-364`)

Group **"Sprache"** [FÜR DEIN KONTO]: the language cards and their hint, then
- Stacked row **"Zeitformat"** (v0.32, GEL-260): a select with **"Passend zur Sprache"** (default), **"12 Stunden"**, **"24 Stunden"**; the small text shows the effect: "Uhrzeiten sehen so aus: 14:30" / "… 2:30 PM". Stored with the account as `time_format` (`PUT /api/me/locale`), applies at once on every open device (`tf` frame), and goes back when it could not be saved. The status line below is the language's. The desktop app hides the row on a v0.31 server.

Group **"Farbschema"** [FÜR DEIN KONTO]:
- Three mode cards in a grid of 3 equal columns, gap 12, max-width 640, margin-top 4 → each **205.3px** wide. Card: grid `auto 1fr`, gap 10, padding 10/12/12, border 1 border-strong, radius 7, bg panel; hover bg hover; checked: border accent + inset 1px accent (2px total); keyboard focus outline 2px focus offset 2.
  - Row 1 (spans both columns): swatch 56px tall, border 1 (preset border colour), radius 5, bg preset background; left 30% strip in preset panel; text bar at top 14, left 40%, 40%×6, radius 3, opacity .8 in preset text; accent bar at bottom 12, left 40%, 24%×10, radius 3 in preset accent. Colours come from the built-in presets (dark: bg `#17191a`, panel `#1d2021`, text `#eef0ee`, accent `#f3b752`, border `#2c3032`; light: `#f8f5f0`, `#f4f0e9`, `#252829`, `#e8a638`, `#dcd6cc`). "System" swatch = left half light swatch, right half dark swatch (inner borders removed).
  - Row 2: radio (§1.8, margin-top 1) + label/hint: **"Hell"** / "Gelabber Hell"; **"Dunkel"** / "Gelabber Dunkel"; **"System"** / "Folgt dem Gerät".
- Hint line (margin-top 10, 12px muted): optional "Gerade aktiv: {theme name}. " + link **"Weitere Themes"** (accent-text, underlined).
- InlineStatus "Gespeichert." / "Nicht gespeichert – erneut versuchen".

Group **"Ansicht"** [NUR DIESES GERÄT] (groups sit directly in `.settings-area`, not in a 560px `.settings-form`, so these rows and their bottom borders span the full content width: **912 @1280 / 960 @1600**; `AppearanceSettings.tsx:120-151`):
- Stacked row (min-height 64, padding-y 12, border-bottom, column gap 10): **"Textgröße"** + small "Gilt für die ganze Oberfläche."; a select with eight options **"75 %"**, **"90 %"**, **"Normal (100 %)"** (default), **"112,5 %"**, **"125 %"**, **"150 %"**, **"175 %"**, **"200 %"** (en "75%" … "Normal (100%)" … "200%"); stored under `uiScale` as `75`, `90`, `compact`, `standard`, `large`, `150`, `175`, `200` (an older version reads a key it does not know as `compact`). Applies zoom instantly. While the window is too narrow for the chosen size (see the reading rules), a hint under the select: "Dieses Fenster ist zu schmal für {chosen}. Bis es breiter ist, gilt {drawn}." / "This window is too narrow for {chosen}. Until it is wider, {drawn} is used.", both step labels.
- Desktop app: Strg+Plus (or Strg+=), Strg+Minus and Strg+0, on the keypad too, step the same setting up, down and back to Normal on every page, but not while a key is being recorded; the image viewer keeps plain + − 0 for its picture. Screen readers hear "Textgröße: {size}" / "Text size: {size}". The shortcut overview lists them as "Text größer", "Text kleiner" and "Text in normaler Größe (100 %)".
- Stacked row **"Nachrichtenanzeige"** (v0.31, GEL-240): a select with **"Gemütlich"** (default) and **"Kompakt"**; stored under `messageDisplay` as `cozy`, `compact`. The small text says what the chosen option does: "Mit Avatar, Name und Zeit über dem Text." / "Zeit, Name und Text in einer Zeile, ohne Avatare."
- Stacked row **"Textgröße der Nachrichten"** (v0.31, GEL-240) + small "Gilt nur für den Text der Nachrichten, zusätzlich zur Textgröße der Oberfläche."; a select with **"87,5 %"**, **"Normal (100 %)"** (default), **"112,5 %"**, **"125 %"**; stored under `messageScale` as `87.5`, `100`, `112.5`, `125`.
- Stacked row **"Dichte"** (en "Density", GEL-236) / "Zeilenhöhe und Abstände der Server-, Kanal- und Mitgliederliste. „Kompakt“ macht auch Sprachkanäle enger.": a ChipGroup with **"Kompakt"**, **"Komfortabel"** (default), **"Geräumig"** (en "Compact", "Comfortable", "Spacious"); stored under `density` as `compact`, `comfortable`, `spacious`. Without `density`, the older switch `compactRooms: true` reads as `compact`. What each step measures: ui-tokens-shell.md §1.7.
- Switch row **"Teilnehmernamen immer anzeigen"** / "Sonst zeigt die Kanalliste ab 9 Personen in einem Sprachkanal nur ihre Avatare." (v0.25, GEL-165)
- Web only: switch row **"Datensparen beim Hochladen"** / "Auf Touchscreens werden Bilder aus „Fotos & Videos“ und „Kamera“ auf höchstens 2048 Pixel verkleinert. „Datei“ lässt sie unverändert." Off by default, stored under `uploadSaver` (v0.31, GEL-345; ui-chat.md §21.5).
- Stacked row **"Farbsättigung"** (en "Colour saturation", v0.32, GEL-248) / "Macht die Farben jedes Themes blasser, auch die für Online, Warnungen, Fehler, Live und Rollen.": a select with **"100 %"** (default), **"75 %"**, **"50 %"**, **"0 % (Graustufen)"**; stored under `saturation` as `100`, `75`, `50`, `0` (an unknown value reads as `100`). It applies at once to the page, the theme previews and the swatches; pictures, custom colours of people and the app icon keep theirs. How the colours fade: ui-tokens-shell.md §1.1.
- Web only: switch row **"HDR-Helligkeit begrenzen"** (en "Limit HDR brightness", GEL-255) / "Zeigt HDR-Bilder und HDR-Videos nicht heller als die Oberfläche." Off by default, stored under `hdrLimit`; shown only where the browser supports `dynamic-range-limit`, which it sets to `standard` for the whole page. The desktop app draws every picture in standard range.
- Stacked row **"Bewegung reduzieren"**: a select with **"Dem System folgen"** (default), **"Reduzieren"**, **"Nicht reduzieren"**; stored under `motion` as `system`, `reduce`, `full` (GEL-252). Without `motion`, the older switch `reducedMotion: true` reads as `reduce`. The small text says what the chosen option does: "Animationen richten sich nach der Einstellung deines Geräts." / "Animationen stehen still, auch wenn dein Gerät sie erlaubt." / "Animationen laufen, auch wenn dein Gerät sie reduziert." Desktop app, where the system's setting cannot be read (macOS, a Linux desktop whose settings portal does not tell): "Gelabber kann die Einstellung deines Geräts hier nicht lesen, deshalb laufen Animationen."
- Stacked row **"App-Symbol"** (GEL-214): the chosen icon 37×37, radius 7, gap 10, then a select with **"Bernstein"** (default), **"Hell"**, **"Dunkel"**; stored under `appIcon` as `amber`, `light`, `dark` (an unknown value reads as `amber`). It changes the logo on the start screen and the sign-in pages. Web: "Gilt für das Logo beim Start und beim Anmelden. Das Symbol der installierten Web-App bleibt gleich."; favicon and notifications keep the default too. Desktop app: "Gilt für das Logo beim Start und beim Anmelden und, wo das System es zulässt, für das Fenster und den Infobereich." (`platform.md`).
- Web only: below the rows the link **"Tastatur und Barrierefreiheit"** (en "Keyboard and accessibility", GEL-255), 12px, accent-text, underlined, to `/de/barrierefreiheit` or `/en/accessibility` in a new tab.

Group **"Nachrichten"** [FÜR DEIN KONTO] (v0.32, GEL-244; `MessageSettings`, desktop `screens/settings/messages.rs`; address `/settings/appearance#messages`), 32 below. A choice shows at once on every device; InlineStatus "Gespeichert." / "Nicht gespeichert – erneut versuchen", after a failure the switch goes back:
- Switch row **"GIFs automatisch abspielen"** (default on) / "Wenn aus, spielen GIFs und animierte Bilder erst, wenn du auf sie zeigst oder sie startest."
- Switch row **"Link-Vorschauen anzeigen"** (default on) / "Wenn aus, siehst du nur den Link."
- Switch row **"Reaktionen anzeigen"** (default on) / "Wenn aus, siehst du unter Nachrichten keine Reaktionen, auch deine eigenen nicht. Reagieren kannst du weiterhin."

### 6.5 Themes (`theme/ThemesPanel.tsx:118-604`, `theme/themes.css`, `theme/ThemePreview.tsx`)

Vertical order: toolbar → (sync box) → (contrast hint) → device switch → notice → filter chips → two-column layout → footnote.

- Toolbar (flex space-between wrap gap 12/16): sm secondary **"Als eigenes Theme kopieren"**, sm secondary **"Importieren"** (accepts `.json`; max 64 KiB; errors "Die Datei darf höchstens 64 KiB groß sein.", "Die Datei enthält kein gültiges JSON.", "Das Theme-Format ist ungültig oder wird noch nicht unterstützt.").
- Device switch row (GEL-220): **"Auf diesem Gerät ein anderes Theme verwenden"** / "Dieses Gerät zeigt das Theme deines Kontos."; on: "Was du hier wählst, gilt nur auf diesem Gerät. Dein Konto behält „{name}“." While it is on, the gallery and Darstellung choose the theme of this device only; own themes and the pair of "System" still belong to the account.
- Switch row (v0.32, GEL-232): **"Akzentfarben von Servern verwenden"** / "Hat ein Server eine eigene Akzentfarbe, ersetzt sie dort die deines Themes."; on at first, saved in the account at once.
- Sync box (`themes.css:404-416`; margin-top 16, padding 12/14, bg panel, border, radius 5, 13px/1.5): "Wird mit deinem Konto synchronisiert …" or the error; buttons sm "Erneut versuchen"/"Erneut anwenden" and "Gespeicherten Stand laden".
- Contrast hint (v0.32, GEL-248), a box like the sync box, read out as a status: **"Dein Gerät ist auf mehr Kontrast eingestellt."**, sm **"„{name}“ verwenden"** and sm ghost **"Nicht jetzt"**. It shows while the system asks for more contrast and the theme shown is not a high-contrast one; {name} is the high-contrast preset of that theme's mode. The first button applies it as a card of the gallery would (this device or the account); nothing switches by itself. "Nicht jetzt" hides the hint on this device until the system stops asking and asks again. Web: `prefers-contrast: more`. Desktop app: a Windows contrast theme (`SPI_GETHIGHCONTRAST`), on Linux `contrast` of the settings portal; macOS does not tell, so it shows no hint.
- Notice: InlineStatus, margin-top 12 when not empty ("„{name}“ angewendet.", "Theme gespeichert und angewendet.", "Theme gelöscht.", "Nicht gespeichert – erneut versuchen").
- Filter ChipGroup (margin 20 0 16): **"Alle"**, **"Hell"**, **"Dunkel"**, **"Eigene"**.
- Layout (viewport > 1180px — true at 1280/1600): grid `minmax(0,1fr) minmax(280px,340px)`, gap 24 → workbench **340px**; gallery **548px @1280** / **596px @1600**. ≤1180px: one column, workbench below, not sticky.
- Gallery: grid 2 columns gap 12 → card width **268px @1280** / **292px @1600**. Radiogroup with roving focus.
  - Theme card (`themes.css:47-131`): column, clip, border 1 border-strong, radius 7, bg panel, left text; hover bg hover; selected: border accent + inset 1px accent and a 22px accent circle at top 8/right 8 with `CheckIcon 14` in accent-ink. Content: small preview (115px tall, see below) → description (padding 12, border-top 1 border-strong): name 700 13px; "Dunkel · Klar" style line 12px muted margin-top 4 (styles: Klar/Weich/Terminal); 4 swatch dots 14px (bg, surface, text, accent) with 1px border-strong, gap 5, margin-top 10. Active theme: **"Aktiv"** at bottom 12/right 10, 600 11px accent-text.
  - System card (first, only in "Alle"): min-height 180, padding 18, gap 9, column centred **vertically only** (text stays left-aligned): `ScreenIcon 32` accent-text, strong **"System"** (700 **16px**/1.5 — inherited page size; only the description `strong` is set to 13px), 12px muted **"Folgt dem Gerät"** (`ThemesPanel.tsx:362-370`, `themes.css:122-133`).
  - Desktop app only: a card **"Farben deines Desktops"** after "System", while the desktop has colours of its own (Omarchy, KDE, or an accent colour) or this device already shows them. Choosing it sets the theme of this device.
  - Empty "Eigene": "Keine eigenen Themes." (13px/1.6 muted).
- Workbench (sticky top 0, column gap 16): eyebrow caps **"VORSCHAU"** / **"DEIN ENTWURF"**; h3 (margin-top 4, 600 16px) theme name, "Wie dein Gerät" for System, "Neues Theme" for an unnamed draft; for System two selects side by side **"Hell"** and **"Dunkel"** with every theme of that mode, hint "Welches Theme erscheint, wenn dein Gerät hell oder dunkel ist."; large preview; contrast box when issues (margin-top 16, padding 12/14, panel, border, radius 5, 13px/1.5: strong **"Kontrast prüfen"**, issue lines muted margin 6 0 — "Text ist auf mindestens einer Fläche schwer lesbar.", "Sekundärtext braucht mehr Kontrast.", "Schrift auf der Akzentfarbe ist schwer lesbar.", "Links in der Akzentfarbe heben sich zu wenig ab.", "Rahmen von Eingabefeldern heben sich zu wenig ab.", "Text in den Seitenleisten ist schwer lesbar.", "Sekundärtext in den Seitenleisten braucht mehr Kontrast." — each text is measured only on the areas it is drawn on, on a gradient at both ends and in the middle — then, in a draft with a gradient, "Ein Theme mit Verlauf lässt sich erst speichern, wenn alles darauf gut lesbar ist.", plus sm **"Kontraste verbessern"** in a draft).
  - Without draft: sm buttons **"Als eigenes Theme kopieren"**, [custom only] **"Bearbeiten"**, danger-outline **"Löschen"**, then **"Exportieren"** (downloads `{name}.gelabber-theme.json`) and **"Senden an …"** (GEL-224): the dialog "Theme senden an …" with the picker of one conversation, among those the user may send files in; the file goes there with the theme's name as the text, by the normal upload.
  - Draft editor (`themes.css:338-403`): column gap 16; labels column gap 6 12px; inputs/selects min-height 40, border 1 border-strong, radius 5, padding 8, bg **panel**: **"Name"** (max 60); pair (2 cols gap 10) **"Modus"** (Dunkel/Hell) and **"Stil"** (Klar/Weich/Terminal); fieldset legend **"Farben"** (600 13px, mb 10): sm **"Zufällige Farben"** (GEL-224; new values for all eight colours that pass the contrast check, mode and style stay, nothing is saved), then a 2-column grid (gap 10) of 8 colour fields in order **Hintergrund, Seitenleiste, Flächen, Serverleiste, Text, Sekundärtext, Akzent, Rahmen**: each label text + row (gap 5): colour swatch 32×36 (padding 2, panel bg, border-strong, radius 5) + hex input (monospace 11px, padding 5). Then the switch **"Eigene Textfarben für die Seitenleisten"**, which adds the fields **"Seitenleisten: Text"** and **"Seitenleisten: Sekundärtext"**. Then (v0.32, GEL-229) the switches **"Verlauf im Hintergrund"**, **"Verlauf in den Seitenleisten"** and **"Verlauf im Akzent"**; each adds a colour field "{Hintergrund|Seitenleiste|Akzent}: zweite Farbe" and beside it a select "…: Richtung" (Oben, Oben rechts, Rechts, Unten rechts, Unten). A high-contrast theme has them off and disabled: "Themes mit hohem Kontrast zeigen keine Verläufe." While text on a gradient is hard to read, "Speichern und anwenden" is disabled. Buttons: primary **"Speichern und anwenden"**, secondary **"Anprobieren"** (the app shows the draft and follows its edits; leaving the settings then asks nothing, the draft is still there afterwards) and **"Senden an …"**, ghost **"Abbrechen"**. Web only, where the browser has `EyeDropper`: a pipette button in every colour field. New theme name: "{orig ≤48 chars} – Eigene".
- ThemePreview (large; drawn with **the previewed theme's own variables**; `ThemePreview.tsx:4-67`, `themes.css:173-291, 460-498`): grid columns 30%/70%, rows `1fr auto`, min-height 240, border 1 border, radius 7, theme font, shadow-card.
  - Sidebar (panel, padding 16/10, gap 15, border-right): "Gelabber" (700 16px), "KANÄLE" (10px muted), selected item (bg selected, accent-text, radius 5, padding 8/5, 11px) `ChatIcon 12` "Übersicht", then "# allgemein" (`HashIcon 12`), "Wohnzimmer" (`SpeakerIcon 12`) at 10px muted, icon gap 4.
  - Chat (bg = the previewed theme's `--lr-bg`, padding 14, column gap 16; composer pushed to the bottom with margin-top auto): header "# allgemein" (12px bold) + "Allgemeiner Chat" (10px muted); two messages (gap 8, 11px): avatar box (surface, radius 7, padding 7, 9px "MA"/"DU"), name bold "Mara"/"Du" + small 9px muted "18:42"/"18:43" (on the account's clock, so "6:42 PM" on a 12-hour one), text "Wer ist heute Abend dabei?" / "Bin im Wohnzimmer." (margin-top 4); composer at bottom (surface, muted, border, padding 9, 10px, radius 5, space-between): "Nachricht an #allgemein" + bold accent-text "Senden".
  - Footer (spans, panel, border-top, padding 10, 10px, space-between): 6px online dot + "Verbunden · Wohnzimmer"; pill "Mikrofon an" (accent bg, accent-ink, radius 5, padding 5/8, 500).
  - Small variant (gallery, 115px fixed height, no border/radius): sidebar padding 10/6 gap 7, "Gelabber" 8px, spans 5px, selected 6px padding 4/2, icons 7px; chat padding 8 gap 7, header 7px (subtitle hidden), messages 6px gap 4 (only the first message; times hidden), avatar 5px padding 4, composer 5px padding 5; footer hidden.
- Preview bar while a theme is tried on (GEL-224; a card of the gallery, the editor's draft or a theme file in a chat; `theme/ThemePreviewBar.tsx`, native `settings/themes/preview.rs`): a top notice on every page, under the others: "„{name}“ wird angezeigt" + primary **"Behalten"** + **"Zurück"**. The whole app shows the theme meanwhile; nothing is stored. "Behalten" applies a card's theme, saves the draft, or saves a file's theme as a new own one (at 50 own themes the error toast, nothing else). "Zurück", Esc (before what Esc does on the page or in the message list), a theme chosen in Darstellung (also the one in use), signing out, another account and a reload end it.
- Footnote (margin-top 24, 13px/1.6 muted): "Mit deinem Konto synchronisiert." (or "Deine Themes gehören zu deinem Konto.") + " Paletten nach " + underlined link "Omarchy" + ", für Gelabber angepasst."

### 6.6 Audio / Video (`voice/VoiceSettings.tsx:69-516`, `voice/settingsLayout.tsx`, `voice/quality.css:92-289`, overrides `pages/settings.css:584-614`)

Form: column gap 20, max-width **720** (container 720 > 480 → two-column rows at 1280/1600). Overrides inside settings: every `<button>` min-height 36 and **text colour accent-text**; selects full width with bg **surface** and border-strong.
- Group (`.media-group`): head (flex baseline space-between, gap 12, padding-top 6): h3 600 12px/1.4 **subtle**; optional value pill (padding 2/8, radius 5, bg selected, accent-text, 12px).
- Row (`.media-row`): grid `136px 1fr`, column gap 16, row gap 6, padding 12/0, border-bottom (none on a group's last row); label 500 13px text, padding-top 8; control column gap 8. Hints 12px/1.4 muted. SwitchLine: hint text left, switch right, min-height 36, gap 16.

Audio area content (strings verbatim; desktop-app variants where they differ):
- **Eingabe**: "Mikrofon" device select (first option = system default); "Mikrofonverstärkung" slider 0–200 %, scale "0 %"/"100 %"/"200 %", hint "100 % fügt keine Verstärkung hinzu."; "Senden" ChipGroup **"Sprachaktivierung"** / **"Push-to-Talk"** + hint "Das Mikrofon sendet, sobald du sprichst." / "Das Mikrofon sendet nur, solange du die Taste hältst."; (PTT) "Taste" sm button "Taste festlegen" / key name / "Taste oder Maustaste drücken … (Esc bricht ab)", hint "Ohne Taste bleibt dein Mikrofon in Anrufen stumm."; (PTT) "Nachlaufzeit" slider "{n} ms", hint "So lange sendet das Mikrofon nach dem Loslassen weiter."; "Rauschfilter" RadioCards (column gap 6; `voice/settings.ts`; the options say only which, GEL-515): **"Standard"** / "Lokale Rauschunterdrückung (RNNoise)", **"Stark"**, **"WebRTC-Filter"** / "Rauschunterdrückung und Auto-Gain von WebRTC" (web: **"Browserfilter"** / "Rauschunterdrückung und Auto-Gain deines Browsers"), **"Aus (Original / Musik)"** / "Stereo sofern unterstützt, ohne Rauschfilter, Auto-Gain oder Sprechpausen-Erkennung"; then status line + sm button **"Mikrofon testen"**.
- **Ausgabe**: "Lautsprecher" select; "Anrufe" slider (0 % … 100 % middle … max), hint "Über 100 % wird der Ton digital verstärkt."; "Live-Ton" slider + Switch "Live-Ton stummschalten", hint "Der Ton von Lives hat eine eigene Lautstärke. Taub schaltet auch diesen Ton aus."; "Live-Ton absenken, wenn jemand spricht" SwitchLine with the chips "Leicht", "Mittel", "Stark" and the Switch "Auch wenn du selbst sprichst" (ui-voice.md §6.5); on Windows and Linux "Andere Programme leiser stellen, wenn jemand spricht" SwitchLine with the same chips (GEL-263, ui-voice.md §6.5); "Signaltöne" SwitchLine "Unten wählst du, welche Töne du im Anruf hörst.", field label (12px subtle) "Lautstärke der Signaltöne" + slider (default 35 %), hint "Nutzt die Wiedergabelautstärke. Signaltöne spielen auf dem gewählten Ausgabegerät.", then per group of sounds a Switch and a sm button with a play icon per sound (ui-voice.md §10).
- Disclosure (`quality.css:226-280`; in settings it is collapsed; border 1 border, radius 7; summary flex centre gap 12, min-height 44, padding 0 14, 600 13px text, hover bg hover; **leading** chevron = 6×6 box with 2px right+bottom borders in currentColor, rotated −45° (points right) closed / 45° (points down) open, 180ms; then title; then right-aligned (margin-left auto) small "Für Musik oder Lautsprecher" 12px/1.4 subtle; body padding 0 14, last row no border): title **"Echo und WebRTC-Filter"** (web: "Echo und Browserfilter"); rows "Echo" ("Echo-Unterdrückung (AEC). Bei Lautsprechern empfohlen. Für Musik mit Kopfhörern kannst du sie ausschalten."), on Windows "Echo-Unterdrückung für den ganzen Systemton" and "System-Tonverarbeitung umgehen" (GEL-263, ui-voice.md §6.5), "Rauschunterdrückung" (GEL-515; only in WebRTC-filter mode: "Rauschunterdrückung von WebRTC."), "Auto-Gain" (not in Original: "Auto-Gain von WebRTC. Gleicht leise und laute Mikrofone auf einen hörbaren Pegel an.").

Video area content:
- **Kamera** [pill "Automatisch" or "1080p · 60 FPS"]: "Gerät" select; "Vorschau": the own camera while the page is open (ui-voice.md §6.5); "Vorschau vor dem Einschalten" switch; "Qualität": two selects side by side (grid 2 cols gap 12) with 12px subtle labels "Auflösung" ("Auto (bis 1080p)", "…p", "4K · 2160p") and "Bildrate" ("Auto (bis 30 FPS)", "{n} FPS"); apply note "Auf den laufenden Stream angewendet." / "Bitrate und FPS-Limit gelten sofort. Die Auflösung gilt ab dem nächsten Stream."
- **Live** [pill]: "Qualität" as above + hint "Höhere Werte brauchen mehr Rechenleistung und Upload. Die erreichbare Qualität hängt von Quelle, Gerät und Verbindung ab."; "Text scharf halten" SwitchLine (off by default, GEL-26); "Neue Lives automatisch ansehen" SwitchLine (off by default, GEL-222; ui-voice.md §9); (if app audio capable) "Ton mitsenden" SwitchLine + "Ton von" select (default "Alle Anwendungen außer Gelabber" / "Alle Anwendungen"; "(gerade still)" suffix).
- **Upload** [pill "ohne Limit" or bitrate]: "Sparmodus" SwitchLine ("Für wenig Upload: Sprache 64 kbit/s, Live-Ton 128 kbit/s, Video gemeinsam …"); "Video-Limit" two bordered radio pills (flex wrap gap 10; each min-height 36, padding 0 12, border 1 border, radius 7, 500 13px; checked border accent + bg selected) **"Ohne Limit"** (or "Sparmodus (2,5 Mbit/s)") and **"Eigenes Limit"**; custom: number input 8rem right-aligned + "Mbit/s für alle Videos zusammen" (accepts 0,5 to 100 Mbit/s; left or Enter with another value: danger border and, underneath, "Erlaubt sind 0,5 bis 100 Mbit/s. Bis dahin gilt weiter {limit}." in danger, the stored limit kept, until it is typed in again; a stored limit outside the range, from before it, keeps applying and is no error, GEL-109); hint "Die Desktop-App passt die tatsächliche Bitrate an die Verbindung an. Das Limit ist eine Obergrenze, keine feste Datenrate."
- Footer line 12px subtle "Änderungen gelten beim nächsten Start und werden, soweit unterstützt, auch auf laufende Streams angewendet."

In-call dialog variant (removed in #570; the call's ways in navigate to this page, and Settings → Audio ends with the "Diagnose" section) (`components/VoiceSettingsDialog.tsx:12-90`, `quality.css:52-90`): Modal **"Audio & Video"** large (640), footer ghost **"Fertig"**; sticky tab row (gap 4, border-bottom, bg elevated, margin-bottom 20) with tabs **"Audio"**, **"Video & Live"**, **"Diagnose"**: min-height 36, padding 0 12, 500 13px muted, 2px transparent bottom border; selected text colour, 600, accent bottom border; hover text.

### 6.7 Benachrichtigungen (`components/MessageAlertSettings.tsx`, `NotificationPrivacy.tsx`, `NotificationPermission.tsx`)

Group **"Nachrichten"** [NUR DIESES GERÄT] switch rows: "Popup bei neuen Nachrichten in anderen Unterhaltungen" (default on); "Chat-Vorschau im Sprachkanal" / "Zeigt neue Nachrichten kurz auf der Seite des Sprachkanals, solange sein Chat geschlossen ist." ("Chat preview in voice channels" / "Shows new messages briefly on the voice channel’s page while its chat is closed."; default on; ui-voice §2.1; GEL-512); desktop: "Benachrichtigung, wenn das Gelabber-Fenster nicht im Vordergrund ist" (web: "Browser-Benachrichtigung, wenn der Tab nicht im Vordergrund ist"; default off); "Ton bei Benachrichtigungen am Computer" / "Auch zum Popup einer Direktnachricht oder Erwähnung. Ein Ton für mehrere Nachrichten kurz hintereinander, keiner, während du taubgeschaltet bist. Auf dem Handy gilt die Geräteeinstellung." (never disabled: the cue goes with the popup too, GEL-201); "Ton für die geöffnete Unterhaltung" / "Auch Nachrichten in der Unterhaltung, die du gerade liest, spielen den Ton." (default off; disabled while the sound switch is off; set in by 24px under the sound switch, with an "Anhören" button between them that plays the message cue, GEL-514); "Punkt für ungelesene Nachrichten anzeigen" (default on); desktop only: "Taskleiste bei Direktnachrichten blinken lassen" / "Wenn das Gelabber-Fenster nicht im Vordergrund ist." (default on); "Fenster schließen minimiert in den Infobereich" / "Ein laufender Anruf geht weiter. Beenden über das Symbol im Infobereich." (`components/CloseToTray.tsx`; the native app has it in App).
Group **"Server"** [FÜR DEIN KONTO] (v0.31, GEL-210; `components/ServerNotificationLevels.tsx`): the servers with a notification setting of their own, in the rail's order, as the rows of a server's dialog for its channels (name, level, a running mute), each with the sm button **"Ändern"** (named "Benachrichtigungen von {name} ändern") that opens the server's dialog; without any the hint "Noch kein Server hat eine eigene Einstellung. Du legst sie im Menü eines Servers fest.". That dialog ends with the link **"Alle Benachrichtigungseinstellungen"**, which closes it and leads here.
Group **"Sperrbildschirm"** [FÜR DEIN KONTO]: "Inhalt in Benachrichtigungen verbergen" / "Benachrichtigungen zeigen nur „Neue Nachricht von …“, ohne Text und ohne Chat. Gilt für alle Geräte deines Kontos."; error "Die Einstellung konnte nicht gespeichert werden. Versuche es erneut."
Permission note (`.settings-row-note`, §6.1) boxed under the desktop-notify switch, in the same row, describing it: desktop app with system notifications: "Benachrichtigungen laufen über dein System. Sperrbildschirm und „Nicht stören“ stellst du dort ein." (browser texts: `messages/notify.ts:86-100`, e.g. "Der Browser blockiert Benachrichtigungen für Gelabber. …"). Web only (GEL-201): while the browser blocks notifications or has none, the switch reads off and is disabled, whatever was stored.

---

### 6.8 Feedback (v0.10, #542; `feedback/FeedbackArea.tsx`, `feedback/FeedbackThread.tsx`, `feedback/feedback.css`; native `screens/settings/feedback.rs`)

`/settings/feedback` waits for the status and falls back to Darstellung while the instance takes no feedback. `.feedback-area` column gap 16:

1. Primary md button **"Feedback geben"** (opens the dialog of the user menu, §6.9).
2. Loading: 3 skeleton rows (§1.15). Failed with nothing loaded: LoadError "Feedback konnte nicht geladen werden." with "Erneut laden". Empty (`.feedback-empty`, gap 4): "Du hast noch kein Feedback geschickt." (16px/1.5 text), hint "Ideen, Probleme und Lob gehen direkt an die Betreiber dieser Instanz." (meta muted).
3. Entries (`.feedback-entries`, gap 12), from `GET /api/feedback` (20 a page; "Mehr laden", secondary md, centred, 16 below, while entries are left). Each `.feedback-entry`: column gap 12, padding 16, border 1 `--lr-border`, radius md, bg `--lr-surface`:
   - head (flex centre gap 8, meta muted): neutral Badge **IDEE / PROBLEM / LOB**, the date (`formatDate`, "12. November 2026"), status Badge **OFFEN** (neutral) or **ERLEDIGT** (success);
   - the text, 16px/1.5 `--lr-text`, pre-wrapped;
   - with an image: a thumbnail button (border 1, radius md, bg `--lr-bg`, at most 160 high and the column wide, `zoom-in`) that opens the image lightbox (§2.5);
   - `<details>` "Mitgeschickt" (meta muted, closed): the line "Web-App · Linux · 0.10.0 · Deutsch · /s/…" (App, system, version, language, page; what was not sent is left out), 4 below the summary;
   - the thread (`ol`, gap 8, padding-left 12, border-left 2 `--lr-border`): per message a meta row (gap 8) with **"Du"** or **"Betreiber"** (600 meta `--lr-text`), the time (`dateStyle: medium, timeStyle: short`: "12.11.2026, 19:15"), and an accent Badge **NEU** for a reply that was new this visit; then its text 16px/1.5;
   - on a done entry the hint "Die Betreiber haben das als erledigt markiert. Wenn du antwortest, ist es wieder offen.";
   - sm secondary **"Antworten"**, which opens in place: label "Deine Antwort" (ui 13px, 6 above the field), a 3-row textarea (4000 characters), FormError, then right-aligned ghost "Abbrechen" and primary "Senden" (pending "Wird gesendet…"), column gap 12. An empty reply shows "Schreib ein paar Worte."; a sent one is appended, opens a done entry again, closes the form and puts the focus back on "Antworten" with the status "Antwort gesendet.". Refused with `text: too_many` (the thread holds 200 messages): "Dieser Verlauf ist voll (200 Nachrichten)." under the field. The native app goes further than the web here: a reply to an entry the operators deleted meanwhile (`404`) closes the form, shows the error toast "Dieses Feedback gibt es nicht mehr." (the operator catalog's `toasts.feedbackGone`) and reads the list again; the web shows the generic not-found text in the form.
4. Each entry with `unread: true` and at least one message gets `POST /api/feedback/{id}/read` with `{"through": <id of its last message in the list on screen>}` once it has shown, then the status is read again (protocol-rest-auth §3.5). An operator reply that arrived after the list was loaded stays unread on the server and shows as new next time. The answer patches the list as the web's `markFeedbackRead` does: the messages up to `through` lose `new`, and the entry stays unread while one after it is still new. A failed call (also `422 through: invalid` or `400`) is tried again with the next list the entry shows up in, not on the next frame. The "Neu" marks stay until the area is left.

### 6.9 Dialog "Feedback geben" (v0.10, #542; `feedback/FeedbackDialog.tsx`, `feedback/dialogStore.ts`, `feedback/feedback.css`; native `screens/feedback/dialog.rs`)

Opened from the user menu (shell spec) or §6.8's button; one dialog for the app, Modal 512 wide, title "Feedback geben". Column gap 16: the lead "Sag den Betreibern dieser Instanz, was dir auffällt." (muted); while a reply is unread the line with the accent dot "Es gibt eine neue Antwort auf dein Feedback. Ansehen" (the link closes the dialog for §6.8); "Worum geht es?" with the chips Idee · Problem · Lob (Idee first); "Deine Nachricht", a textarea of 6 rows (4000 characters, placeholder by kind), the counter "Noch {n} Zeichen" from 3,600 on; the image: thumbnail at most 160 high with "Bild entfernen", sm secondary "Bild anhängen" (paperclip) and the hint; `<details>` "Wird mitgeschickt", open, with App, System, Version, Sprache and Seite (the page path in the monospace stack at 12px) and "Sonst nichts."; FormError; ghost "Abbrechen" and primary "Senden" ("Wird gesendet…" while pending).

- **The hint differs on purpose.** The web's ends "… Du kannst ein Bild auch einfügen." / "You can also paste one." The app takes no image from the clipboard but a file dropped on the window, so its hint reads "PNG, JPEG oder WebP, höchstens 5 MB. Du kannst ein Bild auch hierher ziehen." / "PNG, JPEG or WebP, at most 5 MB. You can also drop one here." (the owner's wording). A drop while the dialog is open is the dialog's alone: the chat's composer and the settings pages under it take nothing while any dialog is open.
- **Refusals.** A wrong type ("Nur PNG, JPEG oder WebP."), over 5 MB ("Das Bild ist größer als 5 MB."), a `413` or `image: invalid` from the server ("Das Bild ließ sich nicht verwenden. Versuch ein anderes.") show under "Bild anhängen" and are said by the polite status line, as are "Bild angehängt." and "Bild ersetzt.". A refused context field (`page`, `os`, …) has no control: its message is the form's line.
- **Sending.** The image goes up right before the entry (protocol-rest-auth §3.5). The send runs on when the dialog closes: on success the dialog is closed, the draft emptied, the toast "Danke! Dein Feedback ist angekommen." with "Ansehen" (to §6.8) shown, and the status and §6.8's list read again. A dialog opened again while it runs shows "Senden" pending and sends nothing twice. An error shows only in the dialog.
- **Draft.** Closing keeps the draft (kind, text, image) until it is sent; a sign-out drops it. A dialog left open when the session ends does not open again, and its draft is not offered, for the next sign-in, the same account's included (the web's `scopeGeneration`; native: the account and the store's epoch).

## 7. Server settings `/s/{id}/settings` (`pages/ServerSettingsPage.tsx`, `settings.css:494-582`)

Sidebar = the server's channel sidebar (shell spec). Header h1 **"Servereinstellungen"** + span " · {server}" (muted, 500). Scroll area:
- Section nav (sticky top 0, z above content, flex gap 4, padding 8/32, border-bottom, bg page bg): pill links min-height 32, padding 0 12, radius full, 500 13px muted, hover bg hover/text. Managers see **Allgemein · Emoji · Rechte · Einladungen · Mitglieder · Sperren · Gefahrenzone**; others **Emoji · Mitglieder · Gefahrenzone**. Click scrolls the section heading to the top (scroll-margin 64).
- Body `.settings-area` (as 6.1, padding 32/40/48, max 1040) column gap **40**; each section column gap 14, max-width **720**; heading h2 600 20px/1.25; hint p margin-top 4, 14px muted. Lists: border-top 1; row min-height 56, padding-y 8, border-bottom, flex wrap centre gap 8/12; name 500 13px ellipsis.

| Section | Content |
|---|---|
| Allgemein | icon row (flex centre gap 16): server tile **64×64**, radius 22 (`calc(lg×2.2)`), tint bg, initials 600 **20px**/1, ls .01em (`tileInitials`) or image (`index.css:523-537`, `settings.css:228-232`). It reuses the rail's `.server-tile` rules, so on **hover** the radius animates to 10px and a 4×16 muted pill appears 10px left of the tile (`index.css:474-541`); actions column gap 8 holds a `.settings-actions` row; sm "Bild hochladen" (pending "Lädt hoch…"), sm ghost "Entfernen" (pending "Entfernt…"), status "Gespeichert."; then (v0.30, GEL-130; `pictures.rs`) **"Banner"**: the banner at 3:1, max 480, once there is one, the same buttons with "Banner hochladen", hint "Wird auf 3 : 1 zugeschnitten. Wer einen Einladungslink hat, sieht das Banner auch ohne Konto."; form: field **"Servername"** (max 100), **"Beschreibung"** (GEL-130, `ServerDescriptionField.tsx`, native `description.rs`: textarea 88px, one line, "{n} / 300 Zeichen", hint "Wer einen Einladungslink hat, sieht die Beschreibung auch ohne Konto.", emptied while listed: "Im Verzeichnis braucht der Server eine Beschreibung.") + primary "Speichern" (pending "Speichert…", disabled unchanged) + status; then (GEL-156) the form **"Willkommenstext"**: the message editor's field with its `#channel` and `:emoji:` suggestions, where Enter breaks the line; "{n} / 2000 Zeichen"; the hint "Steht für alle Mitglieder oben in der Übersicht. Formatierung, Links, #Kanäle und Emoji gehen wie in Nachrichten."; **"Vorschau"** as the overview shows it, while the field has text; primary "Speichern" with `{welcome_text}`, "Zurücksetzen" and the warning about unsaved changes; then (v0.32, GEL-232, native `accent.rs`) the form **"Server-Akzentfarbe"**: the colour field of the theme editor (§6.5), which starts at the accent of the viewer's theme; the hint "Ersetzt auf diesem Server die Akzentfarbe im Theme der Mitglieder. Jeder kann das für sich unter Einstellungen → Themes ausschalten.", without a colour also "Der Server hat keine eigene Farbe."; with one sm "Farbe entfernen", which sends `{accent: ""}` at once; primary "Speichern" with `{accent}` and "Zurücksetzen"; then (v0.32, GEL-264) the switch **"18+-Server"** with the hint "Vor dem ersten Öffnen bestätigt jeder, 18 oder älter zu sein. Der Server steht nicht im Verzeichnis.", saved at once with `{adult}`; then **"Standard-Benachrichtigungen"** (GEL-203) with the hint "Für Mitglieder ohne eigene Einstellung für diesen Server: Push, Zähler und Hinweise folgen dieser Stufe." and two RadioCards "Alle Nachrichten" / "Nur @Erwähnungen", saved on pick with `PATCH /servers/{id}` `{default_notify_level}` (disabled while saving and without `manage_server`); then (GEL-198, hidden when the server sends no `afk_timeout_s`) the selects **"AFK-Kanal"** ("Keiner" and the server's voice channels; "Ein Kanal, den du nicht siehst" while one is set that the viewer does not see) with the hint "Wer in einem anderen Sprachkanal so lange nichts eingibt und nicht spricht, wird hierher verschoben. In diesem Kanal kann niemand sprechen." and **"Zeit bis AFK"** (5, 15, 30 or 60 "Minuten", disabled without an AFK channel), each saved on pick with `PATCH /servers/{id}`; then (GEL-138) the switch **"Willkommensnachrichten"** with the hint "Tritt jemand bei, steht das als Zeile im gewählten Textkanal. Benachrichtigt wird niemand." and, while it is on, the select **"Kanal für Willkommensnachrichten"** (the server's text channels; for one limited to roles the hint "Dieser Kanal ist auf Rollen beschränkt: Neue Mitglieder sehen die Zeile nicht."), saved at once with `{system_channel_id}`; switched on, it takes the first channel that is not limited |
| Regeln (v0.30, GEL-160) | `pages/RulesSettings.tsx`, native `screens/server_settings/rules.rs`. With `manage_server`, right after Allgemein. Hint "Alle Mitglieder finden sie in der Übersicht und im Servermenü."; the field **"Regeln"** with preview and "Speichern", as "Willkommenstext" above, with 4000 characters and the hint "Formatierung, Links, #Kanäle und Emoji gehen wie in Nachrichten. Leer hat der Server keine Regeln.". Once there are rules, the switch **"Mitglieder müssen die Regeln akzeptieren"** (on for new rules, saves at once; hint "Neue Mitglieder können erst danach schreiben, reagieren und Sprachkanälen beitreten. Wer schon Mitglied ist, wird nicht gefragt."). While it is on, the owner has sm **"Alle erneut fragen"**, which asks first (title "Alle erneut fragen?", neutral), then "Alle werden gefragt." |
| Emoji (v0.23, GEL-349) | `pages/ServerEmoji.tsx`, native `screens/server_settings/emoji.rs`. Anchor right after Allgemein, for every member. Hint "Eigene Emojis für Nachrichten und Reaktionen auf diesem Server.", with `manage_server` followed by what a file may be. Top row: with `manage_server` sm **"Emoji hinzufügen"**, then "{n} von 50" (12px muted); at 50 the button is off and the text is "Dieser Server hat schon 50 Emojis.". Empty: "Dieser Server hat noch keine eigenen Emojis.". Rows: picture 32×32 (whole, centred) + `:name:` over "{uploader} · 01.12.2026" (only the date when the uploader is gone or no member), and with `manage_server` two sm icon buttons, pencil "{:name:} umbenennen" and bin "{:name:} löschen". Delete asks "{:name:} löschen?". Adding: the file chooser, then a Modal with the picture at 64×64 and the field **"Name"** (from the file's name, as far as names allow) with "Hinzufügen" / "Abbrechen"; the same Modal renames ("Speichern"). "Ein Emoji dieses Servers heißt schon so." and "Nur 2 bis 32 Buchstaben (a–z), Ziffern oder Unterstriche." show at the field. A picture is scaled to fit 128×128, never enlarged, and encoded as the server icon is; over 256 KiB, animated or unreadable ones are refused beside the button |
| Rechte für Mitglieder | hint "Gilt für alle Mitglieder außer dem Inhaber. Änderungen wirken sofort." Switch rows (§6.1 row style) — Kanäle sehen / "Ohne dieses Recht sieht man keinen Kanal. Mit ihm gilt der Zugriff jedes Kanals." (only for a server from v0.19 on, GEL-103; in the role editor right after "Administrator". Switching it off asks first, as the voice rights do: on "Alle Mitglieder" always, title "„Kanäle sehen“ ausschalten?", text "Mitglieder ohne eine Rolle mit „Kanäle sehen“ sehen dann keinen Kanal mehr, auch neue Mitglieder.", confirm "Ausschalten"; on a custom role only when members hold it through no other role, with the same title and confirm and the text "1 Mitglied sieht dann keinen Kanal mehr." / "{n} Mitglieder sehen dann keinen Kanal mehr."; desktop `hierarchy::sight_loss`); Server verwalten / "Umbenennen, Rechte ändern, Einladungen, Kick und Ban."; Kanäle verwalten / "Kategorien und Kanäle anlegen, umbenennen, löschen."; Nachrichten löschen / "Fremde Nachrichten im Chat löschen."; @everyone und @here / "Alle Mitglieder auf einmal erwähnen und benachrichtigen."; Nachrichten schreiben / "In Textkanälen schreiben."; Dateien senden / "Anhänge hochladen."; Reagieren / "Mit Emojis auf Nachrichten reagieren, auch ohne Nachrichten schreiben zu dürfen. Die eigene Reaktion lässt sich immer zurücknehmen."; Link-Vorschauen / "Links in den eigenen Nachrichten bekommen eine Vorschau mit Titel und Bild."; Verlauf lesen / "Nachrichten von vor dem eigenen Beitritt lesen, durchsuchen und ihre Dateien sehen. Ohne das Recht beginnt der Verlauf beim Beitritt." (these three, like "Einladen", only for a server from v0.19 on; GEL-329); Sprachkanälen beitreten / "Sprachkanälen beitreten und dort zuhören."; Sprechen / "Im Sprachkanal sprechen. Ohne diese Berechtigung hören Mitglieder nur zu."; Kamera / "Im Sprachkanal die Kamera einschalten."; Sprachaktivität / "Das Mikrofon öffnet sich, sobald man spricht. Ohne diese Berechtigung gilt in diesem Server nur Push-to-Talk." (these three only for a server from v0.19 on; GEL-84); Live gehen / "Im Sprachkanal einen Bildschirm oder ein Fenster für alle dort zeigen." (`servers/permissions.ts:6-51`) |
| Einladungen | hint "Alle aktiven Links. Neue Links erstellt, wer das Recht „Einladen“ hat."; first, for the owner (v0.30, GEL-153), a form of its own with the switch **"Neue Mitglieder brauchen eine Freigabe"** and its hint, while it is on "Frage an Anfragende" and "Nachricht erforderlich" as under Verzeichnis, and "Speichern"; secondary **"Neuen Link erstellen"** (opens §5.6), only with `create_invites`; "Lade Einladungen…" / "Keine aktiven Einladungen."; row: code (monospace 13px) over hint "{uses}/{max or ∞} benutzt · läuft in 6 Tagen ab / läuft nie ab / abgelaufen" (`servers/inviteText.ts`), under it the roles the link gives as chips (GEL-127; dot and name, 24 high, as in the member rows but from the left); with the approval on, a neutral badge **"Direkter Beitritt"** beside the code of a link that admits directly; actions sm CopyButton **"Kopieren"** + sm danger-outline **"Widerrufen"**; copy failure "Kopieren ging nicht. Der Code ist {code}." |
| Vorlagen (v0.30, GEL-142) | `pages/ServerTemplate.tsx`, native `screens/server_settings/template.rs`; after Sicherheit, owner only. Hint "Speichere Kanäle und Rollen dieses Servers als Link. Wer ihn öffnet, kann daraus einen eigenen Server erstellen." Without a link secondary **"Vorlagenlink erstellen"**; with one the link in a read-only field + **"Link kopieren"**, hint "Stand vom {date, time}. Spätere Änderungen am Server kommen erst mit „Abgleichen“ in den Link.", secondary **"Abgleichen"** and danger-outline **"Löschen"** (asks "Vorlagenlink löschen?"). Creating and syncing first open a dialog: "Im Link stehen Kategorien, Kanäle mit ihren Themen und Rollen mit ihren Rechten. Nachrichten, Mitglieder, Einladungen, Emoji und Bilder bleiben hier.", then, if some are limited, a box with a warning border "Wer den Link hat, sieht auch Namen und Themen dieser eingeschränkten Kanäle und Kategorien:" and every name, then the structure (§3.7a), and "Abbrechen" + primary. |
| Statistik (v0.32, GEL-288) | `pages/ServerStats.tsx`, `serverStats.css`, native `screens/server_settings/stats.rs`; right before Mitglieder, with `manage_server`. Column gap 28: the hint since when it counts; a bar chart each for "Aktive Mitglieder", "Neue Mitglieder", "Austritte" and, when the server takes requests, "Beitrittsanfragen"; then "Aktivste Textkanäle" and "Aktivste Sprachkanäle der letzten 4 Wochen". A chart: h3 title-sm, hint, 12px, twelve columns, always, filled from the left; plot 94 high with a border-strong line below, the bar accent, at most 72 high and `min(28, 70%)` wide, radius 4 on top, its number (meta) 4 above, the Monday "21.12." (meta muted) 4 below, every second one in a narrow window. 1 or 2 is "<3" over a dashed muted outline, 0 has no bar. A channel row: name, count muted at the right ("1.284 Nachrichten", "weniger als 3 Minuten"), an 8px bar 4 below. The web ends with the closed group "Wochenzahlen als Tabelle"; in the desktop app a screen reader reads each bar as "Austritte, Woche ab 14.12.2026: weniger als 3" |
| Mitglieder ({n}) | rows: PresenceAvatar 32 + name + badge **"INHABER"** (accent) / **"MITGLIED"** (neutral) + member "…" menu (§9.2) |
| Gesperrte Konten | hint "Gesperrte User können auch mit einem Einladungslink nicht wieder beitreten."; "Lade Sperren…" / "Niemand ist gesperrt."; rows: avatar (offline dot) + name + sm secondary **"Entsperren"** |
| Gefahrenzone | hint owner "Löscht Kanäle, Kategorien, Nachrichten, Einladungen und Mitgliedschaften endgültig." / member "Wieder beitreten kannst du nur mit einem neuen Einladungslink."; the owner's rows "Server übergeben" with **"Übergeben…"** and "Server löschen" with danger-outline **"Server löschen"** (both §2.2), a member's danger-outline **"Server verlassen"** |

Load failure: LoadError "Die Servereinstellungen konnten nicht geladen werden.".

**Unsaved forms** (GEL-134). Every form here with its own "Speichern" (Allgemein, Sicherheit, Verzeichnis) has the same row under it (`pages/FormActions.tsx`, native `form_actions.rs`): "Speichern", ghost **"Zurücksetzen"** only while something is changed (back to the saved values, no question), then "Keine Änderungen." or the status. While a form is changed, leaving the page asks once for all of them (§2.2), as does closing the tab (the browser's own question) or the native window, "Beenden" in the tray included. A new form joins with `FormActions` on the web, and in the native app with `form_actions::show` and a line in `State::unsaved`. What saves on pick asks nothing.

The owner's member "…" menu and the profile's Moderation section also offer **"Besitz übertragen"**, not for deactivated accounts.

**Verzeichnis** (v0.10 discovery, `pages/ServerDirectory.tsx`, `serverDirectory.css`; native `screens/server_settings/directory.rs`). While `GET /api/directory` says `enabled`, the owner and holders of `moderate_members` get the anchor **"Verzeichnis"** after Einladungen (`serverSettingsSections`, native `sections`). The anchor carries the open requests as the accent count pill (`.ui-badge--count`, 18px, 6px after the label; screen readers hear "1 offene Anfrage"); the queue read and every `jq` frame set it, and a `jq` reads the queue again. From v0.30 on (GEL-146) the anchor also stands while the directory is off, with the queue alone for whoever answers requests. `#server-settings-beitrittsanfragen` in the address scrolls to the heading "Beitrittsanfragen", past the owner's form, and marks this anchor: the server menu's entry, the overview's card, the popup and the notification lead there. It stays in view while what is above it loads, until the reader scrolls, clicks or types; on the open page the link keeps what was typed.

| Part | Spec |
|---|---|
| Heading | "Verzeichnis"; hint (owner only) "Ob und wie dein Server unter Entdecken erscheint." |
| Form (owner) | `.settings-form` max 560, gap 20. Delisted note first (padding 10/12, radius md, border warning 40 %, bg warning 10 %): "Der Betreiber hat diesen Server aus dem Verzeichnis genommen." On an 18+ server (v0.32, GEL-264) the note "Ein 18+-Server steht nicht im Verzeichnis. Schalte zuerst unter Allgemein „18+-Server“ aus." and the switch below is off and disabled. Unmarked again it stays off until the owner switches it on. Switch row 44px "Im Verzeichnis zeigen"; "Beschreibung", the field and the text of Allgemein (v0.30, GEL-130) with the hint "Dieselbe wie unter Allgemein."; "Sprache" select 37px ("Sprache wählen" until picked, then the endonyms from `GET /api/directory`); "Thema" select (v0.30, GEL-168; "Thema wählen" until picked, then Gaming, Musik, Kunst, Technik, Lernen, Community, Sonstiges); "Beitritt" with two radio cards gap 8: "Offen" / "Jeder kann direkt beitreten.", "Auf Anfrage" / "Du oder wer Mitglieder moderieren darf, nimmt Anfragen an."; while new members need approval (GEL-153) the note "Auf Anfrage, weil neue Mitglieder eine Freigabe brauchen. Das stellst du unter Einladungen ein." in place of cards and question; with "Auf Anfrage" (v0.30, GEL-150) the text field **"Frage an Anfragende"**, hint "Steht in der Anfrage über dem Textfeld, höchstens 200 Zeichen.", and the switch row **"Nachricht erforderlich"**; while the switch is on **"Server-Tag"** (v0.29, GEL-98; not against a v0.28 server): the emoji button 37px and, 8 to its right, the text field, hint "2 bis 4 Buchstaben oder Ziffern. Mitglieder können das Tag hinter ihrem Namen zeigen. Leer: kein Tag."; "Vorschau" then, 26px lower, the Entdecken row (§ discover, border-top) with its buttons inert; primary "Speichern" (pending "Speichert…", disabled unchanged with "Keine Änderungen.") and the inline status "Gespeichert." |
| Checks | the question: "Die Frage ist zu lang." / "Die Frage enthält ungültige Zeichen."; listed without description: "Im Verzeichnis braucht der Server eine Beschreibung."; too long / control characters: "Die Beschreibung ist zu lang." / "Die Beschreibung enthält Zeichen, die nicht erlaubt sind."; no language: "Bitte eine Sprache wählen."; listed without a topic: "Bitte ein Thema wählen."; a tag that is not 2 to 4 letters or digits: "Bitte 2 bis 4 Buchstaben oder Ziffern verwenden, ohne Leerzeichen und Sonderzeichen."; an emoji without text: "Ein Emoji allein reicht nicht. Bitte 2 bis 4 Buchstaben oder Ziffern eingeben." |
| Beitrittsanfragen (`pages/JoinRequests.tsx`, native `screens/server_settings/join_requests.rs`) | 12px under the form, also while the directory is off; heading 600 13px, two chips **"Offen"** / **"Verlauf"**, inline status |
| – Offen | "Lade Anfragen…" / "Keine offenen Anfragen." / LoadError "Die Anfragen konnten nicht geladen werden."; list rows (§7 lists): avatar 32, "Kai · vor 2 Stunden" (time muted 400, `formatWhen` from when the section opened; for a request through a link " · über Einladung von {name}", GEL-153), message 14px muted; the avatar with both lines is one button that opens the profile card (§8). Buttons: sm primary **"Annehmen"**, sm **"Ablehnen"**, **"Rückfrage stellen"** (opens or makes the DM, protocol-rest-auth §5.1) and danger **"Sperren"** (all disabled while one answer runs); they wrap under the person in a narrow column. An answer drops the row; an accepted one reloads the server's members; a refusal shows in the heading's status. Under the list sm danger **"Alle ablehnen"**: a question names how many, and only the requests that were in the list when it was asked are declined |
| – Verlauf | hint "Entschiedene Anfragen bleiben 30 Tage im Verlauf."; rows: avatar 32, name, under it "Angenommen von Lena · vorgestern" / "Abgelehnt von …", without "von" when that account is gone; sm **"Mehr laden"** while there are more |

---

## 8. Profile card and profile dialogs

### 8.1 ProfileCardView (`components/ProfileCard.tsx:28-99`, `components/profileCard.css`)

| Part | Spec |
|---|---|
| card | relative, clip, border 1 border, **radius 14**, bg panel; inside, `--lr-bg` is redefined to panel (affects presence-dot border and decoration gap rings) |
| tint (GEL-335) | with `card_tinted` and an accent colour: bg = panel with the largest share of the accent, 20 % down to 5 %, that keeps text, muted, accent text and the shown name's colours at 4.5:1; border = border with 40 % accent. No share fits, or a high-contrast theme: the theme's own colours (`profile/cardStyle.ts`, `settings/card_style.rs`) |
| card frame (GEL-335) | in place of the border, in the accent colour: line 2px; double 2 × 1.5px, 2px apart; gradient 3px, accent at the top left to accent 20% in the bg at the bottom right |
| effect (GEL-335) | behind the text, in shades of the accent colour, over the banner and the strip beside the avatar (above y 142); plays once within 3 s when the profile opens, then rests; reduced motion shows it at rest; takes no clicks |
| banner | height **96**; uploaded banner image cover, else banner colour, else accent colour, else accent 65% + panel (`#a88241` / `#ecc076`) |
| avatar | absolute top 60, left 18, padding 4, circle bg panel (→ 72px disc) holding Avatar **lg 64** (+ decoration, + presence dot when known) |
| body | column gap 12, padding `46px 18px 18px` |
| name | h3 650 **22px** (line-height 1.5), wraps |
| server tag | v0.29 (GEL-98, `ServerTagChip.tsx`, native `server_tag.rs`): 8px after the name, a button **"Server-Tag {tag}: Server ansehen"**: emoji and text 600 12px/20px muted, padding 0 5, border 1 border-strong, radius sm; hover bg hover, text. It closes the dialog and opens **"Server im Verzeichnis"**: the Entdecken row with its button and "…", or "Dieser Server ist nicht verfügbar.". The member list (6px after the name) and a message's head (8px) show it at 11px/16px. None in the settings preview |
| username | v0.22: "@lena" muted under the name, then a copy icon button **"Benutzernamen kopieren"** (copies without the `@`); no button in the settings preview |
| pronouns / presence | 13px muted, margin-top 2 ("Online", "Abwesend", "Offline") |
| badges | v0.29 (GEL-106), none without one: margin-top 8, gap 6, each 24 high and at least 24 wide, padding-x 5, radius 7, bg surface, icon 14. In this order `ShieldIcon` accent-text **"Betreiber"** (`operator`, §5.7 of protocol-rest-auth), `CrownIcon` warning **"Server-Inhaber"** (only in a profile opened from that server), `StarIcon` text and the number 600 12px **"{n} Jahr(e) dabei"**: the highest of 1, 2 and 5 full calendar years since `created_at`. Focusable; tooltip name + meaning on hover and focus, accessible name "{name}: {meaning}". A deactivated account has none. Rules: `profile/badges.ts`, desktop `client/src/badges.rs` |
| status | padding 8/10, border-left 3px profile accent, radius 8, bg surface, 14px |
| Über mich | h4 650 11px uppercase ls .6px muted mb 4 **"ÜBER MICH"**; p 14px/1.45, keeps line breaks; inline Markdown only (bold, italic, underline, strike, code, spoilers, links), everything else as typed (GEL-87) |

Opened in a server (v0.29, GEL-94), the card shows what the person set for it: name, picture, banner, "Über mich" and pronouns, each in place of the account's. With at least one set, a chip **"Serverprofil"** stands at the right, 12 under the banner (absolute top 108, right 18).

### 8.2 UserProfileDialog (DM peer) (`components/UserProfileDialog.tsx:11-36`)

Modal **"Profil von {name}"** (448; card 398px wide); body `.member-profile` column gap 22: card, the details of §8.3, 2 with **"Konto erstellt"** and, for a friend, **"Befreundet seit"** (v0.29, GEL-102), the person's voice channel (v0.26, GEL-241), what both share, actions (flex wrap gap 12) ghost **"Schließen"**.

The voice channel is the row of §8.3, 3 with the server's name after it, "In {channel} · {server}" / "Live in {channel} · {server}". One line at most: the channel they are live in, otherwise the first in the order of the server list. Only servers both share and channels the viewer may see count, since the gateway tells of no others; nothing for someone the viewer blocks.

What both share (v0.29, GEL-102, `components/ProfileShared.tsx`, desktop `shell/overlays/shared.rs`): **"Gemeinsame Server"**, then **"Gemeinsame Freunde"**, each left out when it is empty. Heading 13px muted, 8 under it the entries, wrapping with gap 8: height 40, border 1, radius 9, padding 5/11/5/5, a 28px picture (server radius sm, friend round), gap 8, the name 14px on one line, hover bg hover. After more than 20: 13px muted **"und {n} weitere"**. A server opens at the channel last open there, or at its overview while someone is in voice there; a friend opens their own profile. Both close the dialog, the profile column (GEL-324) stays.

### 8.3 MemberProfileDialog (`components/MemberProfileDialog.tsx:19-154`, `overview.css:249-305`)

Modal title **"Dein Profil"** (self) or **"Profil von {name}"**. Body column gap 22:
1. ProfileCardView with presence.
2. Details `dl` grid gap 12; rows flex baseline space-between gap 20; dt 13px muted, dd 14px right-aligned: **"Server"** {name}; **"Mitgliedschaft"** "Inhaber"/"Mitglied"; **"Dabei seit"** `dd.mm.yyyy` (de-DE medium); then the roles, **"Konto erstellt"** and, for a friend, **"Befreundet seit"** (v0.29, GEL-102).
3. If in voice: link (flex gap 10, accent-text) `SpeakerIcon 20` "In {channel}". While they are live there (GEL-234): `LiveIcon 20` "Live in {channel}", and 16 after it the small secondary button "Zuschauen" / "Zum Kanal" (ui-voice §8), which joins and watches and closes the dialog; missing for oneself, without `join_voice` and while their Live already plays. Without a Live (v0.26, GEL-241) the button is "Beitreten", in another call "Hierher wechseln"; missing for oneself, without `join_voice` and in the same call. No row for someone the viewer blocks (`components/ProfilePlace.tsx`).
4. If in your call: per-user volume control (voice spec). Then what both share, as in §8.2.
5. Actions flex wrap gap 12: `.lr-primary` (inline-flex gap 10, padding 12/18, radius **9**, 650 14px, accent bg/ink, hover brightness 1.08, disabled opacity .55): self → **"Profil bearbeiten"**; others → `ChatIcon 19` **"Nachricht senden"** (pending "Unterhaltung wird geöffnet…"); with `manage_messages` or `moderate_members`, self included (v0.24, GEL-144), secondary **"Nachrichten von {name}"**: opens the server's search with `from:{username}` in the channel last open there; then ghost **"Schließen"**.
6. Moderation disclosure (managers, not owner/self) (`components/MemberActions.tsx:62-86`, `memberActions.css:2-40`): padding-top 12, border-top 1; summary min-height 32, caps 11px muted **"MODERATION"** + `ChevronIcon 14` (margin-left 4, rotated 180° open), hover text; actions margin-top 8 flex gap 8: sm danger-outline **"Vom Server entfernen"**, sm danger **"Sperren"**.

### 8.4 ServerProfileDialog (v0.29, GEL-91, GEL-94; `components/ServerProfileDialog.tsx`, desktop `shell/server_profile.rs`)

Modal **"Serverprofil bearbeiten"** from the server's menu, for every member. Under a hint, five fields: **"Profilbild"**, **"Banner"**, **"Spitzname"**, **"Über mich"**, **"Pronomen"**. What is not set shows the account's value: the picture as it is, a text as the field's placeholder. Every field has a small ghost **"Kontowert verwenden"** (its accessible name starts with the field's), off while the account's value shows.

- Pictures: "Bild hochladen" and "Bannerbild hochladen" open the crop dialog of the account's pictures and save at once, as does their "Kontowert verwenden"; "Gespeichert." stands beside the buttons. An animated file gives its first frame.
- Texts wait for **"Speichern"**, which sends those that changed and closes the dialog. "Kontowert verwenden" empties the field. A refused text keeps the dialog open, with the reason and the focus at its field; a timeout is said under the fields.
- The desktop app keeps "Speichern" and "Abbrechen" in the dialog's footer, as the fields scroll in a small window.

---

### 8.5 "Rollen wählen" (v0.30, GEL-163; `servers/RoleChoice.tsx`, desktop `shell/role_choice.rs`)

Modal **"Rollen wählen"** with one row per role that members pick for themselves, highest first: dot and name (13px), the description under them (12px, muted), a switch at the right. The whole row toggles and saves at once; the channels follow. Above the rows, muted: "Du kannst deine Auswahl jederzeit im Servermenü ändern."; during a timeout its sentence, with the switches off; without such roles "Dieser Server hat keine Rollen zum Auswählen.".

- **From the server menu**, below "Serverprofil bearbeiten", for every member but the owner, while the server has such roles. Footer: primary "Fertig".
- **After joining**, once per membership while `role_choice` is set (protocol-rest-auth §4.2a), on the server's pages, after the username question and never over another dialog. Footer: secondary "Überspringen", once a role is on primary "Fertig". Closing it any way ends the step. `joinStep` (`servers/joinSteps.ts`, native `join_step`) names the step to show first.

In the role editor, below "Jeder darf diese Rolle erwähnen": the switch **"Mitglieder können diese Rolle selbst wählen"**, off limits with "Nur für Rollen ohne Rechte" while the role has permissions, and the field **"Beschreibung"** (at most 100 characters, saves like the name). While the option is on, the permission switches are off limits, and a line above them says why. In "Zugriff" of a channel or category (§5.5) such a role has the line "Jedes Mitglied kann diese Rolle selbst wählen." under its name.

### 8.6 "Regeln" (v0.30, GEL-160; `servers/Rules.tsx`, desktop `shell/rules.rs`)

Modal **"Regeln von {server}"** (512 wide) with the text in a message's formatting. While the member has `needs_rules`, the footer is ghost **"Später"** and primary **"Akzeptieren"**; otherwise primary "Fertig". If the owner asked everyone again in the meantime, a toast says so and the dialog shows the rules as they are now.

- **By itself**, on the server's pages while `needs_rules` is set, after the username question and never over another dialog: once per membership and `version` while the app runs. It is the first `joinStep`; "Rollen wählen" (§8.5) comes once the rules are accepted.
- **From the server menu** ("Regeln", below "Rollen wählen"), the overview (§6) and the notice.
- **Until they are accepted**: "Akzeptiere die Regeln, um mitzumachen." with **"Regeln ansehen"**, on the web a strip over the server's page, in the desktop app a notice under the header. The same sentence stands in place of the composer; reactions are off, and joining a voice channel says it instead.

### 8.7 Content notice (v0.32, GEL-264; `components/ContentNotice.tsx`, desktop `shell/content_notice.rs`)

Stands in place of the page of a marked channel, or of every page of an 18+ server, until the member confirms it (protocol-rest-auth §4.3a). The channel's messages are neither loaded nor marked read before; the channel list stays usable. A card like that of the auth pages, up to 384 wide, 40 under the page's top: the title, below it muted the place ("#name", a voice channel's name, or the server's), then the buttons at the right.

| | Title | Buttons |
|---|---|---|
| Spoiler | **"Dieser Kanal enthält Spoiler"** | primary "Kanal anzeigen" |
| 18+ | **"Diese Inhalte sind nur für Erwachsene"** | ghost "Zurück", primary "Ich bin 18 oder älter" |

- "Zurück" leads from a channel to its server's overview, from a server to the direct messages.
- The server's notice comes before a channel's.
- Joining a voice channel from the channel list asks the same as a dialog with "Abbrechen", before the questions about blocked people and other devices. A running call goes on when its channel gets a warning.
- If the warning changed while the notice was open, the toast "Bestätigung nicht gespeichert." shows and the newer notice takes its place.
- Confirmed on another device, it goes at once.

**Hidden previews.** Until then, "Wird erst angezeigt, wenn du den Kanal öffnest." stands in place of the messages in the overview's "Verpasst" cards (which have no reply field then), in search hits, the inbox's mentions and "Gespeichert", without who wrote. "Geteilt" leaves the channel's files out, and the channel list shows no picture of a Live there. Popups and system notifications say "Neue Nachricht in #name · Server".

## 9. Context menus

### 9.1 Message actions (`components/MessageActionSheet.tsx:55-175`, `chat.css:833-893`)

Popover (§2.4) `bottom-end` at the message's "Mehr" button (or pointer for right-click), aria "Nachricht von {author}". Menu column, min-width **220** (+16 popover padding):
- Reactions row (with `add_reactions` on a server, also without `send_messages`; GEL-329): flex wrap gap 4, padding 2/2/8, margin-bottom 4, border-bottom: six 36px circles (bg surface, 18px emoji, hover bg hover) **👍 ❤️ 😂 😮 😢 🎉**, own reactions with inset 1px accent ring + bg selected; then a `PlusIcon 18` circle "Andere Reaktion auswählen".
- Items: flex centre gap 10, min-height **32**, padding 0 10, radius 5, 500 13px text, icon 18 muted; hover/focus bg hover: `ReplyIcon` **"Antworten"**, `PencilIcon` **"Bearbeiten"**, `CopyIcon` **"Text kopieren"**; divider (1px border, margin 4/0); `TrashIcon` **"Löschen"** in danger (tooltip "Löschen (Umschalt: ohne Nachfrage)").
Arrow keys/Home/End move focus.

### 9.2 Member row menu (`MemberActions.tsx:89-137`, `memberActions.css:41-68`)

IconButton sm 32 `MoreIcon 18` "Aktionen für {name}" → Popover `bottom-end`: column min-width 200; items min-height 36, padding 0 12, radius 5, 500 13px, hover bg hover: **"Nachrichten von {name}"** (as in §8.3, on every row), then for members ranked below oneself **"Vom Server entfernen"** (text), **"Sperren"** (danger), which ask first (§2.2).

### 9.3 Notification settings dialog (header bell, or "Benachrichtigungseinstellungen…" in a row menu) (`components/NotificationSettingsDialog.tsx:53-296`, `components/notificationSettings.css`)

Modal **"Benachrichtigungen: {name}"**; column gap 20:
1. Section h3 **"Stummschalten"** (600 14px/20px), gap 8: not muted → one row (`.notify-mute-row`, flex-wrap, gap 8) of `.ui-chip` pills (32 tall, padding 0 12, `flex: 1 0 auto`, centred, `title` the full length): "15 Min.", "1 Std.", "8 Std.", "24 Std.", "Unbegrenzt". Muted → box (flex wrap, centre, gap 8, padding 8/12, radius 7, bg surface, 500 13px/1.35, space-between): inline-flex gap 8 `BellOffIcon 16` + "Stumm bis {14:30 Uhr | Mi., 5. Nov., 14:30 Uhr}" or "Stumm, bis du es aufhebst" + sm **"Aufheben"**. Hint 12px muted: DM "Stumm: kein Zähler, keine Benachrichtigung und kein Ton." else "Stumm: kein Punkt, keine Benachrichtigung und kein Ton. @Erwähnungen zählen weiter." a category (GEL-171) adds "Kanäle mit eigener Stufe bleiben laut." (+ " Der ganze Server ist gerade stumm." or, for a channel, " Die ganze Kategorie ist gerade stumm.").
3. (not DMs) fieldset (column gap 8, disabled while saving) with legend **"Benachrichtigen bei"** (600 14px/20px, mb 4), RadioCards: channel and category "Wie der Server ({level})", for a channel whose category has a level "Wie die Kategorie ({level})" (GEL-171), server only "Server-Standard: {level}" (GEL-203); "Alle Nachrichten" / "Jede neue Nachricht"; "Nur @Erwähnungen" / "Wenn dich jemand erwähnt oder @everyone/@here schreibt"; "Nichts" / "Keine Benachrichtigungen, kein Zähler".
4. Error 12px danger "Nicht gespeichert. Versuch es noch einmal." / "Nicht mehr verfügbar.".
Saving (`messages/notificationSettings.ts:26-56`): `PUT /servers/{id}/notification-settings`, `PUT /categories/{id}/notification-settings` (GEL-171) or `PUT /channels/{id}/notification-settings` (DMs are channels) with `{level: "all"|"mentions"|"none"|null, muted: bool, mute_minutes?: number}` — a mute chip sends `mute_minutes` 15/60/480/1440 (none for "Bis ich es wieder einschalte"); "Aufheben" sends `muted:false`; a channel's "Wie der Server" and a server's "Server-Standard" are `level:null`; a server's "Alle Nachrichten" is sent as `"all"` (GEL-203). List: `GET /notification-settings` and, for categories, `GET /category-notification-settings` → `[{scope:"server"|"channel", id, level, muted, muted_until}]`. The `{level}` in "Wie der Server ({level})" is the inherited level's label ("Alle Nachrichten", "Nur @Erwähnungen", "Nichts"): the server's own level, else the server's `default_notify_level`; in "Server-Standard: {level}" it is the server's `default_notify_level`. Time format: today `HH:MM Uhr`, else `de-DE {weekday:short, day:numeric, month:short}` + ", HH:MM Uhr" (`NotificationSettingsDialog.tsx:300-308`).
5. Footer (`.notify-footer`, space-between, gap 8): sm secondary **"Als gelesen markieren"** (left, vertically centred with "Fertig"), ghost **"Fertig"** (right, initial focus).

---

## 10. Computed geometry summary (desktop, Normal)

| Screen | 1280×800 | 1600×900 |
|---|---|---|
| Auth column x / width | 448 / 384 (card inner 318) | 608 / 384 |
| Auth login column top / height (≈) | 172 / 456 | 222 / 456 |
| Modal default / wide / large width | 448 / 512 / 640 | same |
| Modal max height | 768 | 868 |
| Welcome cards | 2 × 360 at x=320 and 696 | same x |
| Overview column / body content | 744 / 680 | 1064 / 696 |
| Settings content width | 912 | 960 |
| Settings mode card width | 205.3 | 205.3 |
| Profilkarte form / preview | 552 / 320 | 600 / 320 |
| Themes gallery / workbench / card | 548 / 340 / 268 | 596 / 340 / 292 |
| Media settings form | 720 (row label col 136) | 720 |
| Server settings sections | 720 max | 720 max |
| Toast stack | right 16, bottom 12 (no composer) / 12 above composer | same |
| New-message toasts | top 64, right 16, width 352 | same |
| Appearance switch rows | full content width 912 | 960 |

Hero/clamp: welcome title 36px at both. No `vw`-dependent sizes otherwise in this area.

---

## 11. Gaps / not covered here

- User panel (bottom of sidebars), server rail, channel sidebar, member list, message pane/composer, and the voice room tile internals are owned by the shell/chat/voice specs; only their touch points are listed here.
- `MicrophoneTest`, `UserVolumeControl`, `VoiceDiagnostics` ("Diagnose" tab) and the PWA `InstallApp` area/disclosure (web-only, hidden in the desktop app) are not specified in detail.
- Rendered heights of text inputs (37px) and the auth column top are computed from CSS, not measured in a browser; verify with a screenshot before tuning SSIM.
- Toast vertical position depends on CSS anchor positioning (Chromium); WebKitGTK without it uses bottom 74px — pick per reference screenshot engine.
- Theme palettes other than the two defaults are listed only by source line (`theme/presets.ts:22-225`); derive their tokens with `themeVariables(fixContrast(p))` exactly as for §0.
