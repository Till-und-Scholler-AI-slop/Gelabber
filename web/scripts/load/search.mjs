/* global process, console, performance, URLSearchParams */
// Server-wide message search (GEL-137) on one server with many messages.
// `seed` registers an owner and a member, makes the channels through the API
// and fills them with SQL; `measure` times the search as the member.
// See README.md.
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
// `w1` is in about half of the messages, `w15000` in a handful. `bygone` is
// in 1 of 20 of the first year and in none since.
const WORD = "'w'||floor(exp(random()*ln(20000)))::int";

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
    // Every tenth channel is limited to a role nobody holds.
    channels.push(
      await make(`c${i}`, i % 10 === 9 ? { limited: true, role_ids: [] } : {}),
    );
  const invite = await owner.req("POST", `/servers/${server.id}/invites`, {});
  const member = new Client(API);
  await member.register(`member-${run}@example.test`, "Member");
  await member.req("POST", `/invites/${invite.code}/join`, {});
  const ids = channels.map((c) => `'${c.id}'`).join(",");
  // Two years of messages, 3 to 20 words each, more in the first channels.
  sql(`
    SET synchronous_commit=off;
    INSERT INTO messages (channel_id, author_id, content, created_at)
    SELECT (ARRAY[${ids}]::uuid[])[1+floor(${CHANNELS}*random()*random())::int],
      '${server.owner_id}'::uuid,
      (SELECT string_agg(${WORD},' ') FROM generate_series(1,3+n%18))
        ||CASE WHEN n<${MESSAGES / 2} AND random()<0.05 THEN ' bygone' ELSE '' END,
      now()-interval '2 years'*(1-n::float8/${MESSAGES})
    FROM generate_series(1,${MESSAGES}) n;`);
  sql("VACUUM ANALYZE messages;");
  writeFileSync(
    STATE,
    JSON.stringify({ server: server.id, jar: [...member.jar] }),
  );
}

const QUERIES = {
  "in half of the messages": "w1",
  "in 1 of 20": "w15",
  "in 1 of 1000": "w1000",
  "in a few": "w15000",
  "only in old messages": "bygone",
  "three common words": "w1 w2 w3",
  "a common phrase": '"w1 w2"',
  "a rare phrase": '"w40 w50"',
  "common without another": "w2 -w1",
  "only an exclusion": "-w1",
  "one of two": "w1500 or w15000",
  "no hit": "nowhere",
};

async function measure() {
  const { server, jar } = JSON.parse(readFileSync(STATE, "utf8"));
  const member = new Client(API);
  member.jar = new Map(jar);
  phase("search-measure");
  const path = `/servers/${server}/messages/search`;
  const time = async (q, before) => {
    const params = new URLSearchParams({ q, limit: "25" });
    if (before) params.set("before", before);
    const started = performance.now();
    const page = await member.req("GET", `${path}?${params}`);
    return { ms: performance.now() - started, page };
  };
  for (const [name, q] of Object.entries(QUERIES)) {
    const first = [];
    const second = [];
    let hits = 0;
    for (let i = 0; i < ROUNDS; i++) {
      const { ms, page } = await time(q);
      first.push(ms);
      hits = page.messages.length;
      const oldest = page.messages[0];
      if (page.has_more)
        second.push((await time(q, `${oldest.created_at}|${oldest.id}`)).ms);
    }
    const stats = (all) => {
      const sorted = all.toSorted((a, b) => a - b);
      const at = (p) =>
        Math.round(sorted[Math.ceil(p * sorted.length) - 1] * 10) / 10;
      return sorted.length
        ? { first: Math.round(all[0] * 10) / 10, p50: at(0.5), max: at(1) }
        : null;
    };
    const row = { q, hits, page1: stats(first), page2: stats(second) };
    console.log(name.padEnd(26), JSON.stringify(row));
    log({ scenario: "search", name, ...row });
  }
}

if (process.argv[2] === "seed") await seed();
else await measure();
