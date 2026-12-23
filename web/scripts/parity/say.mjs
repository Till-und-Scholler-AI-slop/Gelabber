// Posts or deletes a message as a fixture user, for scenes whose actions
// need someone else to write (new-message toasts). Both shot tools delete
// what a scene posted once its screenshot is taken, so the fixture stays
// as seeded.
// Run in web/:
//   node scripts/parity/say.mjs post <user> <channel-key> <text>   → prints the id
//   node scripts/parity/say.mjs delete <user> <message-id>
//   node scripts/parity/say.mjs revoke-unused <user> <server-key>   (invites a dialog made)
//   node scripts/parity/say.mjs theme <user> <preset-id|theme JSON>  (reset.mjs undoes it)
//   node scripts/parity/say.mjs accent <user> <server-key> <colour>  (the server's accent colour;
//                                                  reset.mjs undoes it)
//   node scripts/parity/say.mjs unmute <user> <channel-key|server-key>  (notification settings)
//   node scripts/parity/say.mjs invite-code <user> <server-key>  → the seeded invite's code
//   node scripts/parity/say.mjs oidc-pending   → the token of a first Google sign-in's name step
//   node scripts/parity/say.mjs oidc-link <user> [nopassword]  (Google connected; reset.mjs undoes it)
//   node scripts/parity/say.mjs export <user> ready   (a ready data export; reset.mjs undoes it)
//   node scripts/parity/say.mjs friends <user> <user,…>   (friends since 1.11.2026; reset.mjs undoes it)
//   node scripts/parity/say.mjs badges <user>   (operator badge, a five-year-old account; reset.mjs undoes it)
//   node scripts/parity/say.mjs emoji <user> <server-key> <name>   (files/<name>.png becomes
//                                                  the server's own emoji; reset.mjs undoes it)
//   node scripts/parity/say.mjs bot <user> <server-key> <name> <text>   (a bot with a fixed date that
//                                                  says the text in #musik; reset.mjs undoes it)
//   node scripts/parity/say.mjs webhook <user> <channel-key> <name> <text>   (a webhook with a
//                                                  fixed date that says the text; reset.mjs undoes it)
//   node scripts/parity/say.mjs profile <user> <JSON>   (PATCH /me, e.g. a frame and an accent
//                                                  colour; reset.mjs undoes the card's look)
//   node scripts/parity/say.mjs folder <user> <server-key,…> <colour> <name>   (a folder on the
//                                                  user's rail; reset.mjs undoes it)
//   node scripts/parity/say.mjs event <user> <server-key> <user,…> <title>   (an event in Sofa in
//                                                  eight days, with who is going; reset.mjs undoes it)
//   node scripts/parity/say.mjs posts-unread <user>   (the replies after the user's own in the
//                                                  forum's posts; reset.mjs undoes it)
// <channel-key> is "dm" or a channel name of fixture.json; "{lena}" (any
// user key) in the text becomes that user's mention token, and ":party:" (any
// of Wohnzimmer's own emoji) its emoji token.
/* global process, console, crypto, fetch, URL, setTimeout */
import { execFileSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { join } from "node:path";

const here = new URL(".", import.meta.url).pathname;
const fixture = JSON.parse(await readFile(join(here, "fixture.json"), "utf8"));
const [command, who, target, ...words] = process.argv.slice(2);

// Sign-in with Google, written straight into the database: the parity stack
// has a client id but never talks to Google.
if (command === "oidc-pending" || command === "oidc-link") {
  const psql = (
    process.env.GELABBER_PARITY_PSQL ??
    "docker exec -i gnative-pg psql -q -U gelabber -d gelabber -v ON_ERROR_STOP=1"
  ).split(" ");
  const run = (sql) =>
    execFileSync(psql[0], psql.slice(1), {
      input: sql,
      stdio: ["pipe", "inherit", "inherit"],
    });
  if (command === "oidc-pending") {
    // A new person's verified answer waiting for its name (/sign-in/name#token=…).
    const token = "0123456789abcdef".repeat(4);
    const hash = `sha256(convert_to('${token}', 'UTF8'))`;
    run(`
delete from oidc_results where code_hash = ${hash};
insert into oidc_results (code_hash, provider, subject, email, email_verified, name_hint,
                          purpose, binding_hash, signup, expires_at)
values (${hash}, 'google', 'parity-neu', 'neu@example.test', true, 'Nora Neu',
        'sign_in', sha256(convert_to('parity', 'UTF8')), true, now() + interval '30 minutes');
`);
    console.log(token);
  } else {
    const linked = fixture.users[who];
    if (!linked || (target !== undefined && target !== "nopassword"))
      throw new Error("usage: say.mjs oidc-link <user> [nopassword]");
    if (!/^[0-9a-f-]{36}$/.test(linked.id))
      throw new Error(`not a uuid: ${linked.id}`);
    run(`
insert into user_identities (provider, subject, user_id, email)
values ('google', 'parity-${who}', '${linked.id}', '${linked.email}')
on conflict do nothing;
`);
    // "nopassword": Google only. The shot tools still sign in with the
    // password, so the hash goes once that sign-in has made its session.
    if (target === "nopassword")
      run(`
create or replace function parity_drop_password() returns trigger language plpgsql as $$
begin
  update users set password_hash = null where id = new.user_id;
  return new;
end $$;
set client_min_messages = warning;
drop trigger if exists parity_drop_password on sessions;
create trigger parity_drop_password after insert on sessions for each row
when (new.user_id = '${linked.id}') execute function parity_drop_password();
`);
  }
  process.exit(0);
}

// A finished data export, written straight into the database: no worker
// builds it, so the archive key names no object. It is older than a day, so
// the row offers a new one and names no time of day.
if (command === "export") {
  const owner = fixture.users[who];
  if (!owner || target !== "ready" || words.length)
    throw new Error("usage: say.mjs export <user> ready");
  if (!/^[0-9a-f-]{36}$/.test(owner.id))
    throw new Error(`not a uuid: ${owner.id}`);
  const psql = (
    process.env.GELABBER_PARITY_PSQL ??
    "docker exec -i gnative-pg psql -q -U gelabber -d gelabber -v ON_ERROR_STOP=1"
  ).split(" ");
  execFileSync(psql[0], psql.slice(1), {
    input: `
delete from account_exports where user_id = '${owner.id}';
insert into account_exports (user_id, state, requested_at, attempts, finished_at, expires_at,
                             object_key, size_bytes)
values ('${owner.id}', 'ready', now() - interval '2 days', 1, now() - interval '2 days',
        '2036-11-18 12:00:00+00', 'exports/${owner.id}/parity.zip', 48234496);
`,
    stdio: ["pipe", "inherit", "inherit"],
  });
  process.exit(0);
}

// Friendships, written straight into the database with a fixed date: the
// fixture has none, and asking and accepting would leave notices behind.
if (command === "friends") {
  const one = fixture.users[who];
  const others = (target ?? "").split(",").map((name) => fixture.users[name]);
  if (
    !one ||
    others.length === 0 ||
    others.some((other) => !other) ||
    words.length
  )
    throw new Error("usage: say.mjs friends <user> <user,…>");
  const rows = others.map((other) => {
    const [low, high] = [one.id, other.id].sort();
    for (const id of [low, high])
      if (!/^[0-9a-f-]{36}$/.test(id)) throw new Error(`not a uuid: ${id}`);
    return `('${low}', '${high}', '2026-11-01 12:00:00+00')`;
  });
  const psql = (
    process.env.GELABBER_PARITY_PSQL ??
    "docker exec -i gnative-pg psql -q -U gelabber -d gelabber -v ON_ERROR_STOP=1"
  ).split(" ");
  execFileSync(psql[0], psql.slice(1), {
    input: `insert into friendships (user_low, user_high, created_at) values ${rows.join(", ")}
on conflict do nothing;`,
    stdio: ["pipe", "inherit", "inherit"],
  });
  process.exit(0);
}

// Every badge on the card (GEL-106): the account is over five years old and,
// for the operator lena, the operator badge is on.
if (command === "badges") {
  const owner = fixture.users[who];
  if (!owner || target !== undefined)
    throw new Error("usage: say.mjs badges <user>");
  if (!/^[0-9a-f-]{36}$/.test(owner.id))
    throw new Error(`not a uuid: ${owner.id}`);
  const psql = (
    process.env.GELABBER_PARITY_PSQL ??
    "docker exec -i gnative-pg psql -q -U gelabber -d gelabber -v ON_ERROR_STOP=1"
  ).split(" ");
  execFileSync(psql[0], psql.slice(1), {
    input: `
update users set created_at = '2020-03-04 12:00:00+00' where id = '${owner.id}';
insert into operator_preferences (user_id, profile_badge) values ('${owner.id}', true)
on conflict (user_id) do update set profile_badge = true;
`,
    stdio: ["pipe", "inherit", "inherit"],
  });
  process.exit(0);
}

// Unread replies in the forum: the read position goes back to the user's own
// newest message.
if (command === "posts-unread") {
  const reader = fixture.users[who];
  if (!reader || target !== undefined)
    throw new Error("usage: say.mjs posts-unread <user>");
  const quoted = (id) => {
    if (!/^[0-9a-f-]{36}$/.test(id)) throw new Error(`not a uuid: ${id}`);
    return `'${id}'`;
  };
  const posts = Object.values(fixture.servers.evening.posts)
    .map(quoted)
    .join(", ");
  const psql = (
    process.env.GELABBER_PARITY_PSQL ??
    "docker exec -i gnative-pg psql -q -U gelabber -d gelabber -v ON_ERROR_STOP=1"
  ).split(" ");
  execFileSync(psql[0], psql.slice(1), {
    input: `
update channel_read_state r set message_id = m.id, message_at = m.created_at, created_order = m.created_order
from (select distinct on (channel_id) channel_id, id, created_at, created_order from messages
      where author_id = ${quoted(reader.id)} and channel_id in (${posts})
      order by channel_id, created_order desc) m
where r.user_id = ${quoted(reader.id)} and r.channel_id = m.channel_id;
`,
    stdio: ["pipe", "inherit", "inherit"],
  });
  process.exit(0);
}

const user = fixture.users[who];
const COMMANDS = [
  "post",
  "delete",
  "revoke-unused",
  "theme",
  "accent",
  "profile",
  "unmute",
  "invite-code",
  "emoji",
  "bot",
  "webhook",
  "folder",
  "event",
];
if (!user || !COMMANDS.includes(command) || !target)
  throw new Error(`usage: say.mjs ${COMMANDS.join("|")} <user> …`);

const cookies = new Map();
let csrf = null;
async function call(method, path, body) {
  const headers = { Accept: "application/json" };
  if (cookies.size)
    headers.Cookie = [...cookies].map(([k, v]) => `${k}=${v}`).join("; ");
  const raw = body instanceof Uint8Array;
  if (body !== undefined)
    headers["Content-Type"] = raw ? "image/png" : "application/json";
  if (method !== "GET" && csrf) headers["X-CSRF-Token"] = csrf;
  const res = await fetch(`${fixture.base}/api${path}`, {
    method,
    headers,
    body: body === undefined || raw ? body : JSON.stringify(body),
  });
  for (const line of res.headers.getSetCookie()) {
    const [pair] = line.split(";");
    const at = pair.indexOf("=");
    cookies.set(pair.slice(0, at), pair.slice(at + 1));
  }
  const text = await res.text();
  if (!res.ok) throw new Error(`${method} ${path} → ${res.status} ${text}`);
  return text ? JSON.parse(text) : null;
}

async function signIn({ email }) {
  cookies.clear();
  csrf = null;
  csrf = (await call("GET", "/auth/session")).csrf_token;
  await call("POST", "/auth/login", { email, password: fixture.password });
  csrf = (await call("GET", "/auth/session")).csrf_token;
}
await signIn(user);

if (command === "post") {
  const channel =
    target === "dm" ? fixture.dm : fixture.servers.home.channels[target];
  if (!channel) throw new Error(`unknown channel ${target}`);
  // A leading "image=<file>" attaches web/public/images/living-room/<file>,
  // "file=<file>" the text file scripts/parity/files/<file>, and "spoiler="
  // before either marks the file as a spoiler (GEL-112). A leading
  // "ghost=<emoji>" reacts with it and then deletes the row in the database,
  // without an event: open clients keep showing a message the server no
  // longer has, so whatever they write to it fails. A leading "react=<emoji>"
  // leaves the writer's reaction on the message.
  const attachment_ids = [];
  const own = /:\w+:/.test(words.join(" "))
    ? (await call("GET", `/servers/${fixture.servers.home.id}`)).emoji
    : [];
  let text = own.reduce(
    (all, { id, name }) => all.replaceAll(`:${name}:`, `<:${name}:${id}>`),
    words.join(" "),
  );
  let ghost = null;
  let reaction = null;
  if (text.startsWith("react=")) {
    const [spec, ...rest] = text.split(" ");
    reaction = spec.slice("react=".length);
    text = rest.join(" ");
  }
  if (text.startsWith("ghost=")) {
    const [spec, ...rest] = text.split(" ");
    ghost = spec.slice("ghost=".length);
    text = rest.join(" ");
  }
  const spoiler = text.startsWith("spoiler=");
  if (spoiler) text = text.slice("spoiler=".length);
  if (text.startsWith("image=") || text.startsWith("file=")) {
    const [file, ...rest] = text.split(" ");
    text = rest.join(" ");
    const image = file.startsWith("image=");
    const filename = file.slice(file.indexOf("=") + 1);
    const data = await readFile(
      image
        ? join(here, "../../public/images/living-room", filename)
        : join(here, "files", filename),
    );
    const presigned = await call("POST", `/channels/${channel}/attachments`, {
      filename,
      content_type: image ? "image/png" : "text/plain",
      size: data.length,
    });
    const url = presigned.upload_url.startsWith("/")
      ? `${fixture.base}${presigned.upload_url}`
      : presigned.upload_url;
    const headers = { ...presigned.headers };
    if (presigned.upload_url.startsWith("/")) {
      headers.Cookie = [...cookies].map(([k, v]) => `${k}=${v}`).join("; ");
      headers["X-CSRF-Token"] = csrf;
    }
    const put = await fetch(url, { method: "PUT", headers, body: data });
    if (!put.ok) throw new Error(`upload → ${put.status} ${await put.text()}`);
    attachment_ids.push(presigned.id);
  }
  const content = text.replace(
    /\{(\w+)\}/g,
    (_, key) => `<@${fixture.users[key].id}>`,
  );
  const message = await call("POST", `/channels/${channel}/messages`, {
    content,
    ...(attachment_ids.length ? { attachment_ids } : {}),
    ...(spoiler ? { attachment_spoilers: { [attachment_ids[0]]: true } } : {}),
  });
  if (reaction)
    await call(
      "PUT",
      `/messages/${message.id}/reactions/${encodeURIComponent(reaction)}`,
    );
  if (ghost) {
    await call(
      "PUT",
      `/messages/${message.id}/reactions/${encodeURIComponent(ghost)}`,
    );
    // Time for the open clients to show the reaction first.
    await new Promise((resolve) => setTimeout(resolve, 1000));
    if (!/^[0-9a-f-]{36}$/.test(message.id))
      throw new Error(`not a uuid: ${message.id}`);
    const psql = (
      process.env.GELABBER_PARITY_PSQL ??
      "docker exec -i gnative-pg psql -q -U gelabber -d gelabber -v ON_ERROR_STOP=1"
    ).split(" ");
    execFileSync(psql[0], psql.slice(1), {
      input: `delete from messages where id = '${message.id}';`,
      stdio: ["pipe", "inherit", "inherit"],
    });
  }
  console.log(message.id);
} else if (command === "revoke-unused") {
  // Invite links a scene's dialog made: never used, made by this user.
  const server = fixture.servers[target]?.id;
  if (!server) throw new Error(`unknown server ${target}`);
  for (const invite of await call("GET", `/servers/${server}/invites`))
    if (invite.uses === 0 && invite.created_by === user.id)
      await call("DELETE", `/invites/${encodeURIComponent(invite.code)}`);
} else if (command === "invite-code") {
  // The server's oldest invite: the one seed.mjs made.
  const server = fixture.servers[target]?.id;
  if (!server) throw new Error(`unknown server ${target}`);
  const invites = await call("GET", `/servers/${server}/invites`);
  invites.sort((a, b) => a.created_at.localeCompare(b.created_at));
  if (!invites[0]) throw new Error(`no invite on ${target}`);
  console.log(invites[0].code);
} else if (command === "emoji") {
  const server = fixture.servers[target]?.id;
  if (!server) throw new Error(`unknown server ${target}`);
  const [name] = words;
  const picture = await readFile(join(here, "files", `${name}.png`));
  await call(
    "POST",
    `/servers/${server}/emoji?name=${name}`,
    new Uint8Array(picture),
  );
} else if (command === "bot") {
  const server = fixture.servers[target]?.id;
  if (!server) throw new Error(`unknown server ${target}`);
  const [name, ...text] = words;
  const bot = await call("POST", `/servers/${server}/bots`, { name });
  const said = await fetch(
    `${fixture.base}/api/channels/${fixture.servers.home.channels.musik}/messages`,
    {
      method: "POST",
      headers: { Authorization: `Bot ${bot.token}`, "Content-Type": "application/json" },
      body: JSON.stringify({ content: text.join(" "), nonce: crypto.randomUUID() }),
    },
  );
  if (!said.ok) throw new Error(`the bot's message → ${said.status} ${await said.text()}`);
  if (!/^[0-9a-f-]{36}$/.test(bot.user_id)) throw new Error(`not a uuid: ${bot.user_id}`);
  const psql = (process.env.GELABBER_PARITY_PSQL ??
    "docker exec -i gnative-pg psql -q -U gelabber -d gelabber -v ON_ERROR_STOP=1").split(" ");
  execFileSync(psql[0], psql.slice(1), {
    input: `
update users set created_at = '2026-11-01 12:00:00+00' where id = '${bot.user_id}';
update bot_tokens set last_used_at = '2026-11-02 12:00:00+00' where bot_id = '${bot.user_id}';
`,
    stdio: ["pipe", "inherit", "inherit"],
  });
} else if (command === "webhook") {
  const channel = fixture.servers.home.channels[target];
  if (!channel) throw new Error(`unknown channel ${target}`);
  const [name, ...text] = words;
  const webhook = await call("POST", `/channels/${channel}/webhooks`, { name });
  const said = await fetch(`${fixture.base}/api/webhooks/${webhook.id}/${webhook.token}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ content: text.join(" ") }),
  });
  if (!said.ok) throw new Error(`the webhook's message → ${said.status} ${await said.text()}`);
  if (!/^[0-9a-f-]{36}$/.test(webhook.id)) throw new Error(`not a uuid: ${webhook.id}`);
  const psql = (process.env.GELABBER_PARITY_PSQL ??
    "docker exec -i gnative-pg psql -q -U gelabber -d gelabber -v ON_ERROR_STOP=1").split(" ");
  execFileSync(psql[0], psql.slice(1), {
    input: `
update webhooks set created_at = '2026-11-01 12:00:00+00', token_end = 'Ab12' where id = '${webhook.id}';
`,
    stdio: ["pipe", "inherit", "inherit"],
  });
} else if (command === "theme") {
  // A built-in id, or a whole custom theme (theme/model.ts ThemeDefinition)
  // that becomes the active one.
  const doc = await call("GET", "/me/themes/v2");
  const spec = [target, ...words].join(" ");
  if (spec.startsWith("{")) {
    const theme = JSON.parse(spec);
    doc.customThemes = [
      ...doc.customThemes.filter((t) => t.id !== theme.id),
      theme,
    ];
    doc.active = theme.id;
  } else {
    doc.active = spec;
  }
  await call("PUT", "/me/themes/v2", doc);
} else if (command === "accent") {
  const server = fixture.servers[target]?.id;
  if (!server) throw new Error(`unknown server ${target}`);
  await call("PATCH", `/servers/${server}`, { accent: words[0] });
} else if (command === "profile") {
  await call("PATCH", "/me", JSON.parse([target, ...words].join(" ")));
} else if (command === "folder") {
  const servers = target.split(",").map((key) => {
    const server = fixture.servers[key]?.id;
    if (!server) throw new Error(`unknown server ${key}`);
    return server;
  });
  const [color, ...name] = words;
  const id = "00000000-0000-4000-8000-000000000192";
  await call("PUT", "/users/me/rail", {
    items: [{ folder: { id, name: name.join(" "), color, servers } }],
  });
} else if (command === "event") {
  const server = fixture.servers[target];
  const [names, ...title] = words;
  const going = (names ?? "").split(",").map((name) => fixture.users[name]);
  if (
    !server?.channels?.Sofa ||
    going.some((person) => !person) ||
    !title.length
  )
    throw new Error(
      "usage: say.mjs event <user> <server-key> <user,…> <title>",
    );
  const day = new Date(Date.now() + 8 * 86_400_000).toISOString().slice(0, 10);
  const event = await call("POST", `/servers/${server.id}/events`, {
    title: title.join(" "),
    description:
      "Wir schauen den Film zusammen, danach stimmen wir über den nächsten ab.",
    channel_id: server.channels.Sofa,
    starts_at: `${day}T18:00:00Z`,
    ends_at: `${day}T20:30:00Z`,
  });
  for (const person of going) {
    await signIn(person);
    await call("PUT", `/events/${event.id}/going`);
  }
} else if (command === "unmute") {
  // Back to inheriting: no level of its own, not muted.
  const server = fixture.servers[target]?.id;
  const channel =
    target === "dm" ? fixture.dm : fixture.servers.home.channels[target];
  if (!server && !channel)
    throw new Error(`unknown channel or server ${target}`);
  const scope = server ? `/servers/${server}` : `/channels/${channel}`;
  await call("PUT", `${scope}/notification-settings`, {
    level: null,
    muted: false,
  });
} else {
  // A ghost (post ghost=…) is gone already.
  try {
    await call("DELETE", `/messages/${target}`);
  } catch (error) {
    if (!String(error.message).includes("→ 404")) throw error;
  }
}
