#!/usr/bin/env node
// Gives every open function a place in LOOK.md section 4, from places.rules, and writes places.tsv.
// Fails when an open function has no place, or a rule names a place LOOK.md does not have.
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const lists = join(here, "..", "functions");
const tsv = (name) => readFileSync(join(lists, name), "utf8").trim().split("\n").slice(1).map((l) => l.split("\t"));
const closed = new Set(tsv("decisions.tsv").filter((r) => r[1] === "merged" || r[1] === "obsolete").map((r) => r[0]));
const open = ["accounts", "messages", "operations", "servers", "shell", "voice"]
  .flatMap((n) => tsv(`${n}.tsv`)).map((r) => r[0]).filter((id) => !closed.has(id));

const rules = readFileSync(join(here, "places.rules"), "utf8").split("\n")
  .filter((l) => l && !l.startsWith("#")).map((l) => {
    const [prefix, range, place] = l.split(/\s+/);
    const [from, to] = range.split("-").map(Number);
    return { prefix, from, to, place };
  });
const look = readFileSync(join(here, "..", "LOOK.md"), "utf8");
const place = new Map();
const lost = [];
for (const id of open) {
  const [prefix, n] = [id.slice(0, 3), Number(id.slice(4))];
  const hit = rules.filter((r) => r.prefix === prefix && r.from <= n && n <= r.to).pop();
  if (hit) place.set(id, hit.place); else lost.push(id);
}
const count = {};
for (const p of place.values()) count[p] = (count[p] ?? 0) + 1;
const unknown = Object.keys(count).filter((p) => !["parts", "system", "none"].includes(p) && !look.includes(`\`${p}\``));
const unused = [...look.slice(look.indexOf("## 4 Screens")).matchAll(/`([a-z]+\.[a-z]+)`/g)].map((m) => m[1]).filter((p) => !(p in count) && !p.endsWith(".tsv") && !p.endsWith(".mjs") && !p.endsWith(".rules"));
writeFileSync(join(here, "places.tsv"), "id\tplace\n" + [...place].map(([id, p]) => `${id}\t${p}`).join("\n") + "\n");
if (process.argv.includes("--counts")) for (const [p, n] of Object.entries(count).sort()) console.log(`${p}\t${n}`);
console.log(`${open.length} open functions, ${place.size} placed, ${count.none ?? 0} without a screen, ${Object.keys(count).length - 1} places`);
if (lost.length) console.error(`no place: ${lost.join(" ")}`);
if (unknown.length) console.error(`not in LOOK.md: ${unknown.join(" ")}`);
if (unused.length) console.error(`in LOOK.md without a function: ${unused.join(" ")}`);
process.exit(lost.length || unknown.length ? 1 : 0);
