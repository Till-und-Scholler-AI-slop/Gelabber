---
version: 1
slug: "web-src-public-landingpage-tsx"
primary_target: "web/src/public/LandingPage.tsx"
related_targets: ["web/src/public/landing/landing.css","web/src/public/landing/client/main.ts","web/src/public/themes.ts"]
---

# Landing page (public)

Scope: `web/src/public/LandingPage.tsx`, its parts and styles in `web/src/public/landing/` and its scripts in `landing/client/` (GEL-604). Mode: Persuade. The HTML is complete without a script; the scripts make the app in the page answer, play the Lives and move the scenes with the scroll. Legal and feedback pages keep `public.css`, without script or motion.

Audience: people who have never heard of Gelabber. Job: understand what it is, try it, then download it, open it in the browser or host it. Sign-up on gelabber.com is open. Every number was measured or comes from a linked source, and a note at the page's end says where and when (`landing/facts.ts`, `landing/Notes.tsx`).

Constraints: the page follows the system's light or dark, works in all 14 themes, and speaks German or English by the browser's language, else English (`web/nginx.conf`). Motion sits behind `prefers-reduced-motion: no-preference`. The Content-Security-Policy allows scripts and styles from its own origin only.

Copy: plain words that need no second reading. "Herunterladen", "Dokumentation", "Open Source", never a slogan for them (decided 2026-12-15).

## Direction contract

THESIS: The page is the app. A visitor can click streams, go live with a small game, chat and change the server before reading a word. What follows the app is proof: each claim is a thing to try or a number with its source.

OWN-WORLD: The app's own themes colour the whole page (`web/src/public/themes.ts`), light and dark, with the amber accent used for actions and for what is on. Headings are Archivo, large and tight; running text is Inter. All pictures are small programs that draw themselves in the visitor's browser (`landing/client/streams/`): a car at dusk, a code editor, a painting, a music sequencer and a fox that jumps. People and servers have drawn pictures (`web/public/images/landing/people/`). There are no photos and no generated pictures.

MOTION: Two kinds, never on one element. The scroll drives the opening, the squares and the Lives that gather at the end, with a lag of about 120 ms. Clicks move the Lives in the app to their new places in 420 ms. Under reduced motion both stop and each Live is a still picture, apart from the game the visitor starts.

STORY: Headline and app. The app rises, to be used. Mira's Live grows out of it until it fills the window, and a line divides it into 720p and the screen's own resolution. The app again beside the 14 themes: a click changes it and the whole page. Five features to try, each a headline and a control without a text under it. What Gelabber takes of an example server and of a PC, as squares out of 8 GB. A table against Discord without Nitro. Open source. The two places it runs: gelabber.com on a card in the accent colour, and a terminal that runs the three commands and shows what Docker printed. At the end the four Lives gather around a free place, and the downloads follow.

FIRST VIEWPORT: The headline on two lines, left, with the lead and two buttons under it; a system that has a desktop app gets its download first, a Mac or a phone the browser. Below, the app's window, upright and running. The bar holds the name, three links, the language, light or dark, "Anmelden" and "Herunterladen".

FORM: seed: none (pinned) "in diesem Apple-Stil mit geilen Scroll-Animationen", "auf der ersten Seite … direkt die Anwendung sieht und … klicken kann", "Wenig Text, aber viel Aussage"
