// Seeds a fresh local stack with the fixed data both clients are compared on
// (desktop/parity): people, two servers, channels, messages, a DM, and
// roles with a channel limited to them, and, when the API runs with
// API_OPERATOR_EMAILS=lena@example.test (desktop/README.md "Native app"), beta
// invitations, a report and feedback for the "Betrieb" and feedback scenes. The directory
// "Entdecken" needs API_DIRECTORY=true: listings by Ada, Mira, Tom, Jonas and
// Lena, and Kai's request to join Lena's Wohnzimmer.
// Run in web/: node scripts/parity/seed.mjs [base-url] [out.json]
// The base URL is the web origin (Vite proxies /api), default 127.0.0.1:5180.
// Start that Vite with GELABBER_DEV_PUBLIC_PAGES=scripts/parity/public-pages.json:
// the sign-in scenes show the legal links of all three pages.
/* global process, console, crypto, fetch, URL */
import { readFile, writeFile } from "node:fs/promises";

const BASE = process.argv[2] ?? "http://127.0.0.1:5180";
const OUT = process.argv[3] ?? "scripts/parity/fixture.json";
const PASSWORD = "parity-pass-123";

const PEOPLE = [
  ["lena", "Lena"],
  ["jonas", "Jonas"],
  ["mira", "Mira"],
  ["tom", "Tom"],
  ["ada", "Ada"],
  ["kai", "Kai"],
];

class Client {
  constructor(name) {
    this.name = name;
    this.cookies = new Map();
    this.csrf = null;
  }

  async call(method, path, body) {
    const headers = { Accept: "application/json" };
    if (this.cookies.size)
      headers.Cookie = [...this.cookies]
        .map(([k, v]) => `${k}=${v}`)
        .join("; ");
    if (body !== undefined) headers["Content-Type"] = "application/json";
    if (method !== "GET" && this.csrf) headers["X-CSRF-Token"] = this.csrf;
    const res = await fetch(`${BASE}/api${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      redirect: "manual",
    });
    for (const line of res.headers.getSetCookie()) {
      const [pair] = line.split(";");
      const at = pair.indexOf("=");
      this.cookies.set(pair.slice(0, at), pair.slice(at + 1));
    }
    const text = await res.text();
    const data = text ? JSON.parse(text) : null;
    if (!res.ok)
      throw new Error(
        `${this.name}: ${method} ${path} → ${res.status} ${text}`,
      );
    return data;
  }

  async refreshCsrf() {
    const session = await this.call("GET", "/auth/session");
    this.csrf = session.csrf_token;
    return session;
  }

  async signIn(handle, name) {
    await this.refreshCsrf();
    const email = `${handle}@example.test`;
    try {
      await this.call("POST", "/auth/register", {
        email,
        password: PASSWORD,
        name,
        username: handle,
      });
    } catch (error) {
      // Seeded before: the address or the username is taken.
      if (!/ (409|422) /.test(String(error))) throw error;
      await this.call("POST", "/auth/login", { email, password: PASSWORD });
    }
    const session = await this.refreshCsrf();
    this.user = session.user;
    return this;
  }
}

const say = (client, channel, content, extra = {}) =>
  client.call("POST", `/channels/${channel}/messages`, { content, ...extra });

/** Uploads a file for a message of `client` in `channel`; its id. */
async function upload(client, channel, path, content_type) {
  const data = await readFile(new URL(path, import.meta.url));
  const file = await client.call("POST", `/channels/${channel}/attachments`, {
    filename: path.split("/").pop(),
    content_type,
    size: data.length,
  });
  const own = file.upload_url.startsWith("/");
  const put = await fetch(own ? BASE + file.upload_url : file.upload_url, {
    method: "PUT",
    headers: {
      ...file.headers,
      ...(own && {
        Cookie: [...client.cookies].map(([k, v]) => `${k}=${v}`).join("; "),
        "X-CSRF-Token": client.csrf,
      }),
    },
    body: data,
  });
  if (!put.ok) throw new Error(`upload → ${put.status} ${await put.text()}`);
  return file.id;
}

const people = {};
for (const [handle, name] of PEOPLE)
  people[handle] = await new Client(name).signIn(handle, name);
const { lena, jonas, mira, tom, ada, kai } = people;

// The discover scenes need the directory (v0.10); without it the seed would
// stop halfway, so it stops here.
const directory = await lena.call("GET", "/directory");
if (!directory.enabled) {
  console.error(
    "error: the directory is off; run the parity stack's API with " +
      'API_DIRECTORY=true (desktop/README.md "Native app") and recreate the database',
  );
  process.exit(1);
}

const existing = await lena.call("GET", "/servers");
if (existing.some((s) => s.name === "Wohnzimmer")) {
  console.log("already seeded; recreate the database to seed again");
  process.exit(0);
}

// Wohnzimmer: Lena's server, everyone joins.
const home = await lena.call("POST", "/servers", { name: "Wohnzimmer" });
const homeDetail = await lena.call("GET", `/servers/${home.id}`);
// The scenes show the same history on every run: without a line per join.
await lena.call("PATCH", `/servers/${home.id}`, { system_channel_id: "" });
const general = homeDetail.channels.find((c) => c.kind === "text");
const textCat = await lena.call("POST", `/servers/${home.id}/categories`, {
  name: "Plaudern",
});
// A new server comes with a "Sprachkanäle" category; Sofa and Kino join it
// rather than a second category of the same name.
const voiceCat = homeDetail.categories.find((c) => c.name === "Sprachkanäle");
const games = await lena.call("POST", `/servers/${home.id}/channels`, {
  name: "spiele",
  kind: "text",
  category_id: textCat.id,
});
const music = await lena.call("POST", `/servers/${home.id}/channels`, {
  name: "musik",
  kind: "text",
  category_id: textCat.id,
});
const sofa = await lena.call("POST", `/servers/${home.id}/channels`, {
  name: "Sofa",
  kind: "voice",
  category_id: voiceCat.id,
});
const cinema = await lena.call("POST", `/servers/${home.id}/channels`, {
  name: "Kino",
  kind: "voice",
  category_id: voiceCat.id,
});
const invite = await lena.call("POST", `/servers/${home.id}/invites`, {});
for (const p of [jonas, mira, tom, ada])
  await p.call("POST", `/invites/${invite.code}/join`);

// Spieleabend: Jonas' server, Lena and Tom join.
const evening = await jonas.call("POST", "/servers", { name: "Spieleabend" });
await jonas.call("PATCH", `/servers/${evening.id}`, { system_channel_id: "" });
const eveningInvite = await jonas.call(
  "POST",
  `/servers/${evening.id}/invites`,
  {},
);
for (const p of [lena, tom])
  await p.call("POST", `/invites/${eveningInvite.code}/join`);

// allgemein: a conversation that shows grouping, markdown, a mention, a
// reply, a code block, emoji and reactions.
const g = general.id;
await say(jonas, g, "Hallo zusammen! 👋");
await say(jonas, g, "Wer ist heute Abend dabei?");
const plan = await say(mira, g, "Ich bin dabei. **Film oder Spiel?**");
await say(
  tom,
  g,
  `Spiel! Ich hätte Lust auf *Brettspiele* oder etwas Kooperatives.`,
);
await say(lena, g, `Klingt gut, @Jonas bringst du die Snacks mit?`);
await say(jonas, g, "Klar, ich bring Chips und Limo mit 🍿", {
  reply_to: plan.id,
});
const rules = await say(
  ada,
  g,
  "Ich habe die Regeln schon mal rausgesucht:\n> Jede Runde zieht jede Person zwei Karten.\n> Wer zuerst zehn Punkte hat, gewinnt.",
);
const code = await say(
  tom,
  g,
  "Für die Punkte habe ich ein kleines Skript:\n```\nfn punkte(karten: &[u8]) -> u32 {\n    karten.iter().map(|k| *k as u32).sum()\n}\n```",
);
await say(mira, g, "Perfekt, dann treffen wir uns um `20:00` im Sofa.");
await say(lena, g, "Bis später! 🎲");
await jonas.call(
  "PUT",
  `/messages/${code.id}/reactions/${encodeURIComponent("👍")}`,
);
await mira.call(
  "PUT",
  `/messages/${code.id}/reactions/${encodeURIComponent("👍")}`,
);
await lena.call(
  "PUT",
  `/messages/${code.id}/reactions/${encodeURIComponent("🎉")}`,
);
// Lena pins both, so her pin icon has no dot.
for (const message of [code, rules])
  await lena.call("PUT", `/channels/${g}/pins/${message.id}`);
for (const message of [plan, rules])
  await lena.call("PUT", `/me/bookmarks/${message.id}`, {});

await say(tom, games.id, "Neue Runde am Freitag?");
await say(ada, games.id, "Gerne, ab 19 Uhr.");
await say(jonas, music.id, "Hört ihr gerade was Gutes?");

// A DM from Jonas to Lena.
const dm = await jonas.call("POST", "/dms", { user_id: lena.user.id });
await say(jonas, dm.id, "Hey Lena, hast du die Fotos vom Wochenende noch?");
// Jonas and Lena are no friends, so his DM is a message request (#563);
// Lena accepts it, and it is the ordinary DM the scenes show.
await lena.call("POST", `/dms/${dm.id}/accept`);
await say(lena, dm.id, "Ja, ich schicke sie dir heute Abend.");

// Lena has read allgemein only, so the sidebar shows spiele and musik as
// unread.
await lena.call("PUT", `/channels/${g}/read`, {});

// Polls (v0.23), in Spieleabend's allgemein: one that ended with its result
// line and one that runs (reset.mjs keeps it running). Everyone has read
// them, so no other scene shows that server as unread.
const eveningDetail = await jonas.call("GET", `/servers/${evening.id}`);
const polls = eveningDetail.channels.find((c) => c.kind === "text").id;
await jonas.call("PATCH", `/servers/${evening.id}`, {
  welcome_text: [
    "# Willkommen beim Spieleabend",
    `Wir spielen **jeden Freitag ab 20 Uhr**. Was gespielt wird, stimmen wir in <#${polls}> ab.`,
    "",
    "## So läuft es",
    "1. Bis Donnerstag abstimmen",
    "2. Freitag *pünktlich* in den Sprachkanal kommen",
    "3. Das Spiel vorher installieren und [die Regeln](https://example.org/regeln) lesen",
    "",
    "## Was wir spielen",
    "- Koop-Spiele zu viert",
    "- Brettspiele am virtuellen Tisch",
    "- Quizrunden, wenn jemand Fragen vorbereitet",
    "",
    "## Damit es Spaß macht",
    "- Sag ab, wenn du nicht kannst, sonst warten alle",
    "- Erklär neuen Leuten die Regeln, bevor es losgeht",
    "- Stell dein Mikrofon stumm, während du isst",
    "",
    "> Neu dabei? Sag einfach Hallo, Mitspieler findest du immer.",
  ].join("\n"),
  rules_text: [
    "1. **Seid nett zueinander.** Kein Streit im Sprachkanal.",
    "2. Keine Spoiler, höchstens ||so||.",
    `3. Abgestimmt wird nur in <#${polls}>.`,
  ].join("\n"),
});
// Two marked channels (v0.32) that Lena has not confirmed.
for (const [name, content_warning] of [
  ["krimi", "spoiler"],
  ["nachtschicht", "adult"],
])
  await jonas.call("POST", `/servers/${evening.id}/channels`, {
    name,
    kind: "text",
    category_id: "",
    content_warning,
  });
const poll = (client, question, answers, multiple = false) =>
  client.call("POST", `/channels/${polls}/messages`, {
    poll: { question, answers, multiple, duration_hours: 168 },
  });
const vote = (client, message, answer) =>
  client.call("PUT", `/messages/${message.id}/poll/votes/${answer}`);
const day = await poll(lena, "An welchem Tag spielen wir?", [
  "Freitag",
  "Samstag",
  "Sonntag",
]);
await vote(lena, day, 0);
await vote(jonas, day, 1);
await vote(tom, day, 1);
await lena.call("POST", `/messages/${day.id}/poll/end`);
const game = await poll(
  jonas,
  "Was spielen wir am Samstag?",
  ["Brettspiele", "Kartenspiele", "Etwas Kooperatives", "Quizabend"],
  true,
);
await vote(jonas, game, 0);
await vote(tom, game, 0);
await vote(tom, game, 2);
await vote(lena, game, 0);
await vote(lena, game, 3);
for (const p of [lena, jonas, tom])
  await p.call("PUT", `/channels/${polls}/read`, {});

// A forum (v0.32), below Spieleabend's allgemein: the pinned post is Jonas',
// the closed one Tom's, and Lena follows Tom's other one, which she replied
// to. reset.mjs keeps their times and marks them read; say.mjs posts-unread
// makes the replies after Lena's unread again.
const forum = await jonas.call("POST", `/servers/${evening.id}/channels`, {
  name: "hilfe",
  kind: "forum",
  category_id: eveningDetail.channels.find((c) => c.id === polls).category_id,
});
await jonas.call("PATCH", `/channels/${forum.id}`, {
  topic:
    "Fragen zu Spielen, Regeln und Technik. **Eine Frage je Beitrag**, und schreib dazu, was du schon probiert hast.",
});
const tag = async (name, emoji) =>
  (await jonas.call("POST", `/channels/${forum.id}/tags`, { name, emoji })).id;
