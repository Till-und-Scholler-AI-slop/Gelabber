# Bot API, version 1

A bot is an account of one server that a program uses with a token (GEL-292,
v0.32). This page lists what programs can rely on. Everything on it stays as
it is in version 1. A change that breaks a program gets a new version of this
page, and version 1 keeps working in the server's next minor version.

New keys, new gateway frames and new error codes can appear at any time:
ignore the ones you do not know. An answer can hold more than this page
names. What is not named here is not guaranteed. The full shapes are in
`protocol-rest-auth.md` and `protocol-gateway.md`.

## Create a bot

Open the server's settings › Bots. Whoever has "Manage server" creates up to
10 bots per server there and sets their name, picture and roles. The token
shows once. If you lose it, make a new one: the old one stops working at
once, and its gateway connections close.

A token is a password. Whoever has it reads and writes as the bot. It does
not run out, and it keeps working when the person who created the bot loses
their rights or leaves. Make a new token when someone who knows it leaves.

## Sign in

Send the token with every request and with the gateway's upgrade:

```
Authorization: Bot <token>
```

- No cookie, no CSRF token, no sign-in. A request with a token and a session
  cookie answers `400 bad_request`.
- An unknown, replaced or deleted token answers `401 unauthenticated`.
- A route that is not on this page answers `403 forbidden`.

## What a bot reaches

A bot is a member of its server and of no other. Its roles decide what it
sees and does there, as for any member, with the channel's access lists. A
new bot has no role: it sees the open channels and holds what "All members"
holds. A channel it does not see answers `404 not_found`, as an unknown one.

A bot has no direct messages, friends, calls, presence, uploads or invites,
and it changes no settings. It has no access to a server's events,
whiteboard and statistics, and gets no gateway frames about them.

A notification has no room for the label "Bot", so it puts the word before
the bot's name: "Bot Weather".

## REST

| Request | What it does | Needs |
|---|---|---|
| `GET /api/servers` | the bot's server, as a list of one | — |
| `GET /api/servers/{id}` | the server with its `channels`, `roles` and `members` | — |
| `GET /api/channels/{id}/messages` | history, oldest first: `{messages, has_more}`. `limit` 1–100 (50), and `before` or `after` with a message's id | `read_history` for messages from before the bot joined |
| `POST /api/channels/{id}/messages` | sends `{content, reply_to?, reply_mention?, nonce?}`, answers `201` with the message | `send_messages` |
| `PATCH /api/messages/{id}` | changes the bot's own message: `{content}` | — |
| `DELETE /api/messages/{id}` | deletes the bot's own message, never someone else's; `204` | — |
| `PUT /api/messages/{id}/reactions/{emoji}` | adds a reaction; `{emoji}` is URL-encoded | `add_reactions` |
| `DELETE /api/messages/{id}/reactions/{emoji}` | takes the bot's reaction back | — |
| `GET /api/channels/{id}/pins` | the pinned messages | — |
| `PUT`, `DELETE /api/channels/{id}/pins/{message_id}` | pins, unpins | `pin_messages` or `manage_messages` |

- `content` has 1 to 2000 characters. A person is mentioned with `<@id>`.
- `nonce` is a UUID you choose per message. Send the same one again after a
  lost answer, and the message is not posted twice.
- A message has at least `id`, `channel_id`, `author` (`id`, `name`,
  `avatar_url`), `content`, `created_at`, `edited_at`, `reactions` and
  `mentions`. `author.bot` is `true` for a bot and
  missing otherwise, `author.webhook` likewise for a webhook
  (`webhook-api.md`), whose `author.bot` is `true` as well.
- A member has at least `user_id`, `name`, `role`, `role_ids` and `bot`.
- The bot's own id is the `author.id` of a message it sent.
- `attachments` lists a message's files. Their contents are not open to bots.

An error answers with its status and `{"error": "<code>", "message": "…"}`,
`422 validation_failed` also with `fields`.

### Forums and media channels

A forum (`kind` `forum`) and a media channel (`kind` `media`) hold posts. A
post is a channel of its own with the `kind` `post`, and its replies are the
messages of that channel. All three stay hidden from a program that does not
say that it knows them. Send this header with every request, and open
the gateway at `/ws?knows=forums`:

```
X-Gelabber-Knows: forums
```

- Without the header, `GET /api/servers/{id}` leaves out forums and media
  channels, and a channel route answers `404 not_found` for a forum, a media
  channel or a post.
- With the header, a bot reads and writes the messages of a post like those
  of any channel, as long as it sees the forum. A bot cannot open, list or
  change posts: it needs the post's id, for example from a link.
- A message to the forum or media channel itself answers `403 forbidden`.
  Write in one of its posts instead.
- A message to a closed post answers `409 post_closed`.

## Gateway

Open a WebSocket to `/ws` with the same `Authorization` header. Each message is one JSON
object, `op` says which.

You send:

| Frame | Meaning |
|---|---|
| `{"op":"s","s":"<server>","c":"<channel>"}` | subscribe to a channel's messages; without `c` to the server's own events |
| `{"op":"u","s":"<server>","c":"<channel>"}` | unsubscribe |
| `{"op":"h"}` | heartbeat, every 15 seconds and as the answer to the server's |

Every other frame answers `{"op":"err","e":"forbidden"}`. After 30 seconds
without a frame from you the server closes the connection.

You receive:

| Frame | Meaning |
|---|---|
| `{"op":"ok","s":…,"c":…,"n":…,"ep":…}` | subscribed. `n` is the last event's number, `ep` the counter it belongs to |
| `{"op":"e","t":"c","s":…,"c":…,"n":…,"i":…,"d":…}` | an event: `t` is `c` (new), `e` (changed) or `d` (deleted), `i` the message's id, `d` the message (missing when deleted) |
| `{"op":"pin","s":…,"c":…,"m":…,"on":…}` | message `m` was pinned or unpinned |
| `{"op":"gap","s":…,"c":…}` | events were missed: read the history again |
| `{"op":"resync"}` | subscribe again to everything |
| `{"op":"err","e":…}` | a frame was refused, `not_found` for a channel the bot does not see |
| `{"op":"h"}` | heartbeat, answer it |

The bot's own messages come as events too: skip those with its `author.id`.
After a reconnect, subscribe with the last `n` and `ep` you saw to get what
you missed, or a `gap`.

| Close code | Reason | What to do |
|---|---|---|
| `4401` | `signed_out`: the token was replaced | use the new token |
| `4401` | `deleted`: the bot was deleted | stop |
| `4429` | `too_many_connections`: more than 16 at once | close some, wait 30 seconds |
| other | restart or a lost connection | connect again, waiting longer each time |

## Rate limits

Each bot has limits of its own, apart from those of the people in the
server. The numbers are the same as a person's:

| Limit | Default |
|---|---|
| changing requests (everything but `GET`), together | 180 a minute |
| of these, messages sent | 60 a minute |
| gateway frames sent, per connection | 1200 a minute |

Past a limit a request answers `429 rate_limited` with the header
`Retry-After` in seconds. Gateway frames past it wait and none is lost. An
operator can set other numbers (`API_RATE_API_PER_MIN`,
`API_RATE_MSG_PER_MIN`, `API_RATE_WS_FRAMES_PER_MIN`); they apply to people
and bots alike.

## Example

```sh
curl https://gelabber.example.org/api/channels/$CHANNEL/messages \
  -H "Authorization: Bot $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"content": "Tomorrow will be sunny."}'
```
