# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

- **Today:** one friend group on one instance (7 members, three regular callers). They talk in the evening, share screens and watch each other's streams. Two use the native Linux app and one uses Firefox, all on NVIDIA PCs.
- **Target (decided 2026-11-10):** larger, international private groups. The layout target is up to about 100 members per community and about 25 people in one call. The main case stays 2–8 people in a call.
- **Operators:** Rafael and Silas. Two people build and run it.

## Product Purpose

Chat, voice and live screen sharing for a community. Whoever goes live shows everyone in the voice channel a screen or window, several at once. A group either runs Gelabber on its own server or uses an instance that is run for it.

Success for the next stage: a group that has never met the authors can sign up on the hosted instance, create a server, invite its people and hold a call with streams, in German or English.

## Positioning

- Several Go Live streams at the same time at high quality, from a self-hosted mediasoup SFU.
- Open source (MIT). The hosted service runs the same code as a self-hosted instance; there is no hosted-only fork.
- Self-hosting is a first-class path.
- The landing page compares Gelabber with Discord without Nitro (decided 2026-12-15). Every number on it was measured or links its source, with the date. What was not measured, such as Discord's memory, is not on it.

## Operating Context

- Desktop first. Calls run in the native desktop app (Linux, Windows) or in a browser; the PWA covers phones and has not been tested on real devices.
- A typical session: join a voice channel, talk, one or more people go live, the others watch, text chat runs beside it. From v0.16 each voice channel has a chat of its own for that (GEL-211): a column beside the stage, with history, attachments, reactions, replies, mentions and search like a text channel, readable without joining the call.
- The web client is the visual reference. The native egui app mirrors its tokens and is scored against web screenshots by `desktop/parity` (SSIM ≥ 0.90).
- Deployment today is `docker compose up` from `deploy/compose`, with an operator guide in `deploy/README.md`.

## Capabilities and Constraints

Rules that later work must keep:

- **Hosted tenancy:** one shared instance where people sign up, create a server and invite their group. Not one instance per group.
- **Paid offer:** a dedicated managed instance, on request. No provisioning is built until a group asks, and the landing page does not offer it (2026-12-15); it sends people to gelabber.com, which is free.
- **Sign-in with Google:** built as generic OpenID Connect with Google as the first provider. Off by default per instance; on for the hosted instance; self-hosters can enter their own client ID. A Google sign-in with a verified email joins the existing account with that email. Email and password stay for everyone. The desktop app signs in through the system browser and a temporary local port.
- **Discovery:** off by default. An owner opts a community in; a listing shows name, artwork, description, language, topic and member count; the owner chooses open joining or request to join; every listing has a report button and the operator can delist. On self-hosted instances the directory is off unless the operator turns it on. In the web client the page searches by word, language and topic (decided 2026-12-29).
- **Voice channel chat (v0.16, GEL-211):** the chat belongs to the voice channel, not to the call: it keeps its history, and whoever may see the channel may read it; writing asks for the rights of a text channel. Its "Chat" button sits in the stage's header with the unread count; the column remembers per device whether it is open and how wide. The stage keeps at least 468 px beside it and the chat at least 320 px. In the native app the open chat folds the member list away where both do not fit (at 1280 px: stage 652, chat 340) and gives it back when it closes (decided 2026-12-29); on a narrower page the chat takes the stage's place.
- **One stage (GEL-915, in the web client GEL-981):** everyone in a call has one place on the stage, and it stays theirs with sound only, with a camera and with a Live beside it; places glide, the page is never rebuilt. A Live, a chosen camera or the whiteboard hangs large on the wall; a click makes a picture large, a double click or F shows it in full screen. There are no views to choose; "Ansicht" has "Alle gleich groß", "Raum" and what to leave out. Before joining the same stage shows dimmed, with "Beitreten" where the call bar will be (decided 2026-12-29).
- **Call bar (GEL-916, in the web client GEL-981):** the order is connection, microphone, sound, camera, Live, "Verlassen"; what has no room is behind "…", down to 480 px. "Live gehen" opens the picker at once; quality and sound sit in the Live menu. The sound menu is the mixer: "Alle", then a slider for each person and Live. The figures of the connection are under "Technische Angaben" in Settings → Diagnose. While a dialog is open messages wait and a ring shows beside it; in full screen a message is a dot (decided 2026-12-29).
- **Starting out (web client, GEL-919):** signing up takes two steps: email and password, then the name. The first page asks what the first server is called, creates it and joins its voice channel in one click; creating another one asks for a name and a layout, the picture comes later in the settings. An invite link opened by someone signed in is a dialog over the page they are on. Message and friend requests are on "Leute", with friends and calls (decided 2026-12-29).
- **Channel access (v0.19, GEL-92):** a channel has two role lists and no general per-channel overrides: who sees it ("Zugriff") and who writes in a text channel ("Schreiben") or speaks in a voice channel ("Sprechen"). Each is open to everyone who sees the channel or limited to roles. The server-wide flags (`send_messages`, `speak`) still apply on top, and the owner and administrators always see, write and speak. A voice channel's chat follows `send_messages` alone; reacting follows `add_reactions` alone. A list whose last role is deleted stays limited, to the owner and administrators. In the web client the first list is the switch "Privat" with the roles and members let in (decided 2026-12-29).
- **Single members and owner-only (v0.19, GEL-99):** "Zugriff" also takes single members, listed apart from roles; leaving, a kick or a ban ends their access and a rejoin does not bring it back. "Nur Inhaber" and "Nur Administratoren" are rows of their own, and unchecking the last role never opens a list. The channel dialog shows who will see the channel with the unsaved choice, owner and administrators included. In a limited channel the member list shows only who has access, under "Zugriff: …". A category (GEL-95) has the same two lists and "Nur Inhaber", but no single members: a channel created in it takes each list the dialog leaves untouched, applying the category's lists to a channel drops that channel's single members, and a single member of a channel in a limited category sees the category. In the native app both lists are columns of one table: the owner is always checked, and a list nobody else is checked in is what "Nur Inhaber" was (decided 2026-12-29). In the web client "Privat" with nobody let in is owner-only; there is no row "Nur Inhaber" (decided 2026-12-29).
- **Server emoji (v0.23, GEL-349):** a server holds up to 50 emoji of its own, still pictures that "Server verwalten" adds, renames and deletes in "Emoji" in the server settings. They work in that server's messages and reactions only; in another server or a DM one reads as `:name:`. The name finds and sends an emoji, its id identifies it: a rename changes old messages too, and a deleted emoji leaves `:name:` behind and takes its reactions along.
- **Product rules from `AGENTS.md`:** own WebSocket signaling, mediasoup as the only SFU, client-side audio processing with self-hosted RNNoise and DeepFilterNet3 assets.