const technik = await tag("Technik", "🎧");
const regeln = await tag("Regeln", "📖");
const mitspieler = await tag("Mitspieler", "🎲");
const open = async (client, title, content, tag_ids) =>
  (
    await client.call("POST", `/channels/${forum.id}/posts`, {
      title,
      content,
      tag_ids,
    })
  ).id;
const posts = {
  closed: await open(
    tom,
    "Wie viele Karten zieht man am Anfang?",
    "In der Anleitung steht fünf, im Video sind es sieben.",
    [regeln],
  ),
  pinned: await open(
    jonas,
    "So bekommst du schnell eine Antwort",
    "Schreib in den Titel, worum es geht, und wähl einen Tag. Ein Bild vom Tisch hilft oft mehr als drei Absätze.",
    [],
  ),
  own: await open(
    lena,
    "Wer hat am Samstag Zeit für eine Runde?",
    "Mir fehlen noch zwei Leute, Vorkenntnisse braucht ihr keine.",
    [mitspieler],
  ),
  followed: await open(
    tom,
    "Mein Mikrofon knackt beim Beitreten",
    "Seit gestern knackt es in den ersten Sekunden, danach ist alles gut. Am Handy passiert es nicht.",
    [technik, mitspieler],
  ),
};
await say(jonas, posts.closed, "Fünf, das Video zeigt eine ältere Auflage.");
await say(tom, posts.closed, "Danke, dann passt es ja.");
await say(lena, posts.followed, "Hast du die Rauschfilter an?");
await say(tom, posts.followed, "Ja, auf **Stark**.");
await say(
  jonas,
  posts.followed,
  "Stell sie mal auf *Standard*, bei mir war es dann weg.",
);
await jonas.call("PATCH", `/posts/${posts.closed}`, { closed: true });
await jonas.call("PATCH", `/posts/${posts.pinned}`, { pinned: true });

// A media channel (v0.32), below the forum: a picture with a title and
// replies, one without a title, a spoiler and a file.
const media = await jonas.call("POST", `/servers/${evening.id}/channels`, {
  name: "fotos",
  kind: "media",
  category_id: forum.category_id,
});
const share = async (client, path, type, body = {}, spoiler = false) => {
  const file = await upload(client, media.id, path, type);
  const post = await client.call("POST", `/channels/${media.id}/posts`, {
    attachment_ids: [file],
    ...(spoiler && { attachment_spoilers: { [file]: true } }),
    ...body,
  });
  return post.id;
};
const banner = "files/community-banner.png";
const gallery = {
  file: await share(jonas, "files/playlist.txt", "text/plain", {
    title: "Musik für den Freitag",
  }),
  spoiler: await share(
    tom,
    banner,
    "image/png",
    { title: "So endet die Kampagne" },
    true,
  ),
  untitled: await share(tom, "files/party.png", "image/png"),
  picture: await share(jonas, banner, "image/png", {
    title: "Unser Wohnzimmer",
    content: "So sah es am Freitag aus.",
  }),
};
await say(tom, gallery.picture, "Schön geworden!");
await say(lena, gallery.picture, "Nächstes Mal bin ich auch dabei.");

