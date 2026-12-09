---
version: 1
slug: "web-src-public-landingpage-tsx"
primary_target: "web/src/public/LandingPage.tsx"
related_targets: ["web/src/public/public.css","web/src/public/landing.ts"]
---

# Landing page & public website (GEL-535)

Scope: `web/src/public/LandingPage.tsx`, `web/src/public/public.css`, `web/src/public/landing.ts`, `web/src/public/LegalPage.tsx`, `web/src/public/FeedbackPage.tsx`, `web/src/public/PublicFrame.tsx`. Mode: Persuade (landing) and Read/Operate (script-free legal & feedback pages).

Audience: PC gamers, friend groups, and self-hosters looking for a voice, chat, and simultaneous multi-stream hangout (German informal "du" and British English). Job: immediately recognize Gelabber is in invitation-only beta, see multiple simultaneous Go Live streams inside an authentic Gelabber voice room UI, then request an invite, sign in, download the desktop app (Windows `.exe`, Linux `.tar.gz`, Arch `pacman`), or self-host via Docker Compose. Proof on hand: authentic live room UI + real app screenshot (`/images/landing/app-{de,en}.png`), MIT licence, 3-command Docker Compose setup, GitHub Releases. Constraints: no competitor named, no invented numbers or testimonials (`PRODUCT.md`), dual theme (Tokyo Night dark default + Tokyo Night Day light mode with OS auto-detect and manual switch), landing page uses one self-hosted module script (`script-src 'self'`), legal & feedback pages stay 100% script-free.

Approved comp: `.impeccable/mocks/comp-2.png` (Option B — Continuous 80-Column Transcript; live stream preview tiles upgraded to match the real Gelabber voice room UI chrome from `docs/assets/readme-voice.png` per user request).

## Direction contract

THESIS: Gelabber's website is a live Tokyo Night midnight terminal session where an 80-column machine-room transcript frames a real multi-stream `#Sofa` voice room, refusing the generic dark SaaS split-hero with icon cards.

OWN-WORLD: Deep Tokyo Night monitor glass (`#131522` / `#1a1b26`) with subtle scanline depth and hairline `#2f354d` terminal rules (plus Tokyo Night Day `#e1e2e7` / `#eaecf2` light mode), electric Tokyo blue (`#7aa2f7`) for the monumental pixel-geometric `GELABBER█` wordmark and primary actions, cyan (`#7dcfff`) for desktop download paths, twilight violet (`#bb9af7`) for self-hosting, matcha green (`#9ece6a`) for active voice state, and coral-rose (`#f7768e`) dedicated strictly to the invitation-only BETA notice and LIVE stream tags. Self-hosted pixel/geometric display lettering paired with crisp monospace terminal readouts and clean UI body type.

STORY: Visitors immediately see the giant `GELABBER█` block-cursor wordmark beside the coral-rose invitation-only Beta notice, act via invite, desktop download, or self-host commands, watch three simultaneous game streams inside an authentic Gelabber `#Sofa` voice room (with live Raster/Fokus view switching), inspect the real chat screenshot, read privacy/MIT open-source guarantees, copy the 3 Docker Compose commands, and finish at the desktop download & beta sign-up block.

FIRST VIEWPORT: Full-width top prompt bar (`gelabber@tokyo-night:~/sofa$ █`, inline section anchors, Hell/Dunkel, DE/EN, Anmelden). Below it, monumental electric-blue `GELABBER█` left beside the coral-rose `[OFFENE BETA AUF EINLADUNG]` panel right, followed by the crisp one-line terminal lead and three bracketed command buttons (`[ EINLADUNG ANFRAGEN ]`, `[ DESKTOP-APP: WIN · LINUX · ARCH ]`, `[ SELBST HOSTEN ]`). The lower half fills cleanly with the `$ ./watch --room #sofa --sfu mediasoup` live-room frame showing Gelabber's real voice-channel header (`Sofa · 4 im Kanal · 3 live`, `Raster / Fokus` switcher), three simultaneous game stream tiles with real Gelabber `LIVE` overlays, and the matcha-green connected voice status bar, with the next section prompt (`$ ./gelabber --view chat --room #allgemein`) peeking at the bottom edge.

FORM: Signals & Instruments — Midnight Phosphor Terminal translated into pinned Tokyo Night palette (challenger `signals-instruments-phosphor-terminal-midnight`, user chose card 4 then approved Option B; seed:3e760b2982e2c8bb)

FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance
