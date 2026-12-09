// The public pages as static templates (src/public, issue #522, GEL-535).
// Runs in web/ after `vite build` (npm run build):
//   1. builds src/public/public.css and src/public/landing.ts into hashed
//      assets in dist/assets/;
//   2. renders src/public/render.tsx through Vite's module runner (passing the
//      script only to the landing page; legal and feedback stay script-free);
//   3. writes dist/public-pages/templates/{de,en}/*.html.
// The web container fills the templates in at start.
/* global console, URL */
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { build, runnerImport } from "vite";

const web = fileURLToPath(new URL("../..", import.meta.url));
const dist = join(web, "dist");
const templates = join(dist, "public-pages", "templates");
const manifestPath = join(dist, ".public-pages-manifest.json");

// 1. Stylesheet and landing script, hashed like the app's assets (immutable in nginx).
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
      input: {
        public: join(web, "src/public/public.css"),
        landing: join(web, "src/public/landing.ts"),
      },
    },
  },
});
const manifest = JSON.parse(await readFile(manifestPath, "utf8"));
await rm(manifestPath);

const entries = Object.values(manifest);
const cssEntry = entries.find(
  (chunk) => chunk.isEntry && chunk.name === "public",
);
const css = cssEntry?.file.endsWith(".css")
  ? cssEntry.file
  : cssEntry?.css?.[0];
if (!css) throw new Error("public pages: public.css was not built");

const jsEntry = entries.find(
  (chunk) => chunk.isEntry && chunk.name === "landing",
);
const js = jsEntry?.file.endsWith(".js") ? jsEntry.file : undefined;
if (!js) throw new Error("public pages: landing.ts was not built");

// 2. The pages, with the app's own TSX and string catalogs.
const { module } = await runnerImport(join(web, "src/public/render.tsx"), {
  configFile: false,
  root: web,
  logLevel: "warn",
});
const pages = module.renderPublicTemplates({
  stylesheet: `/${css}`,
  landingScript: `/${js}`,
});

// 3. One file per page and language.
await rm(templates, { recursive: true, force: true });
for (const { file, html } of pages) {
  const path = join(templates, file);
  await mkdir(dirname(path), { recursive: true });
  await writeFile(path, html);
}
console.log(`public pages: ${pages.length} templates, /${css}, /${js}`);