Undecided:

- Pricing. It waits for a measured cost per call hour on the hosted instance.
- The operator of record for the Impressum and terms (Rafael, Silas or a company).
- The contact address for dedicated instances and for reports.

## Brand Commitments

- The name is Gelabber, also for an international audience.
- The interface identity is the shipped one, called "Living Room" in the code (`--lr-*` tokens): rail, sidebar, optional members panel and a bottom call bar, drawn by default in the dark theme "Gelabber Dunkel" with an amber accent. New features are drawn in this identity. Four replacement directions were rejected on 2026-10-27, and three ways to fold the server rail into the sidebar were rejected on 2026-11-10: the rail stays.
- Amber means three things (native app, and the web client since GEL-981): the one main action of a view, something new for you, and the keyboard focus. What is chosen or on is neutral, except your own vote in a poll, which is amber (decided 2026-12-29).
- Existing parts stay as shipped unless a change is asked for (2026-11-10: the sidebar participant list, the red of "Verlassen", row spacing). From v0.31 (GEL-236) people choose the row spacing of the server, channel and member lists under "Abstände"; "Komfortabel", the default, is the shipped one.
- People can switch themes (17 presets, a theme editor, three styles), so every design must keep working in all of them.
- Interface copy is German and English from v0.10, in both clients. The German is informal ("du"); the English is British.

## Evidence on Hand

- Current screenshots come from the parity scenes: `web/scripts/parity/shots.mjs` against a seeded local stack. `docs/assets/readme-*.png` are from v0.8 and no longer show the current call view.
- There are no testimonials, user counts, benchmarks for strangers' groups or pricing. Future work must not invent them. Nothing above the authors' own group size has been measured.

## Product Principles

1. The call comes first. A newcomer judges Gelabber by the voice room and the streams in it.
2. One codebase for self-hosted and hosted.
3. Private by default. Communities are joined by invite; being findable is an owner's choice.
4. Claims follow measurements.
5. Every web feature gets its native counterpart; the two clients stay at parity.

## Accessibility & Inclusion

What Gelabber offers and what is missing is public at `/de/barrierefreiheit` and `/en/accessibility` (`web/src/public/AccessibilityPage.tsx`, texts in `web/src/i18n/catalogs/public.ts`). A change to anything below, or to the keys, text sizes, motion, contrast or alt texts, updates that page in the same pull request.

- Themes are checked for WCAG contrast when they are derived (`web/src/theme/model.ts`); text needs 4.5:1.
- Motion stops under reduced motion.
- Touch targets are 44 px under a finger.
- Known gaps in the native app: new messages are not announced to screen readers, and there is no right-to-left support.
