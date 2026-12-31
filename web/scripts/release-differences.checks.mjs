/* global Buffer */
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { zstdDecompressSync } from "node:zlib";

import { compressAssets } from "./compress-assets.mjs";
import { writeDifferences } from "./release-differences.mjs";

// Lines that differ, so that brotli alone cannot make the file tiny.
const code = (seed) =>
  Array.from(
    { length: 500 },
    (_, i) => `f(${createHash("md5").update(`${seed}${i}`).digest("hex")});`,
  ).join("\n");

async function build(t, files) {
  const root = await mkdtemp(join(tmpdir(), "gelabber-differences-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  const dist = join(root, "dist");
  await mkdir(join(dist, "assets"), { recursive: true });
  for (const [name, text] of Object.entries(files))
    await writeFile(join(dist, "assets", name), text);
  await compressAssets(dist);
  const previous = join(root, "previous");
  await mkdir(previous);
  return {
    dist,
    previous,
    async release(name, old) {
      await mkdir(join(previous, name));
      for (const [file, text] of Object.entries(old))
        await writeFile(join(previous, name, file), text);
    },
    /** Where nginx looks for a browser that offers `old` for `name`. */
    at: (old, name) =>
      join(
        dist,
        "dcz",
        createHash("sha256").update(old).digest("base64"),
        "assets",
        name,
      ),
  };
}

test("each earlier release's file leads to a small difference that gives the new one", async (t) => {
  const script = `${code("a")}\nnew();`;
  const styles = `${code("c")}\n.new {}`;
  const b = await build(t, {
    "index-new.js": script,
    "index-new.css": styles,
    "pdf-new.js": code("p"),
  });
  const older = { js: `${code("a")}\nold();`, css: `${code("c")}\n.old {}` };
  await b.release("v1", { "index-1.js": older.js, "index-1.css": older.css });
  await b.release("v2", { "index-2.js": `${code("a")}\nolder();` });
  assert.equal((await writeDifferences(b.dist, b.previous)).length, 3);
  for (const [old, name, text] of [
    [older.js, "index-new.js", script],
    [older.css, "index-new.css", styles],
    [`${code("a")}\nolder();`, "index-new.js", script],
  ]) {
    const file = await readFile(b.at(old, name));
    assert(file.length < 500, `${name}: ${file.length} bytes`);
    assert.equal(file.subarray(0, 8).toString("hex"), "5e2a4d1820000000");
    assert.equal(
      file.subarray(8, 40).toString("hex"),
      createHash("sha256").update(old).digest("hex"),
    );
    assert.equal(
      zstdDecompressSync(file.subarray(40), {
        dictionary: Buffer.from(old),
      }).toString(),
      text,
    );
  }
});

test("without earlier releases there is nothing, not even an earlier build's differences", async (t) => {
  const b = await build(t, { "index-new.js": code("a") });
  await mkdir(join(b.dist, "dcz", "stale"), { recursive: true });
  assert.deepEqual(await writeDifferences(b.dist, b.previous), []);
  assert(!existsSync(join(b.dist, "dcz")));
});

test("an unchanged file and one that has nothing in common get no difference", async (t) => {
  const b = await build(t, { "index-new.js": code("a") });
  await b.release("v1", { "index-new.js": code("a") });
  await b.release("v2", { "index-other.js": code("z") });
  assert.deepEqual(await writeDifferences(b.dist, b.previous), []);
});
