# Texts for the public legal pages

The `web` service mounts this folder read-only at `/etc/gelabber/legal`. At
every start it builds the privacy and terms pages, and extra Impressum
sections, from the files below. Gelabber ships no sample texts: the operator
writes their own. `.gitignore` keeps `*.html` in this folder out of commits.

| File | Page |
|---|---|
| `privacy.de.html`, `privacy.en.html` | Datenschutz (`/de/datenschutz`) / Privacy (`/en/privacy`) |
| `terms.de.html`, `terms.en.html` | Nutzungsbedingungen (`/de/nutzungsbedingungen`) / Terms (`/en/terms`) |
| `imprint.de.html`, `imprint.en.html` | Optional sections appended to the Impressum, for example a register entry or a VAT ID |

- **Format:** UTF-8 HTML fragments, without `<html>`, `<head>` or `<body>`.
  The page brings its own `h1`, so headings start at `h2`; use paragraphs,
  lists and links. The text is inserted as it is.
- **What the page allows:** no scripts, no inline styles and no pictures from
  other sites (the pages' Content-Security-Policy blocks them).
- **No file in either language:** the page is not published, no link to it
  appears, and the web container's log names the missing files.
- **A file in one language only:** the text is shown under both languages'
  addresses; the other language's page says that the text is only available
  in this language.
- **Reports:** a report of a message or a person keeps a copy of the
  reported message (author, text, file names, server and channel) or of the
  person's profile card, with their profile in the server they were reported
  from, for the operator. The copy stays after the message
  is edited or deleted or the account is deleted. Your privacy text should
  say so.
- **Scheduled messages:** a message someone schedules is stored on the
  server with its files before it is sent, for up to 30 days, and for 30
  more if it could not be sent.
- **Pinned messages:** the server stores who pinned a message in a channel or
  direct message and when, until it is unpinned or deleted. It also stores
  when a person last opened the pin list of each channel, until the channel
  or their account is deleted. Deleting the account leaves the pin without
  the person.
- **Pinned and closed conversations:** for each direct message a person pins
  or closes in their list, the server stores when they did, until they undo
  it, a new message reopens it or the conversation or account is deleted.
  The other person does not see it.
- **Groups:** a group conversation has up to 10 members, added by a member
  who is their friend. The server stores who is in it and since when, its
  name, and who renamed it, added someone or left it, as lines in the
  conversation. Every current member sees the members and reads the
  messages written since they joined, also after being added again; who
  left reads nothing more. Deleting the account leaves its groups, and the
  last member to leave deletes the group with its messages and files.
- **Calls in conversations:** while a call runs in a direct message or
  group, the server stores who started it and when, whom it rings, and who
  took or declined it. At its end this is deleted, and a line in the
  conversation remains: who called, when, how long it lasted and who missed
  it. It stays until the person who called deletes it or their messages go
  with their account. Every member of the conversation sees the line. A
  person's data export contains the calls they started and the ones they
  missed. To ring a phone the server sends a push message with the name of
  who calls. The calls run over your own media server and are not recorded.
- **Whiteboards of servers:** each server has a board on which its members
  draw lines, notes, rectangles and arrows. The server stores every element
  with who drew it and when, until it is erased or someone with "Manage
  server" clears the board; nothing expires on its own. An erased element
  loses its content at once. Everyone who may see the server sees the board
  and who drew what. Where someone points is passed on only to the people who
  have the board open at that moment, with their name, and is never stored.
  The audit log keeps for 90 days who cleared the board, not what was on it.
  Deleting the account deletes the person's elements. The data export
  contains them.
- **Saved messages and reminders:** for each message a person saves for
  themselves, the server stores which one it is, when they saved it and the
  time of a reminder if they set one. It stores no copy of the message. The
  entry stays until the person removes it or their account is deleted, also
  when the message itself is deleted.
- **Recent conversations on the person's device:** the installed web app keeps
  the last 50 messages of the 20 conversations a person opened last in the
  browser's storage (IndexedDB) on their own device, so that they show at
  once and stay readable without a connection. With them it keeps the names
  of their servers, channels and direct messages and of the people in those
  messages. It keeps no files or pictures, no message requests and no
  messages of people they block. It also keeps no messages of a channel
  marked as Spoiler or 18+, nor of any channel on an 18+ server; when the
  mark comes later, the app deletes them once the server has told it. The
  app deletes them when the person signs out, their session or account ends
  or they lose access to the conversation, and when it next opens after 30
  days without use. When it opens, it also deletes the messages of every
  conversation last opened more than 30 days ago. A message that was deleted
  or edited while the app was closed therefore leaves the device when the
  person opens the conversation again, or after 30 days. In a browser tab
  this is off until the person turns it on; the switch is under Settings ›
  Privacy, and turning it off deletes everything at once. The
  server stores nothing for this, and the data export does not change.
- **What is shared to the installed web app:** when a person shares a text,
  a link or files from another app to Gelabber, these wait in the browser's
  storage (IndexedDB) on their own device until the person has picked a
  conversation. The app deletes them then, when the person cancels, signs
  out or changes the account, and after ten minutes; if the app is closed by
  then, when it next opens. The server gets them only when the person sends
  the message.
- **Content notices:** a channel can warn of spoilers or adult content, and a
  server can be marked "18+". When a person confirms such a notice, the
  server stores which channel or server it was, what the notice warned of
  and when. "I am 18 or older" is the person's own statement: the server asks
  for no date of birth and checks nothing. Only the person sees their
  confirmations. They stay until the channel, the server or the account is
  deleted. The data export contains them.
- **Nicknames for friends:** a person can store a name of their own for a
  friend. Only they see it; the friend is not told. The server stores it
  until the person removes it, also after the friendship ends, and deletes
  it when either of the two accounts is deleted.
- **Earlier profile pictures:** when a person replaces a profile picture
  they uploaded, the server keeps the old one so they can switch back. It
  keeps up to 6 earlier pictures; a newer one pushes out the oldest, which
  is deleted. Only the person sees them. They stay until the person removes
  them, newer ones push them out, or the account is deleted. Removing the
  current picture deletes it at once, and a picture given as a link is
  never kept. The data export contains them.
- **Name and profile style:** a person can choose a font and a colour for
  their name, a frame for their picture and their card and an effect, each
  from a fixed list, and whether their colour tints the card. Others see
  them with the name, the picture or the profile, for the name also someone
  the person blocks. They stay until the person changes them or the account
  is deleted. The data export contains them.
- **How messages are shown:** a person can choose whether GIFs play on their
  own and whether they see link previews and reactions. The server stores
  the three choices until the person changes them or their account is
  deleted, and their browser keeps a copy. Only the person sees them. The
  data export contains them.
- **Time format:** a person can choose a 12-hour or a 24-hour clock. The
  server stores the choice with the account's language until the account is
  deleted. Only the person sees it. The data export contains it.
- **Servers and folders in the rail:** the server stores the order a person
  gives their servers, and the folders they group them into with their names
  and colours, until they change them or their account is deleted. Only the
  person sees them. The data export contains them.
- **Notification settings:** a person can choose for each server, category,
  channel and conversation what notifies them, and mute it, also for a
  time. The server stores these choices until the person sets them back, the
  place they are for is deleted or their account is deleted. For a server and
  its categories and channels they also stay after the person leaves the
  server. Only the person sees them. The data export contains them.
- **Profiles in a server:** a person can choose a name, a picture, a banner,
  an "About me" text and pronouns of their own for each server they are a
  member of. They are visible in that server, in place of the account's.
  Someone who may not see the person's whole profile sees only the name and
  the picture. The server stores them until the person changes or removes
  them, and deletes them when the membership ends (leaving, being removed or
  banned, deleting the account or the server). A moderator can reset the
  name; the server's audit log then keeps the old name for 90 days. The data
  export contains them.
- **Who may send requests:** a person chooses whether members of shared
  servers may send them message requests and who may send them friend
  requests. The server stores both choices with the account until it is
  deleted. Others are not shown the choice; they only no longer get the
  button to send such a request.
- **Requests to join a server:** a person can ask to join a server in the
  directory or through an invite link, with a short text; the server's owner
  can put a question above it and require an answer. A request through a
  link stores the link and who made it until it is decided; the server's
  moderators see who invited the person. While the request waits, the server's
  moderators see it, can open the person's profile and can send them a
  message request; the dialog says so. Decided join requests are kept for
  30 days with who decided and when, without the text. The server's
  moderators see this list. It goes earlier when the person's account or the
  server is deleted; deleting the account of whoever decided removes only
  their name. A withdrawn request leaves nothing. The person sees their own
  requests on a page of their own, a declined one for 7 days. The data export
  contains their open requests with the text and the decided ones.
- **What a profile shows:** a person's profile shows when the account was
  created. To people who may see the whole profile it also shows which
  servers and which friends the two of them share, and since when they are
  friends. These lists never name a server the viewer is not in or someone
  who is not the viewer's friend. A person can limit this under Settings ›
  Privacy with "Show my full profile card only to friends": everyone else
  then sees no shared servers or friends, and no status, pronouns, "About
  me", banner, accent colour, effect, card frame or server tag. The server
  stores this choice with the account until it is deleted, and the data
  export contains it.
- **Server tags:** the owner of a server in the public directory can give
  it a short tag. A member can choose to show the tag of one of their servers
  after their name. **A chosen tag shows others that the person belongs to
  that server:** everyone who sees the name in messages, in member lists or
  on the profile sees it, also people who are not in that server. Nobody
  shows a tag without choosing it. The server stores the choice until the
  person changes it, their membership ends or the account is deleted, and
  the data export contains it. While the server is not in the directory, its
  tag shows nowhere, but the choice stays stored. Your privacy text should
  say so.
- **Welcome messages:** a server can show in one of its text channels who
  joined and when, as a line that everyone who can read the channel sees.
  This is on for new servers and off for older ones until someone who may
  manage the server changes it. The line belongs to the person who joined
  and stays when they leave the server. It is deleted with their account,
  also when the account's other messages stay. The person's data export
  contains it.
- **Events:** someone who may manage a server's channels can plan an event
  there, with a title, a text, a time and a voice channel. Everyone who can
  see that channel sees the event, who created it, how many are going and
  the names and pictures of the first five. Marking oneself as going is
  voluntary; whoever does is told when the event begins, moves or is
  cancelled. The server deletes an event with these marks when it is
  cancelled, or 30 days after it ended. Deleting an account removes its
  marks and its name from the events it created. The data export contains
  the events a person created and those they are going to.
- **Roles members pick:** a server can offer roles that members choose for
  themselves, for example for an interest. Everyone in the server sees who
  has which role, so a choice can say something about the person. The server
  stores it until the person hands the role back, someone who manages the
  server takes it, the role is deleted or the membership ends. The audit log
  does not record the choice. The data export contains a person's roles on
  each server, also those someone gave them, and says which of them members
  can pick.
- **Server statistics:** the owner of a server and members who may manage it
  see how many people joined, left, asked to join and were active per week,
  and the channels with the most messages and voice minutes. They see
  numbers only, never names, and a 1 or 2 only as "fewer than 3". To count
  each person once, the server stores for each member in which weeks they
  wrote a message or joined a voice channel, not what, where or how long.
  Nobody is shown this. It is deleted after 13 weeks and with the account,
  and the data export contains it. The numbers stay for 53 weeks.
- **What an invite link shows:** everyone who has a working invite link sees
  the server's name, picture, banner, description and number of members,
  also without an account. It names no members and not who made the link.
  Search engines are asked not to list these pages.
- **Server rules:** a server can ask its members to accept its rules. The
  server stores with the membership which version of the rules the member
  accepted and when. Both are deleted when the membership ends, and the
  person's data export contains them.
- **Forwarded messages:** forwarding a message makes a copy (text, GIF and
  files) that belongs to the person who forwards it. The copy does not name
  the original's author, but the server stores with it which message it came
  from and when that was written. **The copy outlives its original:** it
  stays when the original is edited or deleted, also when the author deletes
  their account together with their messages. It goes when the copy itself
  is deleted, for example with the messages of the person who forwarded it.
  Your privacy text should say so.
- **Forum posts:** a person can open a post with a title in a forum or a
  media channel; everyone who sees the channel sees it with their name. The
  title and the post stay when the person deletes the post's first message, for the
  replies of the others; a moderator can delete the whole post. When the
  person deletes their account together with their messages, posts nobody
  else wrote in are deleted; the others stay with their titles, without the
  person's name. The server also stores which posts a
  person follows, which nobody else sees. When they stop following a post,
  the server keeps that they stopped, so that their next reply does not make
  them follow it again. Both go when the post is deleted, and when the
  person leaves the server or deletes their account. The data export
  contains the posts they opened with their titles and the posts they
  follow.
- **Status:** a person can show a short status text, one emoji in front
  of it, or both, and choose when the status ends. The server stores the
  text, the emoji and the end with the account. When the end passes, nobody
  sees the status any more, and the server deletes all three within about
  15 seconds. They also go when the person changes or clears the status, or
  deletes the account. The data export contains them.
- **Operator badge:** someone who runs the instance can show on their profile
  that they are an operator. It is off at first. The server stores this
  choice, and the data export contains it.
- **Activity:** to find idle members of a voice channel, the apps tell the
  server whether the person has used the device or spoken, only as yes or
  no. In the desktop app, and in browsers with system idle detection on,
  input anywhere on the computer counts. The apps send this whether or not a
  server has an AFK channel. The server keeps the time of the last activity
  in Redis for up to two hours, not in the database.
- **Preview images of Lives:** a person who shares their screen can let the
  members of the server who may join the voice channel see a small still
  picture of it, new every minute. This is off until they switch it on. The
  server keeps only the newest picture, in Redis and not on disk, and deletes
  it when the sharing ends, at the latest after two minutes.
- **Call diagnostics in feedback:** a person who reports a problem can send
  the diagnostics of their last call along: measurements, times, their audio
  and video settings, app version, browser, system and language, but no IP
  addresses and no device names. This is off until they tick it, and the
  dialog shows the content. Operators can download it. It stays until the
  feedback entry or the account is deleted.
- **Bots:** who may manage a server can create bots for it, accounts that a
  program uses with a token. The server stores who created a bot and when its
  token was last used, to about 5 minutes. Everyone who may manage the server
  sees both. They stay until the bot or the server is deleted; deleting the
  creator's account leaves the bot without their name. The creator's data
  export contains their bots with these times. A bot's program reads the
  messages of the channels its roles open to it, with their authors, and may
  store them outside the server. Your privacy text should say so.
- **Webhooks:** who may manage a server can create webhooks for its text
  channels, addresses that another service posts messages to. The server
  stores who created a webhook and when, and everyone who may manage the
  server sees both. They stay until the webhook, its channel or the server is
  deleted; deleting the creator's account leaves the webhook without their
  name. The creator's data export contains their webhooks. The IP address of a
  service that posts is counted in Redis for up to a minute, against too many
  requests, and not stored in the database. The server's log names the
  webhook and the result of each request, not its text or address. A proxy of
  your own in front with access logs writes the address to them.
- **The Impressum itself** comes from the `GELABBER_OPERATOR_*` values in
  `.env`, not from a file. Without name, street, city and email it is not
  published.

**Your privacy text** has to say how long account data is kept. By default
an account stays until its owner or an operator deletes it. A person who
deletes their own account can restore it for 14 days
(`API_ACCOUNT_DELETION_GRACE_DAYS`, `0` deletes at once); only then is it
removed. They choose whether their messages stay for the others without
their name or are deleted, and in a direct message the other person keeps
their own messages. A text that promises everything is deleted at once is
wrong from v0.22 on; name the period and both choices. With
`API_ACCOUNT_RETENTION_DAYS` set in `.env`, an account nobody signed in to or
used for that many days is deleted, after warning mails 30 and 7 days before
(without account mail, operators see it in Betrieb instead). Name the period
in `privacy.*.html`, and change the text when you change the setting. More in
`deploy/README.md` ("Account data").

The pages are built only at start: after changing a file, run
`docker compose restart web` (a changed value in `.env` needs
`docker compose up -d web` instead), then check
`docker compose logs web` for the lines of `50-gelabber-public-pages.sh`.
More in `deploy/README.md` ("Public pages").
