# Webhook API, version 1

A webhook is an address that another service posts messages to, into one text
channel (GEL-337, v0.32). This page lists what services can rely on.
Everything on it stays as it is in version 1. A change that breaks a service
gets a new version of this page, and version 1 keeps working in the server's
next minor version.

A webhook only posts. A program that also reads, reacts or edits is a bot:
see `bot-api.md`.

## Create a webhook

Open "Edit channel" › Integrations, or the server's settings › Integrations.
Whoever has "Manage server" creates up to 10 webhooks per channel and 50 per
server there, and sets their name and picture. The address shows once. If you
lose it, make a new one: the old address stops working at once.

The address is a password. Whoever has it posts in the channel, also after
the person who created the webhook left. Make a new address when someone who
knows it leaves.

## Post a message

```sh
curl "https://gelabber.example.org/api/webhooks/$ID/$TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"content": "Build **1.4.2** is done.", "username": "Build"}'
```

| Field | Meaning |
|---|---|
| `content` | the text, 1 to 2000 characters, with the formatting of any message |
| `username` | optional: the name for this message, 1 to 32 characters. Without it the message has the webhook's name |

- No cookie, no CSRF token, no other header. Send the body as JSON in UTF-8.
- Every other field is ignored. There are no files, embeds or pictures per
  message.
- The answer is `201` with the message's id: `{"id": "<uuid>"}`.
- The message has the label "Webhook", whatever its name is.
- A message cannot be changed through the address. Whoever has "Manage
  messages" can delete it.

Two requests make two messages. After a lost answer the service cannot find
out whether the message was posted.

## Mentions

`<@id>` mentions one person. `@everyone`, `@here` and roles stay plain text
until someone turns on "Allow mentions" in the webhook's settings. Only who
may mention everyone in the server can turn it on.

## Errors

An error answers with its status and `{"error": "<code>", "message": "…"}`.
`message` is in English and says what to change.

| Status | Code | Reason |
|---|---|---|
| `400` | `bad_request` | the body is not such an object, `content` is missing or empty, `username` is no valid name, or the text mentions too many people |
| `403` | `server_blocked` | the operator blocked the server |
| `404` | `not_found` | the address is wrong, was replaced, or its webhook was deleted |
| `413` | `too_large` | `content` is longer than 2000 characters, or the body is over 64 KiB |
| `429` | `rate_limited` | too many requests: wait as many seconds as the header `Retry-After` says |

Stop after a `404`: the address does not come back.

## Rate limits

| Limit | Value |
|---|---|
| messages of one webhook | 30 a minute |
| requests from one IP address, to all webhooks together | 60 a minute |
