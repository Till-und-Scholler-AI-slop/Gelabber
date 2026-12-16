---
name: Gelabber Public Website
description: Tokyo Night midnight terminal visual system for Gelabber's public landing, legal, and feedback pages (dark default with Tokyo Night Day light mode).
world: "signals-instruments-phosphor-terminal-midnight"
colors:
  midnight-glass: "#131522"
  terminal-elevated: "#1a1b26"
  pane-surface: "#202336"
  pane-hover: "#292e42"
  hairline-rule: "#2f354d"
  frame-stroke: "#414868"
  terminal-ink: "#c8d3f5"
  terminal-bright: "#e0e8ff"
  terminal-muted: "#8b95b8"
  tokyo-blue: "#7aa2f7"
  tokyo-blue-hover: "#90b4ff"
  tokyo-blue-ink: "#0d101c"
  ice-cyan: "#7dcfff"
  twilight-violet: "#bb9af7"
  coral-rose: "#f7768e"
  coral-fill: "#3b2030"
  coral-ink: "#ff8ea5"
  coral-body: "#e8b0be"
  live-badge: "#e5536d"
  matcha-green: "#9ece6a"
  matcha-ink: "#b9e38a"
  room-canvas: "#161823"
  room-bar: "#1c1f2f"
  day-paper: "#e1e2e7"
  day-surface: "#f4f5f8"
  day-border: "#bcc1d4"
  day-ink: "#1f2335"
  day-muted: "#4a5272"
  day-blue: "#2e59bd"
  day-cyan: "#00678a"
  day-violet: "#6c42b8"
  day-coral: "#b4233c"
  day-coral-fill: "#f4dde3"
  day-green: "#2f6c2a"
typography:
  display:
    fontFamily: "Gemunu Libre, JetBrains Mono, ui-monospace, monospace"
    fontSize: "clamp(3.6rem, min(12.2vw, 20.6dvh), 10.6rem)"
    fontWeight: 700
    lineHeight: 0.84
    letterSpacing: "0.03em"
  headline:
    fontFamily: "Gemunu Libre, JetBrains Mono, ui-monospace, monospace"
    fontSize: "clamp(2rem, 3.6vw, 3.1rem)"
    fontWeight: 700
    lineHeight: 1.04
    letterSpacing: "0.015em"
  title:
    fontFamily: "Gemunu Libre, JetBrains Mono, ui-monospace, monospace"
    fontSize: "clamp(1.35rem, 2vw, 1.75rem)"
    fontWeight: 700
    lineHeight: 1.15
    letterSpacing: "0.015em"
  body:
    fontFamily: "JetBrains Mono, ui-monospace, Cascadia Code, SFMono-Regular, Menlo, Consolas, monospace"
    fontSize: "0.9375rem"
    fontWeight: 400
    lineHeight: 1.62
    letterSpacing: "0em"
  label:
    fontFamily: "JetBrains Mono, ui-monospace, Cascadia Code, SFMono-Regular, Menlo, Consolas, monospace"
    fontSize: "0.8125rem"
    fontWeight: 600
    lineHeight: 1.2
    letterSpacing: "0.04em"
rounded:
  xs: "4px"
  sm: "6px"
  md: "8px"
spacing:
  xs: "6px"
  sm: "12px"
  md: "18px"
  lg: "32px"
  xl: "60px"
components:
  button-primary:
    backgroundColor: "{colors.tokyo-blue}"
    textColor: "{colors.tokyo-blue-ink}"
    typography: "{typography.label}"
    rounded: "{rounded.sm}"
    padding: "0 18px"
    height: "44px"
  button-primary-hover:
    backgroundColor: "{colors.tokyo-blue-hover}"
    textColor: "{colors.tokyo-blue-ink}"
  button-cyan:
    backgroundColor: "{colors.terminal-elevated}"
    textColor: "{colors.ice-cyan}"
    typography: "{typography.label}"
    rounded: "{rounded.sm}"
    padding: "0 18px"
    height: "44px"
  button-violet:
    backgroundColor: "{colors.terminal-elevated}"
    textColor: "{colors.twilight-violet}"
    typography: "{typography.label}"
    rounded: "{rounded.sm}"
    padding: "0 18px"
    height: "44px"
  beta-panel:
    backgroundColor: "{colors.coral-fill}"
    textColor: "{colors.coral-body}"
    rounded: "{rounded.sm}"
    padding: "10px 14px"
  voice-room-frame:
    backgroundColor: "{colors.room-canvas}"
    textColor: "{colors.terminal-bright}"
    rounded: "{rounded.md}"
    padding: "8px 12px 10px"
  terminal-code-pane:
    backgroundColor: "{colors.terminal-elevated}"
    textColor: "{colors.terminal-ink}"
    rounded: "{rounded.md}"
    padding: "16px 18px"
