/* global process, console, performance, URLSearchParams */
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Client } from "./client.mjs";
import { phase, resultLog } from "./phases.mjs";

const env = process.env;
const API = env.GELABBER_LOAD_API ?? "http://127.0.0.1:8080";
const STATE =
  env.GELABBER_LOAD_SEARCH_STATE ?? join(tmpdir(), "gelabber-load-search.json");
const MESSAGES = Number(env.MESSAGES ?? 1_000_000);
const CHANNELS = Number(env.CHANNELS ?? 40);
const MEMBERS = Number(env.MEMBERS ?? 20);
const ROUNDS = Number(env.ROUNDS ?? 20);
const log = resultLog(env.RESULTS ?? "search-results.jsonl");

/** Runs SQL through `GELABBER_LOAD_PSQL`, a `psql` command line for the API's
 * database. */
function sql(text) {
  const command = env.GELABBER_LOAD_PSQL;
  if (!command) throw new Error("set GELABBER_LOAD_PSQL to a psql command");
  const run = spawnSync("sh", ["-c", `${command} -v ON_ERROR_STOP=1 -qAt`], {
    input: text,
    encoding: "utf8",
  });
  if (run.status !== 0) throw new Error(`psql: ${run.stderr}`);
  return run.stdout.trim();
}

// Word k of 20000 comes up in proportion to 1/k, as in written language:
// word 1 is in about half of the messages, word 15000 in a handful. It is
// spelled in letters and has an ending, or the server's word forms would
// find nothing to do.
const DIGITS = "bdfglmnrst";
const word = (k) => `ka${[...String(k)].map((d) => DIGITS[d]).join("a")}`;
const WORD = `'ka'||regexp_replace(translate(floor(exp(random()*ln(20000)))::int::text,
  '0123456789','${DIGITS}'),'(.)(?=.)','\\1a','g')
  ||(ARRAY['','','','s','e','en','er','ing','ed'])[1+floor(random()*9)::int]`;

async function seed() {
  phase("search-seed");
  const run = Date.now().toString(36);
  const owner = new Client(API);
  await owner.register(`owner-${run}@example.test`, "Owner");
  const server = await owner.req("POST", "/servers", {
    name: `Search load ${run}`,
  });
  const make = (name, body) =>
    owner.req("POST", `/servers/${server.id}/channels`, {
      name,
      kind: "text",
      ...body,
    });
  const channels = [];
  for (let i = 0; i < CHANNELS; i++)
    channels.push(
      await make(`c${i}`, i % 10 === 9 ? { limited: true, role_ids: [] } : {}),
    );
  const invite = await owner.req("POST", `/servers/${server.id}/invites`, {});
  const members = [];
  const people = [server.owner_id];
  for (let i = 0; i < MEMBERS; i++) {
    const member = new Client(API);
    const { user } = await member.register(
      `member${i}-${run}@example.test`,
      "Member",
    );
    people.push(user.id);
    await member.req("POST", `/invites/${invite.code}/join`, {});
    members.push(member);
  }
  // One of `ids`, the first ones far more often.
  const oneOf = (ids) =>
    `('{${ids.join(",")}}'::uuid[])[1+floor(${ids.length}*random()*random())::int]`;
  const person = oneOf(people);
  sql(`
    SET synchronous_commit=off;
    INSERT INTO messages (channel_id, author_id, content, mentions, created_at)
    SELECT ${oneOf(channels.map((c) => c.id))}, ${person},
      (SELECT string_agg(${WORD},' ') FROM generate_series(1,3+n%18))
        ||CASE WHEN n<${MESSAGES / 2} AND random()<0.05 THEN ' bygone' ELSE '' END
        ||CASE WHEN random()<0.05 THEN ' https://example.test/'||n ELSE '' END,
      CASE WHEN random()<0.05 THEN ARRAY[${person}] ELSE '{}' END,
      now()-interval '2 years'*(1-n::float8/${MESSAGES})
    FROM generate_series(1,${MESSAGES}) n;
    INSERT INTO attachments (message_id, channel_id, uploader_id, object_key,
      filename, content_type, size_bytes, created_at)
    SELECT id, channel_id, author_id, 'load/'||id, 'file',
      (ARRAY['image/png','image/jpeg','video/mp4','application/pdf'])
        [1+floor(random()*4)::int], 1000, created_at
    FROM messages WHERE random()<0.08;`);
  sql("VACUUM ANALYZE messages, attachments;");
  writeFileSync(
    STATE,
    JSON.stringify({
      server: server.id,
      author: people[1],
      jar: [...members[0].jar],
    }),
  );
}

const days = (n) => new Date(Date.now() - n * 86_400_000).toISOString();

/** The parameters of each kind of search; `person` is a busy author. */
const queries = (person) => ({
  "in half of the messages": { q: word(1) },
  "in 1 of 20": { q: word(15) },
  "in 1 of 1000": { q: word(1000) },
  "in a few": { q: word(15000) },
  "only in old messages": { q: "bygone" },
  "three common words": { q: `${word(1)} ${word(2)} ${word(3)}` },
  "a common phrase": { q: `"${word(1)} ${word(2)}"` },
  "a rare phrase": { q: `"${word(40)} ${word(50)}"` },
  "common without another": { q: `${word(2)} -${word(1)}` },
  "only an exclusion": { q: `-${word(1)}` },
  "one of two": { q: `${word(1500)} or ${word(15000)}` },
  "no hit": { q: "nowhere" },
  "two letters": { q: "ka" },
  "from a person": { author: person },
  "mentions a person": { mentions: person },
  "has an image": { has: "image" },
  "has a link": { has: "link" },
  "a week a year ago": { since: days(372), until: days(365) },
  "common from a person": { q: word(1), author: person },
  "rare with an image": { q: word(1000), has: "image" },
  "common, oldest first": { q: word(1), sort: "oldest" },
  "old, oldest first": { q: "bygone", sort: "oldest" },
});

async function measure() {
  const { server, author, jar } = JSON.parse(readFileSync(STATE, "utf8"));
  const member = new Client(API);
  member.jar = new Map(jar);
  phase("search-measure");
  const path = `/servers/${server}/messages/search`;
  const time = async (search, cursor) => {
    const params = new URLSearchParams({ ...search, limit: "25", ...cursor });
    const started = performance.now();
    const page = await member.req("GET", `${path}?${params}`);
    return { ms: performance.now() - started, page };
  };
  for (const [name, search] of Object.entries(queries(author))) {
    const first = [];
    const second = [];
    let hits = 0;
    for (let i = 0; i < ROUNDS; i++) {
      const { ms, page } = await time(search);
      first.push(ms);
      hits = page.total;
      if (!page.has_more) continue;
      const oldestFirst = search.sort === "oldest";
      const last = page.messages.at(oldestFirst ? -1 : 0);
      const cursor = `${last.created_at}|${last.id}`;
      second.push(
        (await time(search, { [oldestFirst ? "after" : "before"]: cursor })).ms,
      );
    }
    const stats = (all) => {
      const sorted = all.toSorted((a, b) => a - b);
      const at = (p) =>
        Math.round(sorted[Math.ceil(p * sorted.length) - 1] * 10) / 10;
      return sorted.length
        ? { first: Math.round(all[0] * 10) / 10, p50: at(0.5), max: at(1) }
        : null;
    };
    const row = { ...search, hits, page1: stats(first), page2: stats(second) };
    console.log(name.padEnd(26), JSON.stringify(row));
    log({ scenario: "search", name, ...row });
  }
}

if (process.argv[2] === "seed") await seed();
else await measure();
