# Work packages ("slices")

Each slice is one subject, built from database to screen by one agent.

| slice | holds |
|---|---|
| `accounts` | registration, sign-in, sessions and devices, password, email, 2FA, passkeys, sign-in providers, deletion, data export, legal texts and age, instance setup and switching, several accounts |
| `people` | profiles, per-server profiles as shown, avatars, presence and status, friends, blocks, who may contact me, people search, account language and privacy choices |
| `servers` | servers, categories, channels and their settings and order, folders and rail order, invites, joining, onboarding, directory, templates, server events, custom emoji management |
| `rights` | roles, permissions, channel access, members and member list, nicknames, moderation, raid protection, reports and flags, server audit log |
| `messages` | sending, editing, deleting, replies, forwarding, pins, reactions, Markdown, mentions, emoji picker, history, jumping, typing, drafts, the composer |
| `files` | uploads, attachments, picture viewer and editor, players, voice messages, link previews, GIFs, sharing into the app |
| `conversations` | direct messages, groups, message requests, forums and media channels, polls, scheduled and saved messages |
| `notify` | unread state, badges, mute and levels, popups and sounds, web push, system notifications, search |
| `shell` | layout, navigation, routes and links, quick switcher, shortcuts and their editor, phone layout and gestures, installed web app, offline, reconnecting, error pages, accessibility |
| `settings` | the settings frame and every setting that has no other home, themes and theme editor, appearance, languages, what's new |
| `calls` | voice channels, calls in conversations, seats, stage views, call bar, Go Live, watching, call settings and tests as seen in the app, moderating a call |
| `pictures` | cameras, Go Live, stage views and watching, cut out of `calls` because two agents work on calls |
| `engine` | the call engine without a screen: capture chain, noise filters, gate, levels, mixing, jitter buffer, loss, bandwidth, quality choices, reconnecting |
| `sfu` | the media service: rooms, forwarding, layers, limits, admission, its measurements |
| `hosts` | sound, camera, screen and codecs per platform: browser, macOS, Linux, Windows |
| `whiteboard` | the whiteboard |
| `operator` | operator area, limits, retention, feedback, notices, public pages, configuration, start, health, metrics, logs, jobs, mail sending, backup, security headers, rate limits, deployment |
| `bots` | bots, bot API, incoming webhooks |
| `desktop` | tray, taskbar, autostart, single instance, keyring, window state, system-wide shortcuts, updater, packages and installers, files of the desktop app |