---

# Design System: Gelabber Public Website

## Overview

**Creative North Star: "The Midnight Room Terminal"**

Gelabber's public website presents the product as a live, late-night Tokyo Night terminal session built for PC gamers, friend groups, and self-hosters. Instead of generic marketing grids, stock avatars, or SaaS feature cards, the page unfolds as a continuous 80-column machine-room transcript: a single sticky command bar leads into a monumental CRT-modulated wordmark, an unmistakable invitation-only beta alert, bracketed shell commands, and an authentic multi-stream `#Sofa` voice room that mirrors the real Gelabber call experience.

This visual system governs the static public pages (`web/src/public/`: landing page, legal notices, and script-free feedback pages) in German and British English. The authenticated Gelabber web and desktop clients preserve their separate Living Room identity documented in `PRODUCT.md`. The public pages ship in Tokyo Night dark mode by default and adapt cleanly to Tokyo Night Day light mode via automatic system detection and manual switching (including pure-CSS switching on script-free legal and feedback subpages).

**Key Characteristics:**
- Continuous 80-column machine-room transcript divided by dashed terminal hairlines and shell-style command prompts.
- Authentic dark media viewport for the interactive `#Sofa` multi-stream room (`Raster` / `Fokus` switching, floating `LIVE` stream pills, and connected voice bar) that stays cohesive even in light mode.
- Strict semantic colour discipline: electric Tokyo blue for identity and primary actions, cyan for desktop downloads, violet for self-hosting and source code, matcha green for active voice status, and coral-rose reserved exclusively for beta alerts and live indicators.
- Self-hosted typography (`Gemunu Libre` and `JetBrains Mono`) and self-hosted imagery under strict `Content-Security-Policy` (`script-src 'self'` on landing only; zero scripts on legal and feedback pages).

## Colors

The palette is anchored in cool Tokyo Night midnight indigo (`#131522` ground, `#1a1b26` elevated panes) paired with crisp phosphor accents, translating cleanly to cool slate-paper Tokyo Night Day (`#e1e2e7` ground, `#f4f5f8` surfaces) with WCAG AA+ text contrast across both themes.

### Primary
- **Tokyo Blue** (`#7aa2f7` dark / `#2e59bd` light): Monumental display wordmark, primary call-to-action fills (`[ EINLADUNG ANFRAGEN ]`), active navigation underlines, terminal prompt carets, text selection, and focus rings.
- **Tokyo Blue Ink** (`#0d101c` dark / `#f8fafc` light): High-contrast label text seated on filled Tokyo Blue primary buttons.

### Secondary
- **Ice Cyan** (`#7dcfff` dark / `#00678a` light): Dedicated to native Desktop App download actions (`Windows`, `Linux`, `Arch`) and release links.
- **Twilight Violet** (`#bb9af7` dark / `#6c42b8` light): Dedicated to self-hosting paths (`[ SELBST HOSTEN ]`) and open-source MIT repository links.

### Tertiary
- **Coral Rose** (`#f7768e` dark / `#b4233c` light) with **Coral Fill** (`#3b2030` dark / `#f4dde3` light) and **Coral Body** (`#e8b0be` dark / `#591c2a` light): Reserved strictly for the invitation-only beta alert panels and red `LIVE` stream pills (`#e5536d`).
- **Matcha Green** (`#9ece6a` dark / `#2f6c2a` light) with **Matcha Ink** (`#b9e38a` dark): Dedicated strictly to active voice-channel telemetry (`Verbunden · Sofa · Wohnzimmer`), speaking avatar rings, and clipboard copy confirmation.

### Neutral
- **Midnight Glass** (`#131522` dark / `#e1e2e7` light): Primary page field.
- **Terminal Elevated** (`#1a1b26` dark / `#ebecf0` light): Code blocks, utility buttons, and structured terminal frames.
- **Pane Surface** (`#202336` dark / `#f4f5f8` light): Secondary controls, form inputs, and table headers.
- **Hairline Rule** (`#2f354d` dark / `#bcc1d4` light) and **Frame Stroke** (`#414868` dark / `#7d85a6` light): Dashed section separators and crisp 1px container outlines.
- **Terminal Bright** (`#e0e8ff` dark / `#111420` light), **Terminal Ink** (`#c8d3f5` dark / `#1f2335` light), and **Terminal Muted** (`#8b95b8` dark / `#4a5272` light): Three-tier text hierarchy.
- **Room Canvas** (`#161823`) and **Room Bar** (`#1c1f2f`): Persistent dark media viewport for the `#Sofa` voice-room preview across both themes.

