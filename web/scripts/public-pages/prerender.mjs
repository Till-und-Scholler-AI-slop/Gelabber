// The public pages as static templates (src/public, issue #522). Runs in
// web/ after `vite build` (npm run build):
//   1. builds public.css, the landing page's landing.css and its two
//      scripts into dist/assets/, hashed like the app's assets;
//   2. runs src/public/render.tsx through Vite's module runner, which
//      gives the app's themes as a stylesheet, and the pages;
//   3. writes dist/public-pages/templates/{de,en}/*.html.
// The web container fills the templates in at start.
/* global console, URL */
import { createHash } from "node:crypto";
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { build, runnerImport } from "vite";

const web = new URL("../..", import.meta.url).pathname;
const dist = join(web, "dist");
const templates = join(dist, "public-pages", "templates");
const manifestPath = join(dist, ".public-pages-manifest.json");

// 1. The stylesheets and the scripts, immutable in nginx.
/** Builds one entry; resolves to its stylesheet's or script's path. Each is
 * a build of its own, so none shares a chunk with another: early.ts runs as
 * a classic script, which cannot import one. */
async function built(file, extension) {
  await build({
    configFile: false,
    root: web,
    logLevel: "warn",
    build: {
      outDir: dist,
      emptyOutDir: false,
      copyPublicDir: false,
      manifest: ".public-pages-manifest.json",
      rolldownOptions: {
        input: join(web, file),
        output: extension === ".js" ? { format: "iife" } : {},
      },
    },
  });
  const manifest = JSON.parse(await readFile(manifestPath, "utf8"));
  await rm(manifestPath);
  const path = Object.values(manifest)
    .flatMap((chunk) => [chunk.file, ...(chunk.css ?? [])])
    .find((path) => path.endsWith(extension));
  if (!path) throw new Error(`public pages: ${file} was not built`);
  return `/${path}`;
}

// 2. The themes and the pages, with the app's own TSX and string catalogs.
const { module } = await runnerImport(join(web, "src/public/render.tsx"), {
  configFile: false,
  root: web,
  logLevel: "warn",
});
const themes = module.themesCss();
const hash = createHash("sha256").update(themes).digest("base64url");
const themesPath = `/assets/themes-${hash.slice(0, 8)}.css`;
await writeFile(join(dist, themesPath), themes);
const assets = {
  themesCss: themesPath,
  publicCss: await built("src/public/public.css", ".css"),
  landingCss: await built("src/public/landing/landing.css", ".css"),
  earlyScript: await built("src/public/landing/client/early.ts", ".js"),
  landingScript: await built("src/public/landing/client/main.ts", ".js"),
};
const pages = module.renderPublicTemplates(assets);

// 3. One file per page and language.
await rm(templates, { recursive: true, force: true });
for (const { file, html } of pages) {
  const path = join(templates, file);
  await mkdir(dirname(path), { recursive: true });
  await writeFile(path, html);
}
console.log(
  `public pages: ${pages.length} templates, ${Object.values(assets).join(" ")}`,
);
