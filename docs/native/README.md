# Native client specs

Extracted from the web client (`web/src`) and the backend (`backend/`) on
2026-11-05 for the egui desktop client (`desktop/ui`, `desktop/client`).
Each file cites `file:line`; when a spec and the source disagree, the source
wins. The parity check in `desktop/parity` decides whether a screen matches.

| File | Covers |
|---|---|
| `ui-tokens-shell.md` | theme tokens, fonts, rail, channel sidebar, header, member panel, user panel |
| `ui-chat.md` | message pane, rows, markdown, attachments, reactions, composer |
| `ui-voice.md` | voice room, stage views, tiles, call bar, native media calls |
| `ui-whiteboard.md` | the server's whiteboard: elements, tools, how a client keeps its copy |
| `ui-auth-settings-dialogs.md` | sign-in pages, overview, DMs, settings, dialogs, menus |
| `protocol-rest-auth.md` | REST endpoints, cookies, CSRF, errors, native cookie mode |
| `protocol-gateway.md` | `/ws` and `/media/ws` frames, timers, resume |
| `bot-api.md` | the bot API, version 1: what programs with a bot's token can rely on (not a native client) |
| `webhook-api.md` | incoming webhooks, version 1: how another service posts in a text channel |
| `platform.md` | config files, kept sign-in, notifications, tray, single instance, push-to-talk, screen kept on while watching, updates |
