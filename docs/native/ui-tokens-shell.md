# UI spec: design tokens and desktop app shell (egui 0.37 port of web/src)

Area: `ui-tokens-shell`. Source of truth: `web/src` on branch `claude/native-foundation`.
All paths below are relative to `web/src/` unless they start with `web/`.
"px" means CSS px at UI scale 1 (default, see section 1.7). Desktop target = mouse
(`pointer: fine`), so every `@media (pointer: coarse)` rule is listed only for
completeness and must NOT be applied.

Conventions used in this document

- `box-sizing: border-box` everywhere (Tailwind v4 preflight), so every width/height
  below INCLUDES its border and padding. A 1px border is drawn inside the box.
- Default `line-height` is `1.5` (Tailwind preflight on `html`); body font-size is
  `16px` unless a rule sets it. A text "line box" is `font-size * line-height`, and
  glyphs are vertically centred in it by CSS half-leading (see 2.4).
- Colours are given for the default DARK theme ("Gelabber Dunkel") and the default
  LIGHT theme ("Gelabber Hell"). Default preference with nothing stored (or an invalid
  value) is `dark` (`theme/theme.ts:11-27`: `asThemePreference`/`loadThemePreference`
  return `"dark"`); `theme/startup.ts:21-40` applies `builtinTheme(preference)` (with
  `"system"` resolved via `prefers-color-scheme`) and falls back to
  `builtinTheme("dark")` on any error (`startup.ts:40`).
- `hover` = pointer over the element; `active`/`selected` = the current route item.

---------------------------------------------------------------------------------

## 1. Design tokens

### 1.1 Theme model (how colours are produced)

`theme/model.ts:3-12` – a theme has 8 editable colours: `background, panel, surface,
rail, text, muted, accent, border`, plus `mode` (dark|light) and `style`
(clear|soft|terminal). Built-ins pass through `fixContrast` (`theme/presets.ts:227`,
`model.ts:269-289`) – for both defaults it changes nothing.

Default palettes: `theme/defaults.json:1-22`; presets `theme/presets.ts:6-21`
(id `dark` = "Gelabber Dunkel", id `light` = "Gelabber Hell", both `style: "clear"`).

Derived colours: `model.ts:187-238` (`derivedColors`). Helper `mix(a,b,t)` is a plain
per-channel sRGB lerp rounded to int (`model.ts:124-138`); `ensureContrast` steps a
colour towards #ffffff/#111111 in 1% steps until WCAG ratio met (`model.ts:139-156`).
The values below are the exact outputs (computed by running `themeVariables()` on both
defaults), so the port can hardcode them for the two default themes. For custom/other
presets the port must re-implement `derivedColors` + `themeVariables` 1:1.

**High contrast** (v0.32, GEL-248; `isHighContrast`, `Definition::is_high_contrast`): a
theme whose `text` and `muted` have 7:1 and whose `border` has 4.5:1 on `background`,
`panel`, `surface` and `rail`, and which has no sidebar text of its own. The presets
`high-contrast-light` and `high-contrast-dark` are two, and so are their copies. In such a
theme every ratio below is 7 in place of 4.5 and 4.5 in place of 3, `--lr-warning` counts as
text, and profile cards take no tint.

**Saturation** (v0.32, GEL-248; `fadeTheme`, `Theme::shown`): the device's "Farbsättigung"
scales the HSL saturation of the 8 (10) theme colours and of every constant in the table
below, the role colours, code colours, tiles, backdrop and light shadows included:
`round(grey + (channel − grey) × factor)` with `grey = (max + min) / 2`. The contrast steps
run after it, so text keeps its ratio. At 100 % every value is as listed.
`tokens.fixture.json` holds the other steps under `faded`; both apps are tested against it.

