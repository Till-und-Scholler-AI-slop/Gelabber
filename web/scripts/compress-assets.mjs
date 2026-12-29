// The compressed copies nginx sends instead of the files in dist/assets/
// (nginx.conf, `location /assets/`; GEL-845). Runs in web/ last in
// `npm run build`:
//   dist/assets/<name>.gz    gzip, found by nginx's gzip_static
//   dist/br/assets/<name>    brotli; the same name, so the same content type
// Only hashed files get copies: nothing rewrites them later, neither the
// container's start scripts nor a release, so no copy can be out of date.
/* global URL, console, performance, process */
import { mkdir, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { brotliCompress, constants, gzip } from "node:zlib";

/** What shrinks; fonts and pictures are compressed already. */
const TEXT = /\.(?:js|css|json|svg)$/;
/** Smaller files fit one packet either way. */
const MIN_BYTES = 1024;

/** The files in `dist`/assets that have copies, by name. */
export async function compressible(dist) {
  const names = (await readdir(join(dist, "assets"))).filter((name) =>
    TEXT.test(name),
  );
  const files = await Promise.all(
    names.map(async (name) => ({
      name,
      raw: await readFile(join(dist, "assets", name)),
    })),
  );
  return files.filter(({ raw }) => raw.length >= MIN_BYTES);
}

/** Writes the copies; resolves to the bytes of the files and their copies. */
export async function compressAssets(dist) {
  const br = join(dist, "br", "assets");
  await rm(join(dist, "br"), { recursive: true, force: true });
  await mkdir(br, { recursive: true });
  const total = { files: 0, raw: 0, gzip: 0, brotli: 0 };
  await Promise.all(
    (await compressible(dist)).map(async ({ name, raw }) => {
      const [gzipped, brotli] = await Promise.all([
        promisify(gzip)(raw, { level: constants.Z_BEST_COMPRESSION }),
        promisify(brotliCompress)(raw, {
          params: {
            [constants.BROTLI_PARAM_QUALITY]: constants.BROTLI_MAX_QUALITY,
            [constants.BROTLI_PARAM_MODE]: constants.BROTLI_MODE_TEXT,
            [constants.BROTLI_PARAM_SIZE_HINT]: raw.length,
          },
        }),
      ]);
      await writeFile(join(dist, "assets", `${name}.gz`), gzipped);
      await writeFile(join(br, name), brotli);
      total.files += 1;
      total.raw += raw.length;
      total.gzip += gzipped.length;
      total.brotli += brotli.length;
    }),
  );
  return total;
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  const start = performance.now();
  const dist = fileURLToPath(new URL("../dist", import.meta.url));
  const { files, raw, gzip, brotli } = await compressAssets(dist);
  const kB = (bytes) => `${Math.round(bytes / 1000)} kB`;
  console.log(
    `compressed copies: ${files} files, ${kB(raw)} -> gzip ${kB(gzip)}, brotli ${kB(brotli)} in ${((performance.now() - start) / 1000).toFixed(1)} s`,
  );
}
