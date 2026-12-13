// The built app that a browser smoke serves. GELABBER_WEB_DIST names one
// that is already built (checks.mjs builds it once for all its smokes, or
// web/dist after `npm run build`); without it, the app is built into a
// temporary folder that remove() deletes again.
/* global process, URL */
import { mkdtemp, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "vite";

const web = fileURLToPath(new URL("..", import.meta.url));

/** Builds the app into `outDir` as `vite build` does, without the logs. */
export async function buildApp(outDir) {
  await build({
    root: web,
    logLevel: "error",
    build: { outDir, emptyOutDir: true },
  });
}

/**
 * @param {string} name names the temporary folder.
 * @returns {Promise<{ out: string, files: Set<string>, remove: () => Promise<void> }>}
 *   the folder, what is in it as the paths a browser asks for, and how to
 *   delete it (nothing for a GELABBER_WEB_DIST).
 */
export async function builtApp(name) {
  const given = process.env.GELABBER_WEB_DIST;
  const out = given
    ? resolve(given)
    : await mkdtemp(join(tmpdir(), `gelabber-${name}-`));
  const remove = given
    ? async () => {}
    : () => rm(out, { recursive: true, force: true });
  try {
    if (!given) await buildApp(out);
    const files = new Set(
      (await readdir(out, { recursive: true })).map((n) => `/${n}`),
    );
    return { out, files, remove };
  } catch (error) {
    await remove();
    throw error;
  }
}
