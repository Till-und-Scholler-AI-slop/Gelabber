// The new entry script and stylesheet as differences to those of the last
// releases (GEL-1061). A browser that still has an old one offers it as a
// dictionary (`Use-As-Dictionary` in nginx.conf) and gets
//   dist/dcz/<SHA-256 of the old file, base64>/assets/<new name>
// which is the new file compressed with zstd against the old one, in the
// `dcz` format of RFC 9842. Runs in the image build, after `npm run build`:
//   node scripts/release-differences.mjs <dist> <previous>
// <previous>/<release>/ holds the old files; .github/workflows/scripts/
// previous_web_files.py fetches them. Without any, nothing is written and
// every browser gets the whole files.
/* global Buffer, console, process */
import { createHash } from "node:crypto";
import { mkdir, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { dirname, extname, join, resolve } from "node:path";
import { constants, zstdCompressSync, zstdDecompressSync } from "node:zlib";

/** The files nginx.conf sends with `Use-As-Dictionary`. */
const ENTRY = /^index-[^/]*\.(?:js|css)$/;
/** RFC 9842, section 5: the magic number, then the dictionary's SHA-256. */
const MAGIC = Buffer.from([0x5e, 0x2a, 0x4d, 0x18, 0x20, 0, 0, 0]);
/** 4 MB: a browser takes at least 8. */
const WINDOW_LOG = 22;

async function entries(folder) {
  const names = (await readdir(folder)).filter((name) => ENTRY.test(name));
  return Promise.all(
    names.map(async (name) => ({
      name,
      raw: await readFile(join(folder, name)),
    })),
  );
}

/** Writes the differences; resolves to one line about each. Throws when one
 * does not give back the new file. */
export async function writeDifferences(dist, previous) {
  await rm(join(dist, "dcz"), { recursive: true, force: true });
  const current = await entries(join(dist, "assets"));
  const written = [];
  for (const release of (await readdir(previous)).sort())
    for (const old of await entries(join(previous, release)))
      for (const { name, raw } of current) {
        // The same name is the same file, which the browser has.
        if (extname(name) !== extname(old.name) || name === old.name) continue;
        const hash = createHash("sha256").update(old.raw).digest();
        const body = zstdCompressSync(raw, {
          dictionary: old.raw,
          params: {
            [constants.ZSTD_c_compressionLevel]: 19,
            [constants.ZSTD_c_windowLog]: WINDOW_LOG,
          },
        });
        if (!zstdDecompressSync(body, { dictionary: old.raw }).equals(raw))
          throw new Error(`${name} against ${release} does not decompress`);
        const { length: whole } = await readFile(
          join(dist, "br", "assets", name),
        );
        const difference = Buffer.concat([MAGIC, hash, body]);
        if (difference.length >= whole) continue;
        const file = join(dist, "dcz", hash.toString("base64"), "assets", name);
        await mkdir(dirname(file), { recursive: true });
        await writeFile(file, difference);
        written.push(
          `${name} against ${release}: ${difference.length} instead of ${whole} bytes`,
        );
      }
  return written;
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  const [dist, previous] = process.argv.slice(2);
  const written = await writeDifferences(dist, previous);
  console.log(written.join("\n") || "no earlier release to compare with");
}