### Named Rules
**The Signal Reservation Rule.** Coral-rose (`#f7768e`) appears only on beta notices and `LIVE` badges; matcha green (`#9ece6a`) appears only on live voice connectivity and copy confirmation. Never use either colour for decorative accents or generic buttons.

**The Persistent Media Pane Rule.** The `#Sofa` live-stream monitor frame and its command header stay dark (`#161823` / `#1c1f2f`) in Tokyo Night Day light mode so gameplay streams, `LIVE` pills, and voice indicators keep real-app fidelity without stark chrome seams.

## Typography

**Display Font:** `Gemunu Libre` (700 bold, self-hosted Latin & Latin-Extended WOFF2, monospace fallback)
**Body & UI Font:** `JetBrains Mono` (400–700 variable, self-hosted Latin & Latin-Extended WOFF2, system monospace fallback)

**Character:** Squared, arcade-geometric display capitals (`Gemunu Libre`) set the unmistakable gaming-console voice of the wordmark and section titles, while crisp tabular `JetBrains Mono` carries every prompt, lead sentence, specification table, Docker command, and legal paragraph in one unified terminal register.

### Hierarchy
- **Display** (`700`, `clamp(3.6rem, min(12.2vw, 20.6dvh), 10.6rem)`, line-height `0.84`, tracking `0.03em`): Exclusive to the monumental `GELABBER█` hero wordmark with cap-height flush block cursor (`height: 1cap`) and dark-mode CRT horizontal scanline mask.
- **Headline** (`700`, `clamp(2rem, 3.6vw, 3.1rem)`, line-height `1.04`, tracking `0.015em`): Primary section headings (`Alle teilen gleichzeitig.`, `Privat ab dem ersten Raum.`, `Auf deinem eigenen Server.`, `Im Browser oder als Desktop-App.`).
- **Title** (`700`, `clamp(1.35rem, 2vw, 1.75rem)`, line-height `1.15`): Secondary column headings (`Open Source unter MIT-Lizenz`, `Mitmachen oder betreiben lassen`).
- **Body** (`400`, `0.9375rem`, line-height `1.62`–`1.68`, `tabular-nums`): Running transcript prose capped at `62ch` in section bands and `64ch` on legal/feedback pages; hero prompt lead remains unclipped (`max-width: none`) to sit cleanly on one line at desktop widths.
- **Label** (`600`, `0.75rem`–`0.875rem`, tracking `0.03em`–`0.04em`, uppercase): Navigation indices (`01_LIVE`..`05_QUELLCODE`), bracketed command buttons, specification keys, and room badges.

### Named Rules
**The Zero-Kicker Rule.** Section prompts (`$ ./gelabber --view chat --room #allgemein`, `$ cat deploy/compose/README`) sit as quiet machine-room command lines above each dashed section band; never stack decorative uppercase eyebrow pills or tag clouds above headings.

## Layout

All landing content sits inside a centered single reading column (`max-width: 1280px`, fluid gutter `clamp(16px, 2.4vw, 32px)`), opening with a sticky `48px` terminal prompt bar (`gelabber@tokyo-night:~/sofa$ █`, numbered anchor links, theme/locale/sign-in utilities). Above the fold at both `1344×756` and `1440×900`, the hero pairs `GELABBER█` (`1.56fr`) with the compact invitation-only beta panel (`0.84fr`), followed by a single-line prompt lead, three bracketed command buttons, and the full `#Sofa` three-stream voice room plus connected status bar.

Below the fold, dashed `1px` terminal dividers separate asymmetric 2-column bands:
- **Section 01 (`#live`):** `0.92fr` copy beside `1.25fr` real browser app screenshot (`/images/landing/app-{de,en}.png`).
- **Section 02 (`#privat`):** `1.15fr` privacy prose + key/value specification table beside `0.85fr` MIT open-source column separated by a dashed vertical rule.
- **Section 03 (`#self-host`):** `0.9fr` operator explanation beside `1.1fr` `deploy/compose` terminal pane with one-click clipboard copy.
- **Section 04 (`#download`):** `1fr` desktop app download + inline beta notice beside `1fr` invite/sign-in/managed hosting column.