**Gradients** (v0.32, GEL-229; `themeVariables`, `gradient.rs`): `gradients` runs `background`,
`panel` or `accent` into a second colour. Wherever a ratio below names that colour, both ends
and the 50 % mix count. The first colour stays in the flat variables. The page is one gradient
over the whole window, under every surface that is `--lr-bg` in a flat theme; a sidebar (channel
list with the user panel's height, member list) is one of its own; an accent fill with text or
an icon on it spans that control. The server rail, user panel and call bar keep `--lr-panel` or
`--lr-rail`; dots, lines, switches and checks keep `--lr-accent`, and a server's accent (GEL-232)
is flat. High-contrast themes and the web's forced-colours mode draw none. "Kontraste verbessern"
raises text first, then moves second colours towards the first in 5 % steps. Both apps are tested
against the two gradient themes in `tokens.fixture.json`.

### 1.2 `--lr-*` colour variables, resolved (`model.ts:295-391`)

| Variable | Source expression | Dark (default) | Light |
|---|---|---|---|
| `--lr-bg` | `background` | `#17191a` | `#f8f5f0` |
| `--lr-panel` | `panel` | `#1d2021` | `#f4f0e9` |
| `--lr-surface` | `surface` | `#272b2d` | `#ece7df` |
| `--lr-rail` | `rail` | `#131617` | `#eee9e1` |
| `--lr-elevated` | dark: mix(panel,text,.04); light: mix(bg,#fff,.6) | `#252829` | `#fcfbf9` |
| `--lr-text` | `text` | `#eef0ee` | `#252829` |
| `--lr-muted` | ensureContrast(muted,[panel,surface,hover]) | `#a4abb1` | `#5c646b` |
| `--lr-subtle` | ensureContrast(mix(muted,bg,.25),[bg,panel,surface,elevated,hover]) | `#93989b` | `#616467` |
| `--lr-border` | `border` | `#2c3032` | `#dcd6cc` |
| `--lr-border-strong` | ensureContrast(mix(border,text,.35), …, 3) | `#717475` | `#86837e` |
| `--lr-accent` | `accent` (fill colour) | `#f3b752` | `#e8a638` |
| `--lr-accent-ink` | readable ink on accent | `#111111` | `#111111` |
| `--lr-accent-text` | accent as text/icon colour | `#f3b752` | `#836026` |
| `--lr-focus` | = accent-text | `#f3b752` | `#836026` |
| `--lr-hover` | mix(panel,text,.08) | `#2e3131` | `#e3e0da` |
| `--lr-selected` | mix(panel,accent,.18) | `#443b2a` | `#f2e3c9` |
| `--lr-online` | ensureContrast(#85d69b / #287a45, …, 3) | `#85d69b` | `#287a45` |
| `--lr-online-text` | ensureContrast(online,[panel,surface]) | `#85d69b` | `#277643` |
| `--lr-warning` | ensureContrast(#d8a657, …, 3) | `#d8a657` | `#a27e44` |
| `--lr-danger` | ensureContrast(#f39b98 / #a12b29) | `#f39b98` | `#a12b29` |
| `--lr-danger-bg` | fixed | `#8f302d` | `#b33b38` |
| `--lr-on-danger` | fixed | `#ffffff` | `#ffffff` |
| `--lr-live` | liveApartFrom(#ff7b5c / #db5b24, accent): turned 22° past an accent within 15° of its hue (Ristretto: `#ff5c74`); then ensureContrast(…, [bg,panel,surface], 3) unless its ink drops under 4.5 | `#ff7b5c` | `#db5b24` |
| `--lr-on-live` | readableInk(live) | `#111111` | `#111111` |
| `--lr-live-text` | ensureContrast(live,[bg,panel,surface]) | `#ff7b5c` | `#ad4a20` |
| `--lr-backdrop` | fixed | `rgba(9,12,13,0.72)` | `rgba(37,40,41,0.45)` |

Tile tints (`--lr-tile-1..8`, `model.ts:178-180, 229-236, 335-337`): hues
`[18,42,88,145,188,214,258,322]`; dark `hsl(h,.30,.30)`, light `hsl(h,.45,.85)`, then
mixed toward bg in 5% steps until text contrast ≥ 4.5 (step 0 already passes for both
defaults).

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

Tailwind neutral overrides (`model.ts:299-334`; used by any `*-neutral-*` utility):

| Shade | Dark | Light |
|---|---|---|
| 50/100/200/300 | `#eef0ee` | 50 `#f8f5f0`, 100 `#f4f0e9`, 200 `#ece7df`, 300 `#dcd6cc` |
| 400/500/600 | `#a4abb1` | `#5c646b` |
| 700 | `#2c3032` | `#252829` |
| 800 | `#272b2d` | `#252829` |
| 900 | `#1d2021` | `#252829` |
| 950 | `#17191a` | `#252829` |

Static fallbacks in `index.css:6-18` (`@theme`) are overwritten at runtime by the
values above; ignore them.

### 1.3 Colours computed by `color-mix()` in shell CSS (pre-resolved)

`color-mix(in srgb, A p%, B)` = per-channel `A*p + B*(1-p)`.

| Use (file:line) | Expression | Dark | Light |
|---|---|---|---|
| Header search placeholder (`components/chat.css:78-80`) | subtle 80% + panel | `#74797c` | `#868889` |
| Header search border on hover / with text (`chat.css:81-86`) | border 82% + text 18% | `#4f5354` | `#bbb7af` |
| Header search border focused (`chat.css:91-93`) | accent 70% + border | `#b78f48` | `#e4b464` |
| Header Live pill bg (`chat.css:2020`) | live 10% + bg | `#2e2321` | `#f5e6dc` |
| Header Live pill border (`chat.css:2017-2018`) | live 45% + border | `#8b5245` | `#dc9f80` |
| Live hint strip bg (`.lr-live-hint`) | live 9% + bg | `#2c2220` | `#f5e7de` |
| Call-bar control "off" bg on panel (`voice/room.css:1189-1191`) | danger-bg 16% over panel | `#2f2323` | `#ead3cd` |
| Call-bar Verlassen hover (`room.css:1238-1240`) | danger-bg + 12% black | `#7e2a28` | `#9e3431` |
| Speaking glow (`index.css:1270-1272`) | speaking @30% / @45% alpha | `rgba(133,214,155,.30)` / `.45` | `rgba(40,122,69,.30)` / `.45` |

### 1.4 Radii (`model.ts:290-294, 327, 374-381`; `index.css:127`)

Style `clear` (both defaults). Soft/terminal given for other presets.

| Token | clear | soft | terminal |
|---|---|---|---|
| `--lr-radius-xs` | 3px | 6px | 1px |
| `--lr-radius-sm` = `--lr-radius-small` | 5px | 8px | 2px |
| `--lr-radius-md` = `--lr-radius` | 7px | 12px | 2px |
| `--lr-radius-lg` | 10px | 16px | 2px |
| `--lr-radius-xl` | 14px | 20px | 3px |
| `--lr-radius-full` | 999px | 999px | 999px |

Tailwind `rounded-*` map: xs→xs, sm/md/lg→sm, xl→md, 2xl/3xl→xl (`model.ts:340-346`).
`--lr-font` for `terminal` style is `ui-monospace, "Cascadia Code", monospace`
(`model.ts:370-373`); both defaults use Inter.

### 1.5 Shadows (`model.ts:382-389`)

| Token | Dark | Light |
|---|---|---|
| `--lr-shadow-1` (menus, popovers, tooltips) | `0 8px 24px rgba(0,0,0,.32)` | `0 8px 24px rgba(60,45,20,.12)` |
| `--lr-shadow-2` (sticky bars, dialogs) | `0 18px 48px rgba(0,0,0,.5)` | `0 18px 48px rgba(60,45,20,.18)` |
| `--lr-shadow-card` | `none` (clear) | `none` (clear); soft style: `0 6px 22px #00000012` |
| User menu (`index.css:1221`) | `0 8px 25px rgba(0,0,0,.2)` (`#0003`) | same |

Format: `x y blur [spread] colour`. egui: draw as a blurred rect (egui `Shadow { offset:[0,8], blur:24, spread:0, color }`).

### 1.6 Type scale (`index.css:98-107`)

Shorthand is `weight size / line-height`. All use `--lr-font` (Inter).

| Token | Weight | Size | Line height | Line box |
|---|---|---|---|---|
| `--lr-type-caps` | 600 | 11px | 1.3 | 14.3px (always with `letter-spacing:.06em` = 0.66px, UPPERCASE) |
| `--lr-type-meta` | 400 | 12px | 1.4 | 16.8px |
| `--lr-type-ui` | 500 | 13px | 1.35 | 17.55px |
| `--lr-type-body` | 400 | 14px | 1.5 | 21px |
| `--lr-type-title-sm` | 600 | 16px | 1.3 | 20.8px |
| `--lr-type-title` | 600 | 20px | 1.25 | 25px |
| `--lr-type-page` | 700 | 28px | 1.15 | 32.2px |
| `--lr-type-hero` | 700 | clamp(28px, 3vw, 36px) | 1.1 | 1280w: 36px (3vw=38.4→clamped); 1600w: 36px |
| `--lr-type-input-touch` | – | 16px | – | touch only |

Other viewport-dependent sizes in `index.css` (not shell, for reference):
`.living-room-title` `clamp(32px,3.23vw,48px)` → 1280w: 41.34px, 1600w: 48px;
`.living-room-subtitle` `clamp(18px,1.85vw,27px)` → 1280w: 23.68px, 1600w: 27px
(`index.css:1560-1570`).

### 1.7 Spacing, controls, layout, motion (`index.css:108-160`)

| Token | Value |
|---|---|
| `--lr-space-0_5 / 1 / 1_5 / 2 / 3 / 4 / 5 / 6 / 8 / 10` | 2 / 4 / 6 / 8 / 12 / 16 / 20 / 24 / 32 / 40 px |
| `--lr-control-xs / sm / md` | 28 / 32 / 36 px (all 44 under coarse pointer) |
| `--lr-rail-width` | 64px |
| `--lr-sidebar-width` | 224px (256 under coarse pointer, `index.css:1976-1980`) |
| `--lr-navigation-width` | 288px (rail + sidebar) |
| `--lr-members-width` | 248px |
| `--lr-header-height` | 52px |
| `--lr-dock-height` | 56px (61 coarse) – bottom strip incl. its 1px top border |
| `--lr-media-space` | 64px default; set at runtime to the measured call-bar height (`components/VoiceSessionControls.tsx:74-89`), = 56px for a one-row bar |
| `--lr-ui-scale` | 1 (Kompakt, default) / 1.125 (Standard) / 1.25 (Groß) – `interface/preferences.ts:6-22`; applied as `html { zoom }` (`index.css:193-201`). Port: multiply egui `pixels_per_point` by it. |
| `--lr-rail-gap`, `--lr-list-*` | the row heights and gaps of the server rail, the channel list and the member list, by "Dichte" (table below) |
| `--lr-dur-micro / fast / dur / large / exit / large-exit` | 100 / 120 / 180 / 240 / 130 / 170 ms (all 0 with reduced motion) |
| `--lr-ease` = `--lr-ease-enter` | cubic-bezier(0.2, 0.8, 0.2, 1) |
| `--lr-ease-standard` | cubic-bezier(0.2, 0, 0, 1) |
| `--lr-ease-exit` | cubic-bezier(0.4, 0, 1, 1) |
| `--lr-press-scale` | 0.97 (buttons scale while pressed) |

"Dichte" (Settings › Darstellung, GEL-236) sets `html[data-density]`; native
`theme::layout::ListSizes` has the same numbers. "Komfortabel" is the default,
and the measures in §4, §5 and §7 are its own. Text, avatars and rail tiles keep
their size in every step.

| Token | Kompakt | Komfortabel | Geräumig | Sets |
|---|---|---|---|---|
| `--lr-rail-gap` | 12 | 16 | 20 | between two rail tiles (row pitch 44 + gap; between the rail's footer buttons: gap − 4) |
| `--lr-list-row` | 30 | 34 | 38 | channel row, category row, "Übersicht" |
| `--lr-list-row-gap` | 0 | 2 | 4 | under a channel row and a member row |
| `--lr-list-person` | 24 | 28 | 32 | person in a voice channel (§5.7) |
| `--lr-list-member` | 38 | 42 | 46 | least height of a member row |
| `--lr-list-member-pad` | 2 | 4 | 6 | above and below a member row's text |
| `--lr-list-group-gap` | 12 | 16 | 20 | above the next member group, on top of the row gap |

Under a coarse pointer the channel, category, "Übersicht", person and member rows
are at least 44 tall in every step.

Hover/selected colour changes on rows/buttons transition `background-color, border-color,
color` over 100ms `ease-standard` (`index.css:247-279`).

Focus ring (keyboard only, `index.css:235-240`): 2px solid `--lr-focus` outline at
2px offset, plus a 2px `--lr-bg` box-shadow gap.

### 1.8 Breakpoints that affect the shell

| Query | Effect | 1280×800 | 1600×900 |
|---|---|---|---|
| `max-width: 1130px` | member list becomes a drawer + "Mitglieder" button (`index.css:1618-1717`, `chat.css:1996-2006`) | not active | not active |
| `min-width: 1131px` | toggled-off member panel is `display:none` (`chat.css:2002-2006`) | active | active |
| `max-width: 1023px` | call-bar hides button words (`room.css:1243-1251`) | not active | not active |
| `min-width: 801px` | call bar starts at x=288 and shares the 56px strip with the user panel, which grows with a taller bar (`room.css:980-996`, `index.css` `.has-active-media .user-panel`) | active | active |
| `max-width: 800px` | navigation (rail+sidebar) becomes a left drawer, mobile top bar (`index.css:1718-1915`) | not active | not active |
| `max-width: 640px / 480px / 370px` | phone tweaks | not active | not active |
| `pointer: coarse` | 44px targets | never (desktop) | never |

So at 1280×800 and 1600×900 the layout is identical except the width of the main column.

### 1.9 Stacking order of shell overlays (paint order, low → high)

| z | Element | Source |
|---|---|---|
| 35 | server menu (`.shell-menu` under the server name) | `index.css:717, 1212` |
| 40 | call bar `.voice-session-dock` | `voice/room.css:938` |
| 60 | `.ui-popover` (row right-click menu, status popover) | `components/ui/ui.css:638` |
| 70 | server-rail tooltip `.server-tile-tip` (position fixed) | `index.css:577` |
| 100 | skip link "Zum Inhalt springen" (only on keyboard focus) | `index.css:305` |

---------------------------------------------------------------------------------

## 2. Fonts

### 2.1 Files and faces (`index.css:42-78`, `fonts/INTER-PROVENANCE.json`)

Family name "Gelabber Inter" = Inter 4.1 variable, served from `web/src/fonts/`:

| File | Style | Axes | Unicode range |
|---|---|---|---|
| `InterVariable-latin.woff2` | normal | wght 100–900 (default 400), opsz 14–32 | U+0000-00FF, U+0131, U+0152-0153, U+02BB-02BC, U+02C6, U+02DA, U+02DC, U+0304, U+0308, U+0329, U+2000-206F, U+20AC, U+2122, U+2191, U+2193, U+2212, U+2215, U+FEFF, U+FFFD |
| `InterVariable-latin-ext.woff2` | normal | same | U+0100-02BA, U+02BD-02C5, U+02C7-02CC, U+02CE-02D7, U+02DD-02FF, U+1E00-1E9F, U+1EF2-1EFF, U+2020, U+20A0-20AB, U+20AD-20C0, U+2113, U+2C60-2C7F, U+A720-A7FF |
| `InterVariable-Italic-latin.woff2` | italic | same | as latin |

Fallback stack: `system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif`
(`model.ts:373`). Rendering: `font-synthesis: none; text-rendering: optimizeLegibility;
-webkit-font-smoothing: antialiased` (`index.css:88-90`). No `font-feature-settings`
anywhere; `font-variant-numeric: tabular-nums` only on counters noted below.

### 2.2 Vertical metrics (read from the woff2)

unitsPerEm 2048; hhea/typo ascender 1984 (0.96875 em), descender −494 (0.24121 em),
lineGap 0; xHeight 1118; capHeight 1490. Glyph content height = 1.20996 em.

### 2.3 Weights actually used in the shell

| Weight | Where |
|---|---|
| 400 | channel/DM row names, participant names, member status/voice lines, `--lr-type-meta`, body text |
| 500 | `--lr-type-ui` (menus, tooltip, search field) |
| 600 | server tile letters, server name, category/section caps, member names, user panel name, active "Übersicht", avatar initials, unread channel names, tooltip name |
| 650 | main header channel name `h1`, "Mitglieder" heading, member group headings |
| 700 | unread count pills, "LIVE" chips, sidebar brand "Gelabber" |

### 2.4 Port notes (egui)

- egui cannot set variable axes. Generate static instances from the variable TTF
  (`fonttools varLib.instancer`) for wght 400, 500, 600, 650, 700 at opsz 14 (browsers
  use `font-optical-sizing:auto`, i.e. opsz = font-size clamped to 14–32; every shell
  text is ≤ 16px, so opsz 14 for ≤14px; use opsz = size for 15/16px headings if you
  want the last few %). Register each as its own egui `FontFamily::Name`.
- CSS centres the glyph box (1.20996 em) in the line box: top of glyph box =
  `(line_height − 1.20996·size)/2` from the line-box top; baseline =
  that + 0.96875·size. Use this to place egui galleys so text lands on the same pixel
  rows as Chrome.
- Letter-spacing values below must be applied (egui `TextFormat::extra_letter_spacing`).

---------------------------------------------------------------------------------

## 3. Shell layout at 1280×800 (and 1600×900)

Component tree (route `/s/$serverId/c/$channelId`, `pages/WorkspaceLayout.tsx:97-209`,
`pages/ChannelPage.tsx:68-106`):

```
.app-shell.app-shell-workspace  (100vh, bg --lr-bg)          index.css:280-302
└ .workspace (flex row, h 100%)                               index.css:316-321
  ├ dialog.workspace-navigation (w 288, static on desktop)    index.css:398-428
  │  ├ nav.server-rail      x 0..64                           ServerRail.tsx:147-168
  │  └ aside.channel-sidebar x 64..288                        ChannelSidebar.tsx:206-357
  └ .workspace-main (flex 1, column)                          index.css:322-330
     ├ header.workspace-mobile-topbar  display:none ≥801px    index.css:339-341
     └ main.workspace-content
        └ ChannelPage row: [.lr-channel-content flex 1][dialog.member-panel-drawer w 248]
section.voice-session-dock (fixed, only in a call)            room.css:936-996
```

Absolute boxes (x from left, y from top, width × height):

| Box | 1280×800 | 1600×900 | Background | Separator |
|---|---|---|---|---|
| Server rail | x0 y0 64×800 | 64×900 | `--lr-rail` | 1px `--lr-border` on its right edge (x=63) |
| Channel sidebar | x64 y0 224×800 | 224×900 | `--lr-panel` | 1px `--lr-border` right edge (x=287) |
| Main column | x288 y0 744×800 | x288 1064×900 | `--lr-bg` | – |
| Main header | x288 y0 744×52 | 1064×52 | `--lr-bg` | 1px `--lr-border` bottom (y=51) |
| Member panel | x1032 y0 248×800 | x1352 248×900 | `--lr-panel` | 1px `--lr-border` left edge (x=1032 / 1352) |
| User panel | x64 y744 223×56 | y844 | `--lr-panel` | 1px `--lr-border` top (y=744 / 844) |
| Call bar (in a call) | x288 y744 992×56 | x288 y844 1312×56 | `--lr-panel` | 1px `--lr-border` top |

With the member panel toggled off (`MemberPanelToggle`), the main column is 992 / 1312 wide.
While a call runs, `.workspace-content` gets `padding-bottom: --lr-media-space` (56px)
(`index.css:392-395`), so main column AND member panel end at y=744 (1280×800) and
the call bar sits under both of them. The channel sidebar and the rail are NOT
shortened: the user panel (x64..287) and the call bar (x288..1280) form one
continuous 56px strip with the same top line and colour. A call bar taller with a
notice in a row of its own makes the user panel as tall, its row kept in the first
56px (GEL-515, `ui-voice.md` § call bar). The rail column keeps
running to the bottom edge (the rail has no bottom strip).

---------------------------------------------------------------------------------

## 4. ServerRail (`components/ServerRail.tsx`, CSS `index.css:437-631`)

### 4.1 Column

`index.css:437-447`: width 64 (content 63 because of the 1px right border), full
height, flex column, items centred horizontally, bg `--lr-rail`. No separators exist
between items (none in markup or CSS).

Horizontal centre of every 44px item: content width 63 → item x = 9.5..53.5 (Chrome
lays it at a half pixel; drawing at x=9.5 or 10 is indistinguishable for SSIM).

Vertical stack: Home tile (52) → server list (scroll, `flex: 0 1 auto`, so it is only
as tall as its content) → footer with "+" directly after the last server (it is NOT
pinned to the bottom).

### 4.2 Home / DM button (`ServerRail.tsx:184-229`, `index.css:448-468`)

| Property | Value |
|---|---|
| Wrapper `.server-home-tile` | full width × 52 (`--lr-header-height`), centres child; no bottom border |
| Button `.server-home-link` | 44×40, radius `--lr-radius` 7px, colour `--lr-text`, bg transparent |
| Position at 1280×800 | x 9.5..53.5, y 6..46 |
| Icon | `ChatIcon` size 27 (centred) |
| Hover or active (DM route) | bg `--lr-hover`; icon colour `--lr-accent-text` |
| Tooltip / a11y | native `title` "Direktnachrichten" |
| Edge pill | as 4.5 (`is-unread` when DM count>0 or dot) |
| Count badge | as 4.6 (DM mention/message count) |

### 4.3 Server list (`ServerRail.tsx:233-356`, `index.css:499-519`)

- Scroll container: padding 8px top/bottom, `overflow-y:auto`, thin scrollbar.
- Row pitch 60px (`TILE_PX`, `ServerRail.tsx:136`); each row centres a 44×44 tile, i.e.
  8px above and below.
- Tile k (0-based) at 1280×800: y = 68 + 60k .. 112 + 60k; x 9.5..53.5.
- Loading state: 3 placeholder tiles (`ServerRail.tsx:171-182`, `index.css:516-519,
  556-567`): rows 60px, tile bg `--lr-surface`, opacity pulse 1 → 0.45, 1.4s
  ease-in-out infinite alternate.
- Order (v0.31, GEL-189; `railOrder.ts`, native `shell/rail/order.rs`): the account's own,
  the same on all its devices. A tile is dragged with the mouse: it stays in its row at
  opacity 0.4, a copy follows the pointer, and a 60×3 line in `--lr-accent` marks the gap
  it would go to, none in the gaps beside its own row. Esc puts it back; held at the edge,
  the list scrolls. A finger never drags. On a focused tile Strg/⌘+Umschalt+↑/↓ moves it
  one row and keeps the focus on it. The tile's menu has "Nach oben" and "Nach unten",
  greyed out at the ends. After each move a live region says "Position 3 von 8". A failed
  write puts the order back with the toast "Anordnung nicht gespeichert." DMs, inbox,
  "Server hinzufügen" and "Entdecken" keep their places.
- Folders (v0.31, GEL-192; `RailFolder.tsx`, `railLayout.ts`, native
  `shell/rail/folders.rs`): two servers or more, one tile of the list. Let go on the middle
  half of a tile, a server makes a folder with it or joins the folder; the tile gets a 3px
  ring in `--lr-accent`, 2px off. The outer quarters are the gap beside it. The menus have
  the same: "Zu Ordner hinzufügen…", "Aus Ordner entfernen", and on the folder
  "Umbenennen", "Farbe" and "Ordner auflösen". A click opens or closes a folder in place,
  kept per account on the device; a new one is open.
  - Closed: 44×44, radius `--lr-radius-lg`, bg 30% of the folder's colour over
    `--lr-surface`; up to four of its servers' pictures at 17×17, 2px apart. The count,
    pills, own-call marker and edge bands stand for its servers'.
  - Open: `FolderIcon` 22px, and behind the folder's rows a panel, inset 6px, 4px from the
    rows' edges, radius `--lr-radius-lg` + 4px, 16% of the colour over `--lr-rail`.
  - Colour: the role palette, stored by name; none is neutral.
  - A v0.30 server offers none of this (remove in v0.32).

### 4.4 Server tile (`ServerRail.tsx:358-450`, `index.css:523-555`, `chat.css:2110-2112`)

| Property | Value |
|---|---|
| Size | 44×44 |
| Radius at rest | `calc(--lr-radius-lg * 2.2)` = 22px → a circle |
| Radius hover / active | `--lr-radius-lg` = 10px (animates 120ms `--lr-ease`) |
| Background without icon | tile tint `--lr-tile-N`, N = `tileTone(server.id)` (see 4.8) |
| Uploaded icon | image `object-fit: cover`, fills 44×44 with the same rounding (`index.css:549-555`) |
| Letters | `tileInitials(name)` (4.8), `600 15px / 1` Inter, letter-spacing 0.01em (0.15px), colour `--lr-text`, centred |
| Active (current server) | no ring: the 28px edge pill (4.5) and the hover radius mark it, so the accent ring stays the keyboard focus |
| Muted server | whole tile `opacity: 0.6` |

### 4.5 Edge pill / selected indicator (`index.css:469-498`)

Pseudo-element on tiles and the home button: x = item.left − 10 (≈ x −0.5..3.5 of the
window, i.e. flush with the rail's left edge), width 4px, vertically centred on the
item, radius `0 4px 4px 0` (rounded on the right only).

| State | Height | Colour |
|---|---|---|
| hidden (default) | 0 | `--lr-muted` (so grow/shrink never flashes accent) |
| `is-unread` (any unread/mention, not active) | 8px | `--lr-accent` |
| hover, not active | 16px (keeps unread colour if unread, else muted) | – |
| active (current server / DM route) | 28px | `--lr-text` |

Height and colour animate 120ms `--lr-ease`.

### 4.6 Unread count on rail items (`messages/UnreadBadge.tsx:11-66`, `components/ui/ui.css:421-462`, `index.css:568-573`)

Shown only when the mention/DM count > 0 (plain unread shows only the pill, no dot):

| Property | Value |
|---|---|
| Position | absolute, right −5px, bottom −5px of the 44px tile (or 44×40 home button) |
| Size | min 18×18, padding 0 5px, radius 999px (pill grows with digits) |
| Fill / text | bg `--lr-accent`, text `--lr-accent-ink` (unread marks are the accent) |
| Font | `700 11px / 1`, letter-spacing 0, no uppercase |
| Ring | `box-shadow: 0 0 0 2px --lr-rail` |
| Text | count, `"99+"` when > 99 |
| Appear animation | scale .5→1 + opacity 0→1, 180ms ease-enter, only when it appears while visible (`index.css:894-902`) |

### 4.6a Call marker (GEL-173, `ServerRail.tsx` `useTileInfo`, `index.css` `.server-tile-call`)

Someone sits in one of the server's voice channels (`railMarker`, `voice/railCalls.ts`;
native `rail_marker` in `screens/shell/rail.rs`). It takes the tile's upper corner; the
count keeps the lower one.

| Property | Value |
|---|---|
| Position | absolute, right −5px, top −5px of the 44px tile |
| Size | 18×18 circle, the count's size; Live 22×18, radius `--lr-radius-small` (the LIVE tag's shape) |
| Ring | `box-shadow: 0 0 0 2px --lr-rail`, as the count's |
| Glyph | 13px; speaker, or the on-air sign for a Live |
| Appear animation | as the count's: scale .5→1 + opacity 0→1, `--lr-dur` ease-enter, only when a call comes while the rail is on screen (not with the server's first voice snapshot) (GEL-508) |
| Others' call | bg `--lr-muted`, glyph `--lr-rail` |
| Own call (this device sits there) | bg `--lr-online`, glyph `--lr-rail`; the channel list marks the own call in the same green |
| Live (wins over the own call) | bg `--lr-live`, glyph `--lr-on-live` |
| Muted server | faded with the tile (opacity 0.6) |
| Blocked server | none |
| Accessible text | in the tile's description: the call lines and the target sentence; the marker's own label (`Im Sprachkanal`, `Live im Sprachkanal`) only while the lines are not known yet (the server's names not read); `Du bist hier im Sprachkanal` always for the own call (GEL-508) |
| Touch (web) | no tooltip: the call lines (as in the tooltip, `--lr-type-meta`, wrapping anywhere), or the marker's label while they are not known yet, head the tile's menu, over a 1px `--lr-border` rule, padding 4px 10px 8px (`RowMenu` `intro`, `.shell-row-menu-intro`) (GEL-508) |
| Ink contrast over the built-in themes | muted vs rail ≥ 4.5:1, online vs rail ≥ 3.7:1, on-live vs live ≥ 4.7:1 |

Join requests that wait (v0.30, GEL-146; `.server-tile-requests`, native `requests_badge`), for
whoever answers them: left −5px, top −5px of the tile, height 18, padding 0 4px, gap 2px, radius
`--lr-radius-small`, bg `--lr-text`, ink `--lr-rail`, the ring of the count; an 11px `UserPlusIcon`
and the number in `700 11px / 1`, above nine "9+". It is never added to the count of mentions. The
tile's tooltip and description say "2 Beitrittsanfragen". On a muted server it fades with the tile.

The keyboard focus ring is drawn under the marker and the count: their rail-coloured rings
cut it, not the other way round.

### 4.6b Edge bands (GEL-173, `ServerRail.tsx` `ServerList`, `index.css` `.server-rail-edge`, `.server-rail-jump`)

A server with a mention or a Live that scrolled out of view (`outOfView`,
`components/railEdges.ts`: a tile is above once its middle has left at the top, below once
its bottom edge is cut, since its count sits at the bottom corner; GEL-508) gets a button in a band
at that edge of the list: under the DM line above it, over the foot's line below it. The
band takes its room from the list, so it lies on no tile; when the upper band comes or goes,
the list scrolls by its height and the tiles stay put, except during a scroll a band's button
started.

| Property | Value |
|---|---|
| Band | flex column, centred, gap 4px, padding 4px 0: 26px for one button, 48px for two |
| Order | a Live first, then the mention (the call comes first, as in the tooltip) |
| Button face | height 18, min-width 32, max-width 44 (a tile), padding 0 6px, radius full, `--lr-shadow-1` |
| Content | a 12px down arrow (turned 180° above), 1px gap, then `@` in `700 11px / 1` or the 13px on-air sign |
| Mention | bg `--lr-accent`, ink `--lr-accent-ink` (the count's colours) |
| Live | bg `--lr-live`, ink `--lr-on-live` |
| Hover | `filter: brightness(1.08)` |
| Focus | `0 0 0 2px --lr-rail, 0 0 0 4px --lr-focus` around the face |
| Enter | opacity 0→1 and 4px towards its edge → 0, `--lr-dur` `--lr-ease-enter` |
| Coarse pointer | the button grows to 44×44 around the face; the band's gap and padding go |
| Click | scrolls the nearest such server to the middle (at once under reduced motion); a keyboard press moves the focus to that tile |
| Accessible name | "3 Erwähnungen weiter unten", "Mehr als 99 Erwähnungen weiter oben" (the counts on that side summed), "Live weiter oben / unten" |

### 4.7 Tooltip beside a tile (`ServerRail.tsx:258-353`, `index.css:575-609`, `components/tooltipTiming.ts:6-11`)

| Property | Value |
|---|---|
| Anchor | left = tile right edge + 12px, vertical centre = tile centre |
| Box | max-width 260, padding 7px 10px, flex column gap 2px, border 1px `--lr-border`, radius `--lr-radius-sm` 5px, bg `--lr-elevated`, shadow `--lr-shadow-1`, z above everything |
| Line 1 | server name, `--lr-type-ui` with weight 600, colour `--lr-text`, wraps anywhere; every other line wraps anywhere too (a long channel name, GEL-508) |
| Call lines (GEL-173, optional) | one per occupied voice channel, at most two: `--lr-type-meta` in `--lr-text`, flex with a 6px gap after a 13px speaker in `--lr-muted`, or after the LIVE tag (`.channel-row-live`) for a channel with a Live. Text `"Sofa: Jonas, Mira +2"` (up to three names, sorted as the sidebar); with a Live who is live first: `"Jonas ist live in Sofa, mit Mira +2"`, `"Du bist live in Sofa"` |
| More calls (optional) | `"+1 weiterer Sprachkanal"`, muted |
| Unread line (optional) | `--lr-type-meta`, `--lr-muted`; text: `"<n> Erwähnung"` (n=1) / `"<n> Erwähnungen"` / `"Mehr als 99 Erwähnungen"`; else `"Ungelesene Nachrichten"`; else `"Stummgeschaltet"`; else none |
| Target line (last) | where a click leads, the quietest line, short as it shows on every hover (GEL-508): `--lr-type-meta` in `--lr-subtle`; `"→ Übersicht"`, `"→ #allgemein"`, `"→ Sprachkanal Kino"`, `"→ Zuletzt geöffneter Kanal"`. The tile's description keeps the sentence: `"Öffnet die Übersicht"`, `"Öffnet #allgemein"`, `"Öffnet den Sprachkanal Kino"`, `"Öffnet den zuletzt geöffneten Kanal"` |
| Timing | first hover waits 200ms; leaving keeps it 80ms; next tile within 400ms shows at once and the tip just moves. On the web this holds along the whole rail, from the DM button through the servers to `Entdecken`: one tooltip at a time, the one before goes as the next comes (GEL-508) |
| Enter animation | opacity 0→1, translateX 8→12px, 120ms ease-enter |
| Name-only controls (web) | the DM button, `Server hinzufügen` and `Entdecken` show their name in this tooltip (line 1 only), with the same timing and Escape; no browser `title` on the rail (GEL-508). The last two share one, so moving between them does not wait again |

### 4.8 Tint and letter algorithms (`components/initials.ts`)

- `tileTone(id)` (`initials.ts:27-31`): `hash = 0; for each char of id: hash = (hash*31 + charCode) >>> 0` (u32 wrapping); tone = `hash % 8 + 1`. Use `u32::wrapping_mul(31).wrapping_add(c)`; iterate UTF-16 code units for ASCII ids (UUIDs).
- `personTint(name)` for avatar initials (`initials.ts:43-53`): FNV-1a 32-bit (`hash=0x811c9dc5; hash ^= codePoint; hash = hash*0x01000193` wrapping), then `hash ^= hash>>>16; hash *= 0x45d9f3b; hash ^= hash>>>16`; tone = `hash % 8 + 1`.
- `initials(name)` (`initials.ts:1-9`): first code point of the first two whitespace-separated words, uppercased; `"?"` if empty.
- `tileInitials(name)` (`initials.ts:16-21`): one-word name → first letter upper + second letter lower ("Gaming" → "Ga"); otherwise `initials`.

### 4.9 Add server (`ServerRail.tsx:155-165`, `index.css:610-631`)

| Property | Value |
|---|---|
| Footer | full width, padding 5px top, 16px bottom → 65px tall, directly below the list |
| Button | 44×44 circle (radius 50%), border 1px DASHED `--lr-border-strong`, bg transparent |
| Icon | `PlusIcon` size 20, colour `--lr-online-text` (#85d69b dark / #277643 light) |
| Hover | border becomes solid, bg `--lr-hover` |
| Tooltip | the rail's, "Server hinzufügen" (§4.7, GEL-508) |
| Example | 3 servers at 1280×800: list y 52..248, footer y 248..313, button y 253..297 |

### 4.10 Entdecken (v0.10, `ServerRail.tsx` `DiscoverTile`, `index.css` `.server-discover-tile`)

Only while `GET /api/directory` answers `enabled: true` (a failed read hides it, as the web's `retry: false` does). It sits in the footer under "Server hinzufügen", 12px apart (the footer's `gap`), so the footer grows by 56px.

| Property | Value |
|---|---|
| Tile | 44×44 square, radius `--lr-radius`, bg transparent |
| Icon | `CompassIcon` size 22, colour `--lr-muted` |
| Hover | bg `--lr-hover`, icon `--lr-text` |
| Active (`/discover`) | bg `--lr-selected`, icon `--lr-accent-text`; `aria-current="page"` |
| Tooltip and name | the rail's tooltip (§4.7, GEL-508) and `aria-label` "Entdecken" ("Discover"); a link to `/discover` without search, language or topic |
| Example | 2 servers at 1280×800: add button y 193..237, tile y 249..293 |
| Native | `screens/shell/rail.rs` `discover_tile`; the status lives in `screens/discover` (`enabled`) |

The page's sidebar filters by language and, from v0.30 on (GEL-168), by topic: under "SPRACHE" and, 8px lower, "THEMA", each "Alle" and what has listings, one at a time; both and the search live in the address (`?q=&lang=&topic=`), and a topic the client does not know shows all. The column scrolls. A row's meta line reads "Deutsch · Musik · 48 Mitglieder".

While strangers can find a server there, each of its members reads one quiet line, "In Entdecken gelistet · Beitritt offen" or "… · Beitritt auf Anfrage" (`ServerDetail.directory_join_mode`), in `--lr-type-meta`, `--lr-muted`: on the overview 10px under the greeting (`.overview-listed`) and above the entries of the server menu with a rule under it (`.shell-row-menu-intro`). It cannot be dismissed and goes with the listing.

#### Own requests (`/join-requests`, v0.30, GEL-150; `pages/OwnRequestsPage.tsx`, native `screens/discover/own.rs`)

One's requests to join that wait, and those declined while the 7 days last. The page stands while
the directory is off, too; the directory's sidebar is beside it only while it is on.

| Part | Spec |
|---|---|
| Ways there | secondary md **"Deine Anfragen"** 12px after Entdecken's search; in "Server hinzufügen", under the two choices, the link **"Deine Beitrittsanfragen"** while there is a request; the notice of a decline |
| Head | as Entdecken: h1 "Deine Anfragen", "Server, denen du beitreten möchtest. Eine abgelehnte Anfrage steht hier, bis du wieder anfragen kannst." |
| Rows | as Entdecken's: tile 56, name, "Angefragt am 20. Dezember 2026" (meta); declined also "Nicht angenommen. Du kannst ab dem 29. Dezember 2026 wieder anfragen."; waiting: secondary md **"Zurückziehen"** |
| Empty, failed | "Du hast keine Beitrittsanfragen." / LoadError "Deine Anfragen konnten nicht geladen werden." |
| Request dialog | the message field's label is the server's question, over as many lines as it takes; without one "Nachricht (optional)", or "Nachricht" where the server requires a message. Under a question that needs no answer the hint is "Optional, bis zu 300 Zeichen." |

---------------------------------------------------------------------------------

## 5. ChannelSidebar (`components/ChannelSidebar.tsx`, CSS `index.css:633-973, 1953-1975, 2124-2171`, `components/shell.css:4-50`)

### 5.1 Column (`index.css:633-646`)

Width 224 (content 223, 1px right border `--lr-border`), full height, flex column,
bg `--lr-panel`, `overflow-y:auto` (thin scrollbar). Children top to bottom:
header 52 → "Übersicht" link → channel list (flex 1, min-height 156) → user panel
(pinned to bottom with `margin-top:auto`).

### 5.2 Header (`ChannelSidebar.tsx:208-283`, `index.css:648-748`)

| Element | Spec |
|---|---|
| `header.server-sidebar-heading` | height 52 incl. 1px bottom border `--lr-border`; flex row, items centred, gap 2px, padding 0 6px 0 8px |
| Server-menu button (`summary`) | flex 1; height 38; padding 0 8px; gap 6px; radius `--lr-radius-sm` 5px; hover or menu open → bg `--lr-hover`. Native title = server name |
| Server name `h2` | `600 15px / 1.3` (line box 19.5), letter-spacing −0.01em (−0.15px), `--lr-text`, single line, ellipsis |
| Muted mark | only when the server is muted: `BellOffIcon` 15px, `--lr-muted`, title "Stummgeschaltet" |
| Chevron | `ChevronIcon` 16px, `--lr-muted`, pushed right (`margin-left:auto`); rotates 180° while the menu is open (120ms) |
| Quick switcher button | v0.31 (GEL-196): as the invite button, left of it, `SearchIcon` 16px; title "Springen zu …" |
| Invite button | `.shell-icon-button` 30×34, radius 7, `--lr-muted`; hover bg `--lr-hover` + `--lr-text`; icon `LinkIcon` 16px; title "Einladen" |
| Banner | v0.30 (GEL-130), only when the server has one: the picture covers the header under black 60 %, name and icons are `#fff` in every theme (at least 4.5:1 on a white picture); hover bg black 35 % |

Geometry at 1280×800 (header content is 51 tall above the 1px border): menu button x 72..217, y 6.5..44.5; quick switcher button x 219..249 and invite button x 251..281, y 8.5..42.5.

Server menu popup (`ChannelSidebar.tsx:220-278`, `index.css:713-748`, `shell.css:4-50`):

| Property | Value |
|---|---|
| Position | absolute, top = button bottom + 6px, left = button left; width max(button width, 208px) |
| Box | flex column gap 2px, padding 8px, border 1px `--lr-border`, radius `--lr-radius-lg` 10px, bg `--lr-elevated`, shadow `--lr-shadow-1`, z 35 |
| Item | min-height 36, padding 0 10px, gap 10px, radius 5px, `--lr-type-ui` (500 13px/1.35), `--lr-text`; icon 16px `--lr-muted`; hover bg `--lr-hover` |
| Items (order) | `LinkIcon` "Einladen"; `BellIcon` (or `BellOffIcon` if muted) "Benachrichtigungseinstellungen…"; the check items "Stumme Kanäle ausblenden" and "Teilnehmer nur als Avatare" (GEL-182, §5.4), a `CheckIcon` in `--lr-accent-text` while on; if `manage_channels`: `PlusIcon` "Kanal erstellen", `PlusIcon` "Kategorie erstellen"; `CheckIcon` "Rollen wählen" (v0.30, GEL-163: not for the owner, while the server has roles that members pick; ui-auth-settings-dialogs §8.5); `FileIcon` "Regeln" (v0.30, GEL-160: while the server has rules; ui-auth-settings-dialogs §8.6); then: `GearIcon` "Servereinstellungen" (with `manage_server`) or `UsersIcon` "Mitglieder"; under it, while requests wait for the viewer (v0.30, GEL-146): `UserPlusIcon` "Beitrittsanfragen (2)" |
| Open / close | opacity 0→1 + scale .96→1 from top-left, 180ms ease-enter; close 130ms ease-exit |
| Geometry at 1280×800 | the `details` wrapper is 72..249 × 38 (y 6.5..44.5), so width = max(177, 208) = 208 → popup x 72..280, top y 50.5; height = 2·8 padding + 2 border + n·36 + (n−1)·2 (5 items → 196, so y 50.5..246.5) |

### 5.3 "Übersicht" link (`ChannelSidebar.tsx:285-294`, `index.css:749-775`)

| Property | Value |
|---|---|
| Box | margin 10px 8px 2px → x 72..279 (207 wide), y 62..96 at 1280×800; min-height 34; padding 6px 10px; gap 10px; radius 7 |
| Content | `ChatIcon` 20px + "Übersicht", 14px weight 400, line box 21 |
| Rest | colour `--lr-muted`, no bg |
| Hover | bg `--lr-hover`, colour `--lr-text` |
| Active (route `/s/<id>` exactly) | bg `--lr-selected`, colour `--lr-text`, weight 600, icon `--lr-accent-text`; stays `--lr-selected` on hover |

### 5.4 Channel list container (`ChannelSidebar.tsx:372-607`, `index.css:776-787`)

- Starts at y 98 (1280×800). Padding 0 8px 12px → rows span x 72..279 (207 wide).
- Virtualised flat list; each row's SLOT height (`ChannelSidebar.tsx:153-159`):

| Row kind | Slot | Visible box |
|---|---|---|
| section heading ("Angeheftet", "Sprachkanäle") | 34 | 34 |
| end of the pinned channels, where no heading follows (GEL-182) | 13 | a hairline, inset 8 |
| category | 34 | 34 |
| channel (text or voice) | 36 | 34 (top-aligned, so 2px gap below each channel) |
| voice participant | 28 | 28 |
| busy voice channel's avatars (GEL-165) | 28 | 28 |
| voice channel's status (GEL-162) | 22 | text only |
| empty category ("Leer") | 28 | text only |

- Order (`servers/rows.ts:53-79`): uncategorised text channels; if any uncategorised
  voice channels: section row "Sprachkanäle" then those voice channels; then each
  category followed by its channels (or a "Leer" row). Each voice channel is directly
  followed by its participants sorted by name (`localeCompare` "de")
  (`ChannelSidebar.tsx:109-141`).
- What each member arranges for themselves (v0.31, GEL-182; `servers/listOptions.ts`,
  `servers/rows.ts` `personalRows`, native `shell/personal_list.rs`), per account and server
  on the device: web `gelabber.channel-list-options`, native `channel-list-options.json`. The
  server learns nothing of it.
  - "Stumme Kanäle ausblenden" (server menu): leaves out the channels muted themselves or
    through their category (not while they have a level of their own); a muted server does not
    count. One stays while it has a mention, is open, holds the own call or has people in it.
    A category stays without its channels, the heading "Sprachkanäle" goes with its last one.
    With nothing left the list reads "Alle Kanäle sind stumm und ausgeblendet. Im Servermenü
    blendest du sie wieder ein."
  - "Kanal anheften" / "Lösen" (channel menu): pinned channels stand under "Angeheftet" at the
    top instead of in their place, with their people and marks, whether or not their category
    is folded. One the user does not see is left out and keeps its place among the pins.
  - "Teilnehmer nur als Avatare" (server menu): ui-voice, "Busy channels".
  - Alt+↑/↓ and the jumps to unread channels follow the list as it is drawn.
- Moving (v0.31, GEL-174; `useChannelMoves.ts`, `channelDrop.ts`, `servers/channelMoves.ts`,
  native `shell/channel_moves.rs`, `client/src/list_moves.rs`): who holds `manage_channels`
  sets the order for everyone; on a v0.30 server nobody does (remove in v0.32). A channel or
  category row is dragged with the mouse: it stays in its row at opacity 0.4, a copy follows
  the pointer, and a 3px line in `--lr-accent` marks where it would go, none beside its own
  place. A category goes with its channels, between two others. A folded category opens after
  0.5s under a held channel and folds again if the channel goes elsewhere. Esc puts the row
  back; held at the edge, the list scrolls. A finger never drags.
  Strg/⌘+Umschalt+↑/↓ in a row and "Nach oben" / "Nach unten" in its menu (after "Kanal
  duplizieren" / "Kategorie bearbeiten", greyed out at the ends) move it one step, a channel
  also on into the next category or out of all of them. Channels without a category stay in
  two groups, text and voice. After each move a live region says "Position 2 von 5 in
  Textkanäle", "Position 1 von 2 ohne Kategorie" or, for a category, "Position 2 von 3"; for
  a channel that goes into a limited category it adds "Wer den Kanal sieht, ändert sich
  nicht." A failed move goes back with the toast "Nicht verschoben."
  Pinned channels (GEL-182) move the same ways, for the user alone and only among themselves:
  "Position 1 von 2 in Angeheftet". The others go past the pinned and hidden channels beside
  them in one step.
- Empty server: `<p>` "Noch keine Kanäle." (`ChannelSidebar.tsx:464-466`), style
  `.sidebar-empty`: padding 24px 22px, 14px, line-height 1.6, `--lr-muted`.
  A member without `manage_channels` reads "Für dich gibt es hier noch keine
  Kanäle." instead (GEL-261), and one who sees no channel because none of
  their roles, "Alle Mitglieder" included, holds `view_channels` (GEL-103; not
  the owner or an administrator) reads "Keine deiner Rollen
  erlaubt dir, Kanäle zu sehen. Frag jemanden, der den Server verwaltet." in
  the same style, without the "Kanal erstellen" button even where they manage
  channels (desktop `Server::views_channels`).

### 5.5 Category row and section heading (`ChannelSidebar.tsx:779-865`, `index.css:788-817`)

| Property | Category | Section "Sprachkanäle" |
|---|---|---|
| Box | 34 tall, flex, items at bottom (flex-end), space-between, gap 5, padding-right 3px | 34 tall, flex-end, padding 0 3px 7px 8px |
| Text | `--lr-type-caps` 600 11px/1.3, letter-spacing .06em, UPPERCASE, `--lr-muted` (`--lr-text` under the pointer), ellipsis; from row left + 24, after the chevron | same, from row left + 8, no hover |
| Fold (GEL-171) | the whole row is a button with `aria-expanded` (click, Enter, Space): `ChevronIcon` 12 at row left + 8, turned −90° while folded (150ms), gap 4, the name, gap 4, `BellOffIcon` 14 while the category is muted or at "Nichts". Folded it keeps the channels with a badge, the open one, the own call's and voice channels with people. Kept per account and server on the device: web `gelabber.collapsed-categories`, native `collapsed-categories.json` | none |
| Text box bottom | row top + 27 (glyph line box 14.3 tall: 12.7..27) | row top + 27 |
| Hover actions (`PlusIcon` only with `manage_channels`; `MoreIcon` for everyone, on a v0.30 server only with it) | right side, opacity 0 → 1 on row hover/focus-within or while its menu is open (Tailwind `transition`: 150ms cubic-bezier(0.4,0,0.2,1)): two 26×26 `.shell-icon-button.sidebar-action-small` (radius 7, `--lr-muted`, hover bg `--lr-hover` + `--lr-text`, no gap): `PlusIcon` 14 "Kanal in „<Kategorie>“ erstellen", `MoreIcon` 14 "Aktionen für Kategorie „<Kategorie>“" (opens the row menu). They stay IN FLOW: the invisible block (26px an action) always takes room, so the category name ellipsises before it; button y = row top + 7 .. + 33, level with the name | none |
| Empty category row | "Leer": padding 0 8px, 12px, `--lr-muted` (`index.css:915-919`) | – |

### 5.6 Channel row (`ChannelSidebar.tsx:867-1010`, `index.css:818-936`, `chat.css:2105-2112`)

Structure: `div.channel-row` (34 tall, flex, items centred, gap 2, padding-right 3,
radius 7) › `a.channel-row-link` (flex 1, padding 0 10px, gap 10px, full height) ›
[icon][name][draft?][seats?][count?][LIVE?].

| Element | Spec |
|---|---|
| Icon | `HashIcon` (text) / `SpeakerIcon` (voice), drawn at 17×17 (CSS overrides the `size={25}` attribute); stroke 2 in a 24 viewBox → scaled; colour = row colour |
| Name | 14px weight 400, line box 21, flex 1, single line ellipsis |
| Rest colours | text `--lr-muted`, no bg |
| Hover | bg `--lr-hover`, text `--lr-text` |
| Active (open channel) | bg `--lr-selected`, text `--lr-text`, icon `--lr-accent-text`; stays selected on hover (rule order) |
| In voice (`is-in-voice`, your call's channel) | text `--lr-text`, icon `--lr-online-text`; native title `"<name> · verbunden"` |
| Unread text channel (`is-unread`) | name `--lr-text` + weight 600; plus an edge bar: x = row.left − 8 (= sidebar x 0), width 3, height 16, vertically centred, radius `0 3px 3px 0`, `--lr-accent` |
| Muted text channel | name `opacity .5`; `BellOffIcon` 14px `--lr-muted` at the end of the row, before any badge, tooltip "Stumm bis <Zeit>" / "Stumm, bis du es aufhebst" (GEL-195; also the row's description, no Tab stop). Own level "Nichts", not muted: the same bell, tooltip "Benachrichtigungen: Nichts". Voice channels show none |
| Pending (optimistic) | whole row `opacity .5`, not clickable |
| Draft mark (text, not active) | `PencilIcon` 13px `--lr-muted`, title "Entwurf" |
| Content warning (v0.32, GEL-264) | a neutral badge "SPOILER" or "18+" at the end of the row, for text and voice channels, confirmed or not. Always drawn; takes the room of one mark |
| Seats (voice channel with a `user_limit`, v0.25, GEL-158) | `"3/5"`, 12px `--lr-muted`, tabular digits; at the limit a `LockIcon` 12px before it, gap 4, and the row's title "Voll" (after "<name> · verbunden" where that shows). Read out as "3 von 5 Plätzen belegt", "Voll, 5 von 5 Plätzen belegt". Always drawn; takes the room of one mark, after the LIVE chip and before the draft. The lock of a channel limited to roles is not drawn beside it while the channel is full |
| Call duration (occupied voice channel, v0.25, GEL-162) | on hover only, in the row's title after the parts above: "Anrufdauer 12:34", "Anrufdauer 1:02:10"; counts while it shows. Nothing when the server does not know the start |
| Marks after the name | two at most, in this order: the mention count (`@`), the LIVE chip, the draft mark, the lock of a channel limited to roles; the others are not drawn but still read out (`channelRowMarks.ts` `trailingMarks`, native `channel_sidebar.rs` `trailing_marks`; GEL-512) |
| Mention/DM count | the pill of 4.6 without ring/offset: `margin-left:auto` at the right end of the link (right edge = row right − 13px) |
| LIVE chip (voice channel with someone live) | `margin-left:auto`; padding 1px 5px; radius `--lr-radius-small` 5px; bg `--lr-live`; text `--lr-on-live` `700 10px`, letter-spacing .4px, UPPERCASE "LIVE"; line box 15 → chip 17 tall; title = `liveSentence(...)` |
| Hover actions | absolute (`@media (hover:hover)`), right 3px, vertically centred, padding-left 6, radius 7, `background: inherit` = row's current bg (covers the name/count end); y = row top + 4 .. + 30; shown on hover, focus-within or while the row's menu is open, otherwise `visibility: hidden` (out of the accessibility tree and Tab order; native: not drawn). On a voice channel the user may join (`join_voice`) and is not in already, first: `PhoneIcon` 14 "<name> beitreten" (joins, or moves the call there, and opens the page; focus goes to the row's link). With `manage_channels`: `PencilIcon` 14 "#<name> bearbeiten" (voice: "<name> bearbeiten"); for managers, for every text channel, for a voice channel whose chat the server has (GEL-211) and for one with the join: `MoreIcon` 14 "Aktionen für #<name>" (opens the row menu). Deleting is in the menu only. The row's roving Tab stop returns to the link when focus leaves the row |
| Double click (voice channel with the join) | joins, or moves the call there; the first click has opened the page as every click does, the second one opens nothing again. A single click only opens the page. With a modifier key the clicks stay the browser's (web) |
| Right-click | row menu (`RowMenu.tsx`, `rowMenuEntries.ts`; native `screens/shell/row_menu.rs`), also Umschalt+F10 / context-menu key anywhere in the row (link or its buttons), a long press, or the "…" button; a right press outside closes it. Items `.shell-menu-item` (min-height 36, padding 0 10, gap 10, radius 5, `--lr-type-ui`, icon 18 `--lr-muted`, hover `--lr-hover`), list gap 2. Text channel: `CheckCheckIcon` "Als gelesen markieren" (disabled, `--lr-subtle` without hover, while nothing is unread); `BellOffIcon` "Stummschalten" ▸ (submenu: "15 Minuten", "1 Stunde", "8 Stunden", "24 Stunden", "Bis ich es wieder einschalte") or, while muted, `BellOffIcon` "Stummschaltung aufheben" with the end as a muted second line (its description, not its name); `BellIcon` "Benachrichtigen bei" ▸ with the level in force as a muted second line ("Alle Nachrichten", "Wie der Server (<level>)", or a server's "Server-Standard: <level>"; its description), (radio entries with a `CheckIcon` in `--lr-accent-text` on the set one: "Wie der Server (<level>)", "Alle Nachrichten", "Nur @Erwähnungen", "Nichts"; a server's menu starts with "Server-Standard: <level>" instead, GEL-203); `GearIcon` "Benachrichtigungseinstellungen…" (the dialog). Managers then get a separator, `PencilIcon` "Kanal bearbeiten", `CopyIcon` "Kanal duplizieren" (GEL-178, the create dialog with the channel's values, ui-auth-settings-dialogs §5.5), separator, danger `TrashIcon` "Kanal löschen". Before those, after "Link kopieren", everyone has `PinIcon` "Kanal anheften" or "Lösen" (GEL-182), and on a pinned channel "Nach oben" / "Nach unten", which managers then do not get a second time. Voice channel: first `PhoneIcon` "Beitreten" where the row has the join (as its button: joins and opens the page), a separator if more follows, then, where the server has voice chats (GEL-211; a v0.15 server has none), "Als gelesen markieren" and one `BellIcon` "Chat-Benachrichtigungen" ▸ holding the chat's levels, a separator, "Chat stummschalten" (until lifted) or "Chat-Stummschaltung aufheben", a separator and "Benachrichtigungseinstellungen…" (GEL-512; ui-voice), then the managers' entries. Category (GEL-171): the entries of a text channel (its mute hint "Stumm über <server>"; a channel in a muted category offers "Stummschaltung der Kategorie aufheben" and follows "Wie die Kategorie (<level>)"), then for managers, after a separator, `PlusIcon` "Kanal hier erstellen", `PencilIcon` "Kategorie bearbeiten", separator, `TrashIcon` "Kategorie löschen". A submenu opens beside the menu (right, else left; first entry level with its opener; gap 4) on hover, click, Enter or →; ← and Esc close it first. Menu label (a11y): `#name` / `name` / `Kategorie <name>`. Home tile: only "Alle Direktnachrichten als gelesen markieren" |
| Popover box (`ui/ui.css:635-660`, `ui/popoverPosition.ts:9-10`) | `.ui-popover`: fixed, z 60, min-width 180, max-width min(360, 100vw−16), padding 8, border 1px `--lr-border`, radius `--lr-radius-lg` 10, bg `--lr-elevated`, shadow `--lr-shadow-1`. Default placement `bottom-start`: top = anchor bottom + 6 (GAP), left = anchor left; flips above (anchor top − 6 − height) when it does not fit; kept 8px (MARGIN) inside the viewport. Anchor = the row link (channel) or the category row. Opens opacity 0→1 + scale .96→1 from the anchor side (180ms ease-enter), closes 130ms ease-exit |

### 5.7 Voice occupants (`ChannelSidebar.tsx:716-777`, `index.css:2124-2171`)

| Element | Spec |
|---|---|
| Row | 28 tall, full row width (207), flex, centred, gap 8, padding 0 8px 0 36px, radius 7, 13px weight 400, `--lr-muted`; hover bg `--lr-hover`; title "Dein Profil" (self) / "Profil und Lautstärke" |
| Avatar | 20×20 circle, initials 600 9px (5.x), on `personTint` tile; image cover |
| Name | flex 1, ellipsis; speaking → `--lr-text` |
| Speaking avatar | ring `0 0 0 2px --lr-online` + glow (`0 0 0 4px speaking@30%`, `0 0 8px 4px speaking@45%`) pulsing opacity .45↔1 over 1.2s ease-in-out (`index.css:1258-1288`). Only when not muted/deafened |
| Live | `LiveIcon` 13px, `--lr-live-text`, title "Live" |
| Live preview card (GEL-222, ui-voice.md §9) | where that Live has a preview picture: a pointer resting on the `LiveIcon`, or keyboard focus on the row, shows it in a tooltip's place (above, below where there is no room) and instead of it: 320×180, the whole picture on black, radius sm, padding 4, bg elevated, border 1. Touch: it stands above the entries of the row's menu (long press). Without a picture the title shows as before |
| Locally muted (not self) | `SpeakerOffIcon` 16px, `--lr-muted`, title "Lokal stummgeschaltet" (`UserVolumeControl.tsx:98-105`, `index.css:2213-2217`) |
| Muted / deafened | `MicOffIcon` 13px or `HeadsetOffIcon` 13px (deafened wins), `--lr-danger`, title "stumm" / "taub" |
| Unknown member name | "Jemand" |

### 5.8 Worked example (1280×800, server with 2 text, 1 loose voice room with 2 people, category "Spiele" with 2 channels)

| Row | Slot y | Visible y |
|---|---|---|
| # allgemein | 98–134 | 98–132 |
| # memes | 134–170 | 134–168 |
| SPRACHKANÄLE | 170–204 | text 182.7–197 |
| Lounge (voice) | 204–240 | 204–238 |
| participant A | 240–268 | 240–268 |
| participant B | 268–296 | 268–296 |
| SPIELE | 296–330 | text 308.7–323 |
| # minecraft | 330–366 | 330–364 |
| # valorant | 366–402 | 366–400 |

Text in a 34px channel row: line box 21 at y+6.5; glyph box (16.94px) at y+8.53.

### 5.9 Other sidebars sharing the column (same width/bg/border)

- Home (`/`): `.sidebar-brand` "Gelabber" 52 tall incl. bottom border, padding 0 16px,
  16px weight 700, letter-spacing −0.3px; empty hint "Keine Server. Erstelle einen über
  + in der Serverleiste oder öffne einen Einladungslink." (`WorkspaceLayout.tsx:73-90`,
  `index.css:656-661`).
- Loading: brand + 4 bars 22px tall, radius 7, `--lr-surface`, 14px apart, inside
  padding 24px 18px → bars x 82..269 (187 wide), first bar y 76..98 at 1280×800
  (`SidebarPlaceholder.tsx:15-49`, `index.css:964-973`). Each bar has Tailwind
  `animate-pulse`: opacity 1 → 0.5 at 50% → 1, 2s cubic-bezier(0.4,0,0.6,1) infinite
  (off with reduced motion). User panel stays at the bottom. Failure:
  message + button "Erneut versuchen" / "Wird geladen…" (36 tall, padding 0 12,
  border 1px `--lr-border`, radius 5, 600).
- DMs (`components/DmSidebar.tsx`, `index.css:974-1022`): header "Direktnachrichten"
  (600 15px/1.3) with padding 0 8px 0 16px (ellipsis where the column
  is narrow) and, 2px apart, two 32×32 ghost icon buttons (radius 5, `--lr-muted`, hover
  `--lr-hover`): `SearchIcon` 18, title "Springen zu …" (v0.31, GEL-196), opens the
  quick switcher; `PlusIcon` 18, title "Neue Nachricht".
  List padding-top 8; DM row 44 tall in a 48 slot, padding 0 10, gap 10, radius 7,
  14px, `--lr-muted`; 32px avatar with presence dot; hover bg `--lr-hover` + text;
  active `--lr-selected` + text, BUT hover wins over active for DM rows (rule order
  `index.css:1015-1022`). Unread: name 600 `--lr-text` + 3×16 accent edge bar.
  Muted: name opacity .5, plus the crossed bell of a muted text channel (undimmed).

---------------------------------------------------------------------------------

## 6. Main header bar (`components/MessagePane.tsx:394-426`, `pages/ChannelPage.tsx:52-106`, `components/chat.css:4-93, 1931-2058`, `index.css:344-362`)

There is NO channel topic: the `Channel` type has no topic field and no header shows one.

| Element | Spec |
|---|---|
| `header.lr-channel-header` | height 52 incl. 1px bottom border `--lr-border`; flex row, centred, gap 10; padding 0 12px 0 20px; bg `--lr-bg`; colour `--lr-text` |
| Channel icon | `HashIcon` / `SpeakerIcon` 18px, `--lr-muted`; gap 10 to the name |
| Name `h1` | 15px weight 650, letter-spacing −0.1px, line box 22.5, ellipsis |
| Server name line | hidden on desktop (`index.css:350-352`; shown only ≤800px) |
| Live pill (when someone in the server is live) | after the title, `margin-left:auto`; height 30, padding 0 4 0 6, gap 8, radius 15, border 1px (1.3 table), bg (1.3), 12px; contains "LIVE" badge (18 tall, padding 0 6, radius 9, `--lr-live`, `--lr-on-live` 700 10px, letter-spacing .4px) + link `"<names> in <channel> +<more>"` (`--lr-text`, ellipsis, underline on hover) + optional button "Zuschauen" (not in a call: joins and watches) / "Zum Kanal" / "Zum Live" (the own one, GEL-234) (padding 2px 10px, border 1px `--lr-border-strong`, radius 13, `--lr-surface`, `--lr-text`, 650; hover `--lr-hover`) (`voice/LiveHint.tsx:72-90`). Then the search loses its auto margin (`chat.css:2009-2045`) |
| Search field (text channels and DMs) | `margin-left:auto`; 200×30 (260 wide when focused or holding text, width animates 100ms); padding 0 10; gap 8; border 1px `--lr-border`; radius 7; bg `--lr-panel`; text 13px `--lr-muted`; `SearchIcon` 16px; input text `--lr-text`; placeholder "Suchen" in (1.3); hover/with text: icon/text `--lr-text`, border (1.3); focused: border (1.3); title "Wörter, eine Phrase in Anführungszeichen oder Filter wie from: und has:" |
| Shortcut hint | `kbd` "Strg F" (macOS "⌘ F"), right end of the field (margin-left auto), padding 0 5, border 1px `--lr-border`, radius 5, 11px weight 400 `--lr-muted` (stays muted on hover; `chat.css:1931-1939`; hidden ≤800px, `chat.css:1724`), line-height inherited 1.5 → 16.5 line box → kbd box 18.5 tall, centred in the 28px inner height; hidden while the field has text |
| Bell (`NotificationSettingsDialog.tsx:311-329`) | `.lr-header-icon` 32×32, radius 7, `--lr-muted`; `BellIcon` 16 or `BellOffIcon` 16 when muted; title "Benachrichtigungen" / "Stummgeschaltet"; hover bg `--lr-hover` + `--lr-text` |
| Member list toggle (`MemberPanel.tsx:24-40`) | `.lr-header-icon` 32×32, `UsersIcon` 18; while the panel is shown it has class `is-on` = bg `--lr-hover`, colour `--lr-text` permanently; title "Mitgliederliste ausblenden" / "Mitgliederliste einblenden" |
| Voice channel header | title, optional Live pill, spacer (flex 1), member toggle only (no search, no bell) (`ChannelPage.tsx:73-77`) |

Geometry, text channel, no Live pill:

| Item | 1280×800 | 1600×900 |
|---|---|---|
| Icon | x 308..326, y 16.5..34.5 | same |
| Name starts | x 336 | x 336 |
| Search (rest) | x 736..936, y 10.5..40.5 | x 1056..1256 |
| Bell | x 946..978, y 9.5..41.5 | x 1266..1298 |
| Member toggle | x 988..1020, y 9.5..41.5 | x 1308..1340 |

(Focused search grows 60px to the left: x 676..936 at 1280.)

---------------------------------------------------------------------------------

## 7. MemberPanel (`components/MemberPanel.tsx:42-229`, `index.css:1411-1544`, `components/VoiceStateIcons.tsx`)

Shown on channel pages (`ChannelPage.tsx:104`) and forced visible on the server
overview (`pages/CommunityOverview.tsx:105`). On desktop the `dialog.member-panel-drawer`
is a static flex child 248 wide, full height (`index.css:429-432`). Toggled off →
not rendered (`display:none`, `chat.css:2002-2006`); the choice is remembered
(`components/memberPanelState.ts`; voice rooms with video start closed).

| Element | Spec |
|---|---|
| `aside.member-panel` | flex column, 1px left border `--lr-border`, bg `--lr-panel` |
| Heading | 52 incl. 1px bottom border; padding 0 16; flex, centred, space-between, gap 8; left `h2` "Mitglieder" 15px weight 650, letter-spacing −0.2px, `--lr-text`; right `p` member count, 12px `--lr-muted` |
| List | scrolls; padding 14px 10px 16px → rows x 1043..1270 at 1280 (227 wide) |
| Group | margin 8px top (first) / 18px bottom; adjacent groups 18px apart (margins collapse) |
| Group heading | flex, gap 7, margin 0 6px 6px; 11px weight 650, UPPERCASE, letter-spacing .6px, `--lr-muted`, line box 16.5; text `"<Label> — <n>"` (em dash), labels "Online", "Abwesend", "Offline" in that order, empty groups omitted, members sorted by name with `localeCompare(…, "de")` (`ws/live.ts:159-177`); a member with no presence entry for this server counts as Offline (`presenceOf` default `"x"`, `ws/live.ts:71-77`) |
| Row | margin-bottom 2; button full width, min-height 42, padding 4px 6px, gap 10, radius 7, flex centred; hover bg `--lr-hover`; title "Profil von <Name>" |
| Avatar | 32×32 circle, initials 600 13px, presence dot (8.1) |
| Name line | 14px weight 600 `--lr-text`, ellipsis; own row appends `" · Du"` as 11px weight 400 `--lr-muted` |
| Status text (optional) | margin-top 2, 12px `--lr-muted`, line box 18, ellipsis |
| Voice line (optional) | margin-top 3, 11px weight 400, line-height 1.4 (15.4), `--lr-muted`, WRAPS (`overflow-wrap:anywhere`, no ellipsis, `index.css:1524-1531`): voice channel name (fallback "Im Sprachkanal"), or `"Live in <channel>"` / "Live" |
| Right column | 22 wide, flex column centred, gap 5, `--lr-muted`: `VoiceStateIcons` (a 32px-wide box overflowing the 22px column, right-aligned, two 14×14 slots 2px apart: slot 1 `MicOffIcon` 14 if muted/deafened else `SpeakerIcon` 14 if in voice; slot 2 `HeadsetOffIcon` 14 if deafened; title "In <ch>" / "Stumm in <ch>" / "Taub in <ch>"), then `LiveIcon` 20 if live |
| Offline row | avatar opacity .55, name `--lr-muted` |
| Limited channel (GEL-99) | on the page of a limited channel (text, or voice where the list shows) only the members who see it (`seesChannel`: owner, administrators, holders of one of its roles, its single members; desktop `access::sees`), and the heading's count counts them. On any channel's page a member without `view_channels` (GEL-103, from v0.19) sees no channel and is left out, an open channel's list included. Above the groups, 14 under the list's top, a header `LockIcon` 14 `--lr-muted` + 6 + "Zugriff: {summary}" (12px `--lr-muted`, wraps), the summary as the channel dialog's "Zugriff" reads it (role names by position, then single members; "Nur Inhaber" with neither); 14 below it. An open channel and the overview keep the full list without the header |

Row heights: name only → 42; with status → 49 (4+21+2+18+4); with voice line →
47.4 (4+21+3+15.4+4); with status AND voice line → 67.4. Row pitch adds 2px.
At 1280×800: group 1 heading text y 74..90.5; first row y 96.5.

---------------------------------------------------------------------------------

## 8. Avatars and presence

### 8.1 Avatar (`components/Avatar.tsx:21-55`, `components/PresenceAvatar.tsx`, `index.css:1234-1332`)

| Size class | Diameter | Initials font | Used in |
|---|---|---|---|
| sm (default) | 32 | 600 12px | DM rows |
| member override | 32 | 600 13px | member list (`index.css:1489-1492`) |
| md | 36 | 600 14px | user panel, status popover |
| participant override | 20 | 600 9px | sidebar voice occupants |
| lg / hero, room | 64 / 112 | 20px / 32px | elsewhere |

Initials colour `--lr-text` on `personTint(name)`; image (no-referrer) covers the circle;
broken image falls back to initials.

Presence dot (`index.css:1313-1332`): absolute at the avatar's bottom-right corner
(right 0, bottom 0), size max(23% of avatar, 10px) → 10×10 for 20–43px avatars,
circle, 2px border in `--lr-bg` (#17191a / #f8f5f0, even on panel backgrounds), so the
fill is a 6px disc. Fill: online `o` `--lr-online`, away `i` `--lr-warning`, offline `x`
`--lr-muted`. Title/label "Online" / "Abwesend" / "Offline".

### 8.2 Avatar decorations (`components/AvatarFrame.tsx`, `index.css:1335-1409`)

Colour `--deco-color` = person's accent (else `--lr-accent`).
ring: `0 0 0 2px --lr-bg, 0 0 0 4px deco`; glow: `0 0 0 2px deco, 0 0 10px 3px deco@55%`;
rainbow: conic ring 3px outside (#ff5f6d, #ffc371, #f9f871, #5ee7a1, #4fb3ff, #a07cff,
#ff5f6d) with a 1.5px `--lr-bg` gap; stars: `0 0 0 2px bg, 0 0 0 3.5px deco` plus two
"✦" glyphs (top −14%/right −10%, size max(10, .36·d); bottom −6%/left −12%, size
max(8, .24·d)).

Avatars under 32px show every one of them as a plain ring `0 0 0 1.5px deco` (GEL-335).
An unknown name draws none. Places: member list, user panel, account popover, profile
card, message rows, DM list, friend list, voice participants, and the people under a
voice channel (20px, so plain). The presence dot is drawn on top. In a call the frame is
hidden while its person speaks. Message authors take theirs from the member list or the
DM's people; who left has none. Stacked group avatars and the server rail show none.

---------------------------------------------------------------------------------

## 9. UserPanel (bottom-left) (`components/UserPanel.tsx`, `components/accountKeys.ts`, `index.css` `.user-panel`, `.user-account`)

There are NO microphone / headphone buttons in the user panel. Mute, deafen, camera,
share, Live and leave live in the call bar (section 10). The panel holds: profile
button (it opens the account popover), the saved messages and the settings gear. Since #570 there is no
user-menu chevron: its entries are in the account popover.

The gear and Strg+, (v0.31, GEL-210; `pages/lastSettingsArea.ts`, native `settings::entry`) lead to
"Audio" during a call, else to the area this account opened last on this device, the first time to
"Darstellung".

| Element | Spec |
|---|---|
| `.user-dock` | `margin-top:auto` (bottom of the sidebar column) |
| `footer.user-panel` | min-height 56 incl. 1px top border `--lr-border`; flex, centred, gap 4; padding 0 8px; bg `--lr-panel` |
| Profile button | flex 1, min-width 0; flex centred, gap 9; padding 2px 4px 2px 2px; radius 7; hover or popover open → bg `--lr-hover`; `aria-haspopup="dialog"` |
| Avatar | 36px with presence dot (own presence for the viewed server, fallback online) and decoration; while a feedback reply is unread, the 8px accent `.unread-dot` at its top right (top and right −1px) with a 2px ring in the panel colour (`--lr-hover` while hovered or open) |
| Name | 14px weight 600 `--lr-text`, line box 21, ellipsis |
| Subtitle | margin-top 2; 11px `--lr-muted`, line box 16.5, ellipsis; text = "Online" / "Abwesend" / "Offline", plus `" · <status text>"` when set (`components/userPresence.ts:26-33`); while a reply is unread the button's name ends with ", neue Antwort auf dein Feedback" (sr-only) |
| Saved (v0.24, GEL-120) | `.shell-icon-button` 30×36 left of the gear, once the account's bookmarks are read; `BookmarkIcon` 21px; title "Gespeichert"; opens the list (ui-chat §24.4). While a reminder is due: the 8px accent `.unread-dot`, 5 from the top and 2 from the right, with a 2px ring in the panel colour, and the name "Gespeichert, {n} Erinnerung(en) fällig". Folded it stands above the gear |
| Settings | link styled `.shell-icon-button` 30×36 (height `--lr-control-md`), radius 7, `--lr-muted`, hover bg `--lr-hover` + `--lr-text`; `GearIcon` 21px; title "Einstellungen"; opens settings area "darstellung", in a call too |

Geometry at 1280×800: panel x 64..287, y 744..800 (content 745..800, 55 tall).
Profile button x 72..211, the saved messages x 215..245. Its height is set by the TEXT, not the avatar:
name line box 21 (14px × 1.5) + 2 margin + subtitle line box 16.5 (11px × 1.5) = 39.5,
+ 2+2 padding = 43.5 → button y 750.75..794.25 (centred in 745..800). Avatar 36 is
centred in it: x 74..110, y 754.5..790.5. Gear x 249..279, y 754.5..790.5. (At
1600×900 add 100 to every y.)

Account popover (click on the profile button, `ui.css` `.ui-popover`, `index.css`
`.user-account-popover`): 320 wide, placed above-start of the button; popover box
padding 8, border 1px `--lr-border`, radius 10, bg `--lr-elevated`, shadow
`--lr-shadow-1`; label "Benutzerkonto". On a phone it is the bottom sheet. Content: a
column with gap 4 of the status card, then the menu.

Status card: flex column gap 12, padding 4. Row 1: avatar 36 + name
(`--lr-type-title-sm`, ellipsis) + presence label (`--lr-type-meta`, muted). Form:
label "Statustext", text input + small button "Speichern" ("Speichert…" while saving);
messages "Gespeichert." / "Nicht gespeichert – erneut versuchen". Focus starts in the
text input.

Menu (`role="menu"`, label "Benutzermenü", `.user-account-menu`): flex column gap 2;
`hr.shell-menu-separator` (margin 4px 6px, 1px top border `--lr-border`), then the
entries (`.shell-menu-item`, `role="menuitem"`: min-height 36, padding 0 10, radius
5, `--lr-type-ui` `--lr-text`, hover `--lr-hover`, no icons) in order: "Profil
bearbeiten", "Feedback geben" (only while `GET /api/feedback/status` says `enabled`;
opens the feedback dialog, ui-auth-settings-dialogs §6.9; while a reply is unread
it ends with the `.unread-dot` and its name with ", neue Antwort auf dein Feedback"),
"Tastenkürzel" (opens the shortcut sheet, ui-auth-settings-dialogs §4.4; on the web not
on touch-only devices), "Hilfe" (the instance's help pages in the browser; in the desktop
app only where `/public-pages.json` names them), "Betrieb" (operators), "Instanz wechseln …" (desktop app only, title
"Strg+Umschalt+S"), then another separator and "Abmelden" in `--lr-danger`.
It asks "Von Gelabber abmelden?" (GEL-277): the message says what would be lost (a
call, messages not sent yet, an open edit; on the web also a composer's text, which the
desktop app keeps for the next sign-in); with nothing to lose there is the checkbox "Auf
diesem Gerät nicht mehr fragen" instead, which skips only that question from then on.
No "Einstellungen": the gear is beside the avatar. Keys: ↓ in the status field goes to
the first entry; ↑/↓ move round the entries, Home/End jump, ↑ on the first entry goes
back to the field; Esc closes and focuses the profile button.

---------------------------------------------------------------------------------

## 10. How the user panel joins the call bar (`voice/room.css:933-996, 1161-1251`, `index.css:151-153, 1078-1084`)

- Both are exactly `--lr-dock-height` 56px tall with a 1px `--lr-border` top line and
  `--lr-panel` fill, aligned to the window bottom, so they read as one strip from x=64
  to the right edge. The rail (x 0..63, `--lr-rail`) is not part of the strip.
- Call bar at ≥801px: fixed, left 288, right 0, bottom 0, min-height 56, padding
  8px 16px 8px 16px, z 40, flex column (one row normally), 12px base font. Rows centre
  vertically (auto margins).
- Row layout (`.voice-session-call`, gap 6): status block (`flex: 0 1 340px`: quality
  bars 36×36 or `SignalIcon`/`WarningIcon` 16; two 12px lines: state weight 600 in
  `--lr-online-text` when connected, warning-mix when reconnecting, `--lr-danger` when
  failed; second line destination `--lr-muted`) → people in the call (centred, auto
  margins) → controls (`margin-left:auto`, gap 4) → "Verlassen" button.
- Controls: 36 tall, min-width 36, padding 0 8, radius 7, transparent, `--lr-muted`;
  hover `--lr-hover` + `--lr-text`; on (camera/share) `--lr-selected` + `--lr-accent-text`;
  off (mic/headset closed) `--lr-danger` text on `danger-bg@16%`; Live `--lr-live`
  + `--lr-on-live`; leave: margin-left 4, padding 0 12, `--lr-danger-bg` + #fff, hover darker
  (1.3), label "Verlassen" (`--lr-type-ui`).
- Joining slides the bar up from below (translateY 100% → 0, 240ms ease-enter);
  leaving slides down (170ms ease-exit).
- While the bar shows, the main column and member panel stop at its top line (section 3).
- The full call bar is specified in the voice/call-bar spec; only the join geometry is
  defined here.

---------------------------------------------------------------------------------

## 11. Icons used by the shell (`components/Icons.tsx`)

All icons: `viewBox 0 0 24 24`, `fill none`, `stroke currentColor`, stroke-width 2
(in viewBox units, so it scales: 2/24 of the drawn size), round caps and joins
(`Icons.tsx:5-19`). Default size 16. Draw by scaling the path; egui: tessellate the
SVG path (e.g. with `lyon` or by rasterising via `resvg` at the target size).

| Icon | Line | Path data | Shell uses (size) |
|---|---|---|---|
| HashIcon | 21 | `M4 9h16M4 15h16M10 3 8 21M16 3l-2 18` | channel row (17), header (18) |
| SpeakerIcon | 29 | `M11 5 6 9H3v6h3l5 4V5Z` + `M15.5 8.5a5 5 0 0 1 0 7M18.5 5.5a9 9 0 0 1 0 13` | voice row (17), header (18), member voice slot (14) |
| PlusIcon | 38 | `M12 5v14M5 12h14` | add server (20), menu (16), category action (14), DM new (18) |
| GearIcon | 46 | circle cx12 cy12 r3 + long path (see file) | user panel (21), menu (16) |
| PencilIcon | 55 | `M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z` | draft (13), row actions (14), row menu (18) |
| PhoneIcon | 298 | `HangUpIcon`'s path with `transform="translate(0 -2) rotate(-135 12 14)"`: the receiver picked up | voice row join (14), row menu "Beitreten" (18) |
| TrashIcon | 72 | `M3 6h18M8 6V4h8v2M19 6l-1 14H6L5 6M10 11v6M14 11v6` | row actions (14), row menu (18) |
| LinkIcon | 80 | `M10 13a5 5 0 0 0 7 0l3-3a5 5 0 0 0-7-7l-1 1` + `M14 11a5 5 0 0 0-7 0l-3 3a5 5 0 0 0 7 7l1-1` | invite button (16), menu (16) |
| ChatIcon | 89 | `M21 15a4 4 0 0 1-4 4H8l-5 3V7a4 4 0 0 1 4-4h10a4 4 0 0 1 4 4z` | home/DM (27), Übersicht (20) |
| ChatLinesIcon | 99 | `ChatIcon`'s path + `M8 9h8M8 13h5` | a voice channel's chat: its button and title (18) |
| MicOffIcon | 117 | `M9 9v0a3 3 0 0 0 3 3m3-3V6a3 3 0 0 0-4.4-2.6` + `M19 10v1a7 7 0 0 1-9.9 6.4M5 10v1a7 7 0 0 0 4 6.3M12 18v3M4 4l16 16` | participant (13), member (14) |
| HeadsetOffIcon | 136 | `M4 14v-2a8 8 0 0 1 12.5-6.6M20 11v3` + `M4 14a2 2 0 0 0-2 2v1a2 2 0 0 0 2 2h1v-5H4Z` + `M20 14h-1v2.5M4 4l16 16` | participant (13), member (14) |
| LiveIcon | 166 | filled circle cx12 cy12 r3 (no stroke) + `M5 12a7 7 0 0 1 2-4.9M19 12a7 7 0 0 0-2-4.9M8.5 7.5a9 9 0 0 1 7 0M8.5 16.5a9 9 0 0 0 7 0` | participant (13), member (20) |
| ChevronIcon | 193 | `m6 9 6 6 6-6` | server menu (16), user menu (18, rotated 180°) |
| SearchIcon | 255 | circle cx11 cy11 r7 + `m20 20-4-4` | header search (16) |
| SpeakerOffIcon | 326 | `M11 5 6 9H3v6h3l5 4V5Z` + `m22 9-6 6M16 9l6 6` | locally muted (16) |
| UsersIcon | 335 | circle cx9 cy7.5 r3.5 + `M2.5 20a6.5 6.5 0 0 1 13 0M16 4.5a3.5 3.5 0 0 1 0 6.5M18 14a6 6 0 0 1 3.5 6` | member toggle (18), menu (16) |
| BellIcon | 436 | `M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9` + `M10.3 21a1.94 1.94 0 0 0 3.4 0` | header bell (16), menu (16) |
| BellOffIcon | 445 | `M8.7 3A6 6 0 0 1 18 8a21.3 21.3 0 0 0 .6 5M17 17H3s3-2 3-9a4.67 4.67 0 0 1 .3-1.7` + `M10.3 21a1.94 1.94 0 0 0 3.4 0M2 2l20 20` | muted server (15), header (16), menu (16) |
| CheckCheckIcon | 498 | `M18 6 7 17l-5-5M22 10l-7.5 7.5L13 16` | row menu "Als gelesen markieren" (18) |
| MoreIcon | 462 | circles r1 at (5,12),(12,12),(19,12) | touch only |
| CloseIcon / MenuIcon | 281 / 454 | – | phone drawer only |

GearIcon path (`Icons.tsx:50`): `M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1Z`.

The file has 61 icons (`Icons.tsx:21-580`); the rest belong to other areas.

---------------------------------------------------------------------------------

## 12. German strings in the shell (verbatim)

| Where | String |
|---|---|
| Skip link (`AppShell.tsx:77`) | Zum Inhalt springen |
| Rail | Server (nav label), Direktnachrichten, Server hinzufügen, Entdecken (v0.10, §4.10) |
| Rail tooltip | `<n> Erwähnung`, `<n> Erwähnungen`, Mehr als 99 Erwähnungen, Ungelesene Nachrichten, Stummgeschaltet, `<Kanal>: <Namen>`, `<Namen> +<n>`, 1 Person, `<n> Personen`, `<Name> ist live in <Kanal>, mit <Namen>`, `+<n> weiterer Sprachkanal` / `weitere Sprachkanäle`, → Übersicht, `→ #<Kanal>`, `→ Sprachkanal <Kanal>`, → Zuletzt geöffneter Kanal (description: Öffnet die Übersicht, `Öffnet #<Kanal>`, `Öffnet den Sprachkanal <Kanal>`, Öffnet den zuletzt geöffneten Kanal) |
| Rail marker and bands (a11y) | Im Sprachkanal, Du bist hier im Sprachkanal, Live im Sprachkanal, `<n> Erwähnung(en) weiter oben / unten`, Mehr als 99 Erwähnungen weiter oben / unten, Live weiter oben / unten |
| Unread a11y | `<n> Benachrichtigungen`, Mehr als 99 Benachrichtigungen, Ungelesene Nachrichten |
| Sidebar header | `Menü für <Server>`, Stummgeschaltet, (stummgeschaltet), Einladen |
| Server menu | Einladen, Benachrichtigungseinstellungen…, Stumme Kanäle ausblenden, Teilnehmer nur als Avatare, Kanal erstellen, Kategorie erstellen, Servereinstellungen, Mitglieder, `Beitrittsanfragen (<n>)` |
| Sidebar | Kanäle, Übersicht, Angeheftet, Sprachkanäle, Leer, Alle Kanäle sind stumm und ausgeblendet. Im Servermenü blendest du sie wieder ein., Noch keine Kanäle., Für dich gibt es hier noch keine Kanäle., Keine deiner Rollen erlaubt dir, Kanäle zu sehen. Frag jemanden, der den Server verwaltet., Entwurf, Live, Jemand, Dein Profil, Profil und Lautstärke, Lokal stummgeschaltet, stumm, taub, `<name> · verbunden` |
| Row actions | Kanal in „<Kategorie>“ erstellen, Aktionen für Kategorie „<Kategorie>“, #<name> bearbeiten, <name> beitreten, Aktionen für #<name>, Aktionen für <Person>; menu: Beitreten, Als gelesen markieren, Stummschalten, Stummschaltung aufheben, Benachrichtigen bei, Benachrichtigungseinstellungen…, Kanal anheften, Lösen, Kanal bearbeiten, Kanal duplizieren, Nach oben, Nach unten, Kanal löschen, Kanal hier erstellen, Kategorie bearbeiten, Kategorie löschen, Alle Direktnachrichten als gelesen markieren |
| Delete confirms | `Kanal „<name>“ löschen?` / Alle Nachrichten darin werden gelöscht. / Kanal löschen; `Kategorie „<name>“ löschen?` / Die Kanäle darin bleiben erhalten. / Kategorie löschen |
| Home sidebar | Gelabber; Keine Server. Erstelle einen über + in der Serverleiste oder öffne einen Einladungslink. |
| Placeholder | Navigation wird geladen, Erneut versuchen, Wird geladen…, Die Kanäle konnten nicht geladen werden., Die Direktnachrichten konnten nicht geladen werden. |
| DM sidebar | Direktnachrichten, Springen zu …, Neue Nachricht, Noch keine Direktnachrichten., Unterhaltungen |
| Header | Suchen, In dieser Unterhaltung suchen, Auf diesem Server suchen, In allen Direktnachrichten suchen, Wörter oder eine Phrase in Anführungszeichen, Strg F, Benachrichtigungen, Stummgeschaltet, `Benachrichtigungen für <x>`, `… (stumm)`, Mitgliederliste, Mitgliederliste einblenden, Mitgliederliste ausblenden, Live, Zuschauen, Zum Kanal |
| Member panel | Mitglieder, Online, Abwesend, Offline, ` — ` (em dash between label and count), ` · Du`, `Profil von <Name>`, Live, `Live in <channel>`, einem Sprachkanal, Im Sprachkanal, `In <ch>`, `Stumm in <ch>`, `Taub in <ch>`, Stumm, Taub |
| User panel | Online, Abwesend, Offline, `<presence> · <status>`, Einstellungen, Benutzermenü, Benutzerkonto, Profil bearbeiten, Feedback geben, Tastenkürzel, Hilfe, Benutzermenü, neue Antwort auf dein Feedback, Instanz wechseln …, Abmelden, Dein Status, Statustext, Speichern, Speichert…, Gespeichert., Nicht gespeichert – erneut versuchen |

---------------------------------------------------------------------------------

## 13. Gaps / not covered here

- Message list, composer, typing bar, DM header (`dm-peer-button`), server overview
  page, settings pages, dialogs, and the full call bar internals: other area specs.
- Scrollbars: CSS asks for `scrollbar-width: thin` with the platform colours
  (dark scheme in dark themes); no custom colours exist to port.
- Pixel positions marked "x 9.5" are Chrome's fractional layout; the port may round.