// Roles (v0.10), as in roles-editor.png: Moderation for Jonas, Stammgäste
// for Jonas, Mira and Tom; spiele is only for them, so Ada does not see it.
const moderators = await lena.call("POST", `/servers/${home.id}/roles`, {
  name: "Moderation",
  color: "blue",
  permissions: ["moderate_members", "manage_messages", "mention_everyone"],
});
const regulars = await lena.call("POST", `/servers/${home.id}/roles`, {
  name: "Stammgäste",
  color: "green",
});
await lena.call("PUT", `/servers/${home.id}/members/${jonas.user.id}/roles`, {
  role_ids: [moderators.id, regulars.id],
});
for (const p of [mira, tom])
  await lena.call("PUT", `/servers/${home.id}/members/${p.user.id}/roles`, {
    role_ids: [regulars.id],
  });
await lena.call("PATCH", `/channels/${games.id}`, {
  role_ids: [moderators.id, regulars.id],
});

// The topic of musik (v0.31): a first line too long for the header, and more
// under it.
await lena.call("PATCH", `/channels/${music.id}`, {
  topic: [
    `Was gerade läuft, **Konzerte** und Fundstücke aus alten Plattenkisten, Wünsche an <@${mira.user.id}>`,
    "",
    `- Gemeinsam hören wir in <#${sofa.id}>`,
    "- Die Liste steht unter https://example.org/musik",
  ].join("\n"),
});

// The whiteboard (v0.32) of Wohnzimmer, by Lena and Mira: every kind of
// element, in all seven colours.
const wave = (x, y, length) =>
  Array.from({ length }, (_, i) => [
    x + i * 6,
    Math.round(y + 24 * Math.sin(i / 4)),
  ]).flat();
for (const [client, kind, data] of [
  [
    lena,
    "rect",
    { color: "blue", size: "m", x: -420, y: -220, w: 340, h: 220 },
  ],
  [
    lena,
    "note",
    {
      color: "amber",
      x: -390,
      y: -190,
      text: "Freitag, 20 Uhr\nJonas bringt Snacks mit",
    },
  ],
  [
    mira,
    "note",
    {
      color: "green",
      x: 60,
      y: -200,
      text: "Karten mischen und die Spielfiguren nach Farben sortieren",
    },
  ],
  [
    mira,
    "arrow",
    { color: "text", size: "s", x: -60, y: -110, x2: 40, y2: -160 },
  ],
  [mira, "pen", { color: "red", size: "l", points: wave(-400, 90, 60) }],
  [lena, "pen", { color: "violet", size: "s", points: wave(60, 60, 40) }],
  [lena, "pen", { color: "accent", size: "l", points: [330, 100] }],
])
  await client.call(
    "PUT",
    `/servers/${home.id}/whiteboard/elements/${crypto.randomUUID()}`,
    { kind, data },
  );

// Betrieb (v0.10), for the operator scenes: two beta invitations by Lena,
// one bound to an address and one for anyone with the link, and an open
// report by Tom on Spieleabend. Only when the stack names Lena an operator.
let operator = true;
try {
  await lena.call("GET", "/operator");
} catch (error) {
  if (!String(error).includes(" 404 ")) throw error;
  operator = false;
  console.warn(
    "warning: lena is no operator (API_OPERATOR_EMAILS=lena@example.test); " +
      "seeded no invitations and no report",
  );
}
if (operator) {
  await lena.call("POST", "/operator/invitations", {
    email: "noah@example.test",
    note: "Noahs Spielegruppe",
    expires_in_days: 7,
  });
  await lena.call("POST", "/operator/invitations", {
    note: "Für den Stammtisch",
    expires_in_days: 30,
  });
  await tom.call("POST", `/servers/${evening.id}/reports`, {
    reason: "spam",
    details:
      "Im Kanal allgemein werden ständig Links zu einem Gewinnspiel gepostet.",
  });
}