**Responsive Reflow:**
- **≤ 1040px:** Top section anchors hide; multi-column bands collapse to single-column stacks with horizontal dashed separators; legal navigation wraps into a horizontal pill strip.
- **≤ 760px:** Top prompt compacts cleanly to `gelabber$ █`; command buttons stack full-width; `#Sofa` `Raster` stacks 3 streams vertically (`1fr`) while `Fokus` switches to a distinct 1+2 spotlight layout (focused stream full-width row 1, two side-by-side thumbnails row 2); zero horizontal overflow at `390px`.
- **Coarse Pointers (`@media (pointer: coarse)`):** All interactive controls — navigation links, theme switches, `Raster`/`Fokus` buttons, copy buttons, beta links, and form toggles — enforce a `44px` minimum touch target height.

## Elevation & Depth

This system uses **dark-mode luminous depth and hairline framing**, never stacked white SaaS cards. Surfaces step cleanly through tonal midnight layers (`#131522` → `#1a1b26` → `#202336`), anchored by crisp `1px` borders (`#2f354d` / `#414868`).

Atmosphere comes from three restrained monitor-glass layers in dark mode (all disabled in Tokyo Night Day light mode):
1. Self-hosted subtle scanline grain tile (`/images/landing/terminal/bg-scanline.webp` at `0.62` opacity) combined with `3px` micro-scanlines.
2. Radial curved-glass edge vignette darkening outer viewport corners without obscuring text.
3. Soft pointer-responsive ambient blue phosphor glow (`translate3d`, disabled on touch devices and under `prefers-reduced-motion: reduce`).

### Shadow Vocabulary
- **Monitor Frame Shadow** (`box-shadow: 0 18px 44px rgb(5 7 16 / 0.56)` dark / `0 14px 36px rgb(31 35 53 / 0.12)` light): Grounds the `#Sofa` voice-room frame and real app screenshot frame.
- **Primary Phosphor Halo** (`box-shadow: 0 0 18px rgb(122 162 247 / 0.34), 0 0 38px rgb(122 162 247 / 0.20)`): All-around blue CRT illumination reserved exclusively for filled primary command buttons and the `GELABBER█` display wordmark/cursor.

### Named Rules
**The Flat-By-Default Rule.** Content bands, specification tables, and beta panels stay flat against the terminal field with `1px` borders or dashed dividers. Drop shadows appear only on media viewport frames; phosphor glow appears only on primary Tokyo Blue elements.

## Shapes

Every surface follows crisp, machined hardware geometry:
- **Small controls, badges, and inputs:** `4px` radius (`--radius-xs`).
- **Command buttons, stream tiles, and beta panels:** `6px` radius (`--radius-sm`).
- **Outer media viewports and terminal code panes:** `8px` radius (`--radius-md`).
- **Avatars:** Circular (`50%`) inside the `#Sofa` voice bar to mirror Gelabber's real participant ring (`2px` `#9ece6a` speaking ring).
- **Borders:** Always full `1px` closed frames on rounded boxes (`beta-panel`, `watch-frame`, `code-terminal`, form inputs) — never one-sided vertical accent bars on rounded containers.

## Components

### Buttons
Bracketed monospace shell actions (`[ LABEL ]`) with tactile `1px` lift on hover and instant crisp active press.
- **Shape:** Subtle machined corners (`6px` radius), minimum height `44px`, horizontal padding `18px`, full-opacity square brackets (`[ ... ]`).
- **Primary:** Filled Tokyo Blue (`#7aa2f7` dark / `#2e59bd` light) with dark midnight ink (`#0d101c` dark / `#f8fafc` light) and soft blue phosphor halo; hovers to `#90b4ff` (`#22469c` light).
- **Secondary (Desktop Download):** Translucent Ice Cyan tint (`rgba(125, 207, 255, 0.11)`) with `1px` `#7dcfff` border and cyan label (`#00678a` light).
- **Tertiary (Self-Host / Source):** Translucent Twilight Violet tint (`rgba(187, 154, 247, 0.12)`) with `1px` `#bb9af7` border and violet label (`#6c42b8` light).
- **Ghost (Sign In):** Elevated pane fill (`#202336`) with strong `1px` border (`#414868`), brightening to Tokyo Blue border and text on hover.

### Beta Alert Panel
Full-bordered coral-rose terminal callout immediately visible on Screen 1 and beside desktop downloads.
- **Corner Style:** `6px` radius, full `1px` coral border (`rgba(247, 118, 142, 0.76)` dark / `rgba(180, 35, 60, 0.56)` light).
- **Background & Ink:** Deep crimson-midnight fill (`#3b2030` dark / `#f4dde3` light), bold bracketed coral title (`#ff8ea5` / `#9c1b32`), warm rose-tinted body (`#e8b0be` / `#591c2a`), and inline underlined feedback/GitHub links.

