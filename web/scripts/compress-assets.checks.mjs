import assert from "node:assert/strict";
import {
  mkdir,
  mkdtemp,
  readdir,
  readFile,
  rm,
  writeFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { brotliDecompressSync, gunzipSync } from "node:zlib";

import { compressAssets } from "./compress-assets.mjs";

test("every hashed text file gets a brotli and a gzip copy that is the file, and nothing else does", async (t) => {
  const dist = await mkdtemp(join(tmpdir(), "gelabber-compress-"));
  t.after(() => rm(dist, { recursive: true, force: true }));
  const assets = join(dist, "assets");
  const br = join(dist, "br", "assets");
  const text = "const grüße = 'compressible';\n".repeat(200);
  await mkdir(assets);
  await mkdir(br, { recursive: true });
  // What an earlier build left behind.
  await writeFile(join(br, "index-old.js"), "stale");
  await writeFile(join(assets, "index-a1.js"), text);
  await writeFile(join(assets, "index-b2.css"), `${text}/* styles */`);
  await writeFile(join(assets, "tiny-c3.js"), "export {};");
  await writeFile(join(assets, "Inter-d4.woff2"), text);

  await compressAssets(dist);

  assert.deepEqual((await readdir(assets)).sort(), [
    "Inter-d4.woff2",
    "index-a1.js",
    "index-a1.js.gz",
    "index-b2.css",
    "index-b2.css.gz",
    "tiny-c3.js",
  ]);
  assert.deepEqual((await readdir(br)).sort(), ["index-a1.js", "index-b2.css"]);
  for (const name of ["index-a1.js", "index-b2.css"]) {
    const file = await readFile(join(assets, name));
    const gzip = await readFile(join(assets, `${name}.gz`));
    const brotli = await readFile(join(br, name));
    assert(gunzipSync(gzip).equals(file), `${name}.gz`);
    assert(brotliDecompressSync(brotli).equals(file), `br/${name}`);
  }
});