// Feedback (v0.10), for the feedback scenes: Tom's problem with Lena's reply
// (Tom has one unread reply), Jonas' idea without one, and Mira's praise that
// Lena marked done. Only when feedback is on (API_OPERATOR_EMAILS names Lena).
const feedbackStatus = await tom.call("GET", "/feedback/status");
if (!feedbackStatus.enabled) {
  console.warn(
    "warning: feedback is off (API_OPERATOR_EMAILS=lena@example.test); seeded no feedback",
  );
} else {
  const context = (page) => ({
    client: "web",
    os: "linux",
    app_version: "0.10.0",
    locale: "de",
    page,
  });
  const problem = await tom.call("POST", "/feedback", {
    kind: "problem",
    text: "Beim Bildschirm teilen bleibt das Vorschaubild schwarz.",
    context: context(`/s/${home.id}/c/${sofa.id}`),
  });
  await lena.call("POST", `/operator/feedback/${problem.id}/messages`, {
    text: "Danke, Tom! Welchen Browser nutzt du?",
  });
  await jonas.call("POST", "/feedback", {
    kind: "idea",
    text: "Eine Abstimmung im Chat wäre praktisch, um den Spieleabend zu planen.",
    context: context(`/s/${home.id}/c/${g}`),
  });
  const praise = await mira.call("POST", "/feedback", {
    kind: "praise",
    text: "Die Sprachqualität im Sofa ist richtig gut geworden!",
    context: context(`/s/${home.id}/c/${sofa.id}`),
  });
  await lena.call("POST", `/operator/feedback/${praise.id}/done`);
}

// Entdecken (v0.10), as in directory.png: Ada's, Mira's and Tom's servers
// that Lena is not in, Jonas' Spieleabend that she is in ("Öffnen"), and her
// Wohnzimmer on request, with Kai's request waiting. Kai joins no server, so
// the member lists and "Neue Nachricht" stay as they were, and owns none, so
// deleting Kai's account asks only to confirm (settings-konto-delete).
const listed = (client, server, description, language, topic, joinMode) =>
  client.call("PUT", `/servers/${server}/listing`, {
    listed: true,
    description,
    language,
    topic,
    join_mode: joinMode,
  });
for (const [owner, name, description, language, topic, joinMode] of [
  [
    ada,
    "Filmclub",
    "Jeden Freitag ein Film im Kino-Kanal, danach wird gestritten.",
    "de",
    "art",
    "open",
  ],
  [
    mira,
    "Rust Study Hall",
    "Pair programming and code review in voice, beginners welcome.",
    "en",
    "study",
    "open",
  ],
  [
    tom,
    "Modellbau-Keller",
    "Bastelstreams und Fragen zu Farben, Kleber und Werkzeug.",
    "de",
    "other",
    "request",
  ],
]) {
  const server = await owner.call("POST", "/servers", { name });
  await listed(owner, server.id, description, language, topic, joinMode);
}
await listed(
  jonas,
  evening.id,
  "Koop-Spiele und Brettspiel-Simulatoren, meist abends.",
  "de",
  "gaming",
  "request",
);
await listed(
  lena,
  home.id,
  "Gemütliche Abende mit Freunden.",
  "de",
  "community",
  "request",
);
await kai.call("POST", `/directory/listings/${home.id}/request`, {
  message: "Hallo, ich würde gern mitmachen.",
});

const fixture = {
  base: BASE,
  password: PASSWORD,
  users: Object.fromEntries(
    Object.entries(people).map(([k, p]) => [
      k,
      { id: p.user.id, email: `${k}@example.test`, name: p.name },
    ]),
  ),
  servers: {
    home: {
      id: home.id,
      channels: {
        allgemein: g,
        spiele: games.id,
        musik: music.id,
        Sofa: sofa.id,
        Kino: cinema.id,
      },
    },
    evening: {
      id: evening.id,
      polls,
      poll: game.id,
      forum: forum.id,
      posts,
      gallery,
    },
  },
  dm: dm.id,
};
await writeFile(OUT, JSON.stringify(fixture, null, 2) + "\n");
console.log(`seeded; fixture in ${OUT}`);