### Navigation
- **Landing Prompt Bar:** Sticky `48px` translucent midnight header with dashed bottom hairline (`#2f354d`), left shell prompt (`gelabber@tokyo-night:~/sofa$ █`, compacting to `gelabber$ █` on mobile), center indexed anchors (`01_LIVE`..`05_QUELLCODE` with `2px` Tokyo Blue active underline tracked via `IntersectionObserver`), and right theme toggle (`Hell`/`Dunkel`), locale switch, and `Anmelden` link.
- **Subpage Header & Pure-CSS Theme Switch:** Shared across script-free legal and feedback pages with the twin-bubble geometric brand mark, a three-way segmented radio switch (`Hell | System | Dunkel`) driven strictly by `:root:has(#site-theme-*:checked)`, locale switch, and sign-in button.

### Signature Component: `#Sofa` Live Multi-Stream Room
Interactive real-app preview embedded directly inside the opening terminal viewport.
- **Header Chrome:** Terminal command strip (`$ ./watch --room #sofa --sfu mediasoup` + synthetic `App-Vorschau` badge) above the authentic Gelabber voice room header (`Sofa · 4 im Kanal · 3 live` and `Raster / Fokus` toggle group).
- **Stream Tiles:** Three clean `16:9` gameplay plates (`stream-mira.webp`, `stream-jonas.webp`, `stream-lena.webp`) with `6px` corners, `1px` dark frames that highlight in Tokyo Blue on hover/focus, and floating bottom-left Gelabber pills (`[LIVE] Name | eye N`). Clicking `Fokus` or any stream tile shifts smoothly (`220ms` phosphor settle) into a `2.08fr : 1fr` spotlight-plus-2-stack layout on desktop (and 1+2 spotlight layout on mobile).
- **Voice Status Bar:** Full-width matcha-green strip (`rgba(158, 206, 106, 0.17)` fill, `1px` matcha border) displaying signal bars, `Verbunden · Sofa · Wohnzimmer · lokale Rauschunterdrückung aktiv`, circular participant avatars (`M` with active `#9ece6a` speaking ring, `J`, `L`, `A`), and call control icons.

### Terminal Code Pane & Inputs
- **Code Pane (`deploy/compose`):** Elevated `#1a1b26` frame (`8px` radius, `1px` border) with header path bar, one-click `Kopieren` button transitioning to matcha-green `Kopiert` confirmation, and clean copyable 3-line Docker Compose commands.
- **Feedback Form Controls:** Script-free accessible inputs (`4px` radius, `1px` border, `2px` Tokyo Blue soft focus ring), segmented radio buttons (`Idee | Problem | Lob`), and off-screen honeypot field (`left: -10000px`, never `display: none`).

## Do's and Don'ts

### Do:
- **Do** keep both `Tokyo Night` (dark default) and `Tokyo Night Day` (light) synchronized across every public template, including `:root:has(#site-theme-*:checked)` rules for script-free legal and feedback pages.
- **Do** keep the `#Sofa` live-room preview truthful to the real Gelabber voice room chrome and clearly labeled as a synthetic app preview (`App-Vorschau` / `App preview`), backed by real self-hosted WebP plates with embedded prompt provenance.
- **Do** preserve `script-src 'self'` (zero inline scripts or event handlers) on `/de/` and `/en/`, and keep all legal and feedback routes 100% script-free.
- **Do** ensure every motion effect (`tn-blink`, `tn-settle`, pointer ambient glow) stops cleanly under `@media (prefers-reduced-motion: reduce)` and every interactive target reaches `44px` on coarse pointers.
- **Do** keep the invitation-only beta notice visible above the fold on Screen 1 and beside desktop downloads and sign-up.

### Don't:
- **Don't** name Discord or any other chat/voice competitor anywhere on the website, and never invent user counts, latency numbers, uptime figures, or testimonials (`PRODUCT.md`).
- **Don't** replace the continuous 80-column terminal transcript with generic SaaS card grids, decorative icon-box trios, or gradient-clipped text.
- **Don't** load Google Fonts, external CDNs, analytics, or third-party scripts; all font subsets (`Gemunu Libre`, `JetBrains Mono`) and media assets must stay self-hosted.
- **Don't** place one-sided vertical accent bars on rounded panels, stack eyebrow kickers above headings, or leave unstyled light browser chrome (`::selection`, `scrollbar-color`, `caret-color`).
- **Don't** leak public website `--tn-*` tokens into the authenticated Living Room app (`--lr-*`) or alter `/login` and `/register`.
