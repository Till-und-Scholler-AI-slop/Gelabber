// The landing page as the web container serves it (GEL-604). Builds the
// public pages (scripts/public-pages/prerender.mjs), fills them in with the
// container's start script (docker-entrypoint.d/50-gelabber-public-pages.sh)
// and serves them with dist/assets, public/images and public/icons on
// 127.0.0.1, with the headers nginx.conf sends for each page, the
// Content-Security-Policy included, so a blocked file shows in the console.
// Run in web/:
//   node scripts/landing/serve.mjs [--port 5190]
// and open http://127.0.0.1:5190/, which picks the language as nginx does.
/* global process, console, URL */
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join, normalize } from "node:path";

const web = new URL("../..", import.meta.url).pathname;

/** Builds and serves the pages; resolves to the origin and a `close`. */
export async function serve({ port = 5190 } = {}) {
  const ORIGIN = `http://127.0.0.1:${port}`;

  // 1. Build, 2. fill in as the container does at start.
  execFileSync(process.execPath, ["scripts/public-pages/prerender.mjs"], {
    cwd: web,
    stdio: "inherit",
  });
  const run = mkdtempSync(join(tmpdir(), "gelabber-landing-"));
  const pages = join(run, "pages");
  const legal = join(run, "legal");
  mkdirSync(legal);
  execFileSync(
    "sh",
    [join(web, "docker-entrypoint.d/50-gelabber-public-pages.sh")],
    {
      stdio: ["ignore", "ignore", "inherit"],
      env: {
        PATH: process.env.PATH,
        GELABBER_PUBLIC_TEMPLATES: join(web, "dist/public-pages/templates"),
        GELABBER_PUBLIC_OUT: pages,
        GELABBER_LEGAL_DIR: legal,
        GELABBER_LANDING_MAP: join(run, "landing.map"),
        GELABBER_LANDING: "true",
        GELABBER_OPERATOR_NAME: "Erika Mustermann",
        GELABBER_OPERATOR_STREET: "Musterstraße 1",
        GELABBER_OPERATOR_CITY: "12345 Musterstadt",
        GELABBER_OPERATOR_EMAIL: "kontakt@example.org",
        GELABBER_ACCOUNT_MAIL: "on",
        GELABBER_FEEDBACK_OPERATORS: "on",
        APP_PUBLIC_URL: ORIGIN,
      },
    },
  );
  process.on("exit", () => rmSync(run, { recursive: true, force: true }));

  // 3. Serve, with each location's headers from nginx.conf.
  const nginx = readFileSync(join(web, "nginx.conf"), "utf8");
  /** The add_header lines of one `location` block, as response headers. */
  function headersOf(location) {
    const start = nginx.indexOf(`location ${location} {`);
    if (start === -1) throw new Error(`nginx.conf has no location ${location}`);
    const block = nginx.slice(start, nginx.indexOf("\n    }", start));
    return Object.fromEntries(
      [...block.matchAll(/add_header (\S+) "([^"]*)"/g)].map(([, n, v]) => [
        n,
        v,
      ]),
    );
  }
  const TYPES = {
    ".html": "text/html; charset=utf-8",
    ".css": "text/css",
    ".js": "text/javascript",
    ".png": "image/png",
    ".webp": "image/webp",
    ".svg": "image/svg+xml",
    ".woff2": "font/woff2",
  };
  /** The file and location for a path, as nginx.conf picks them. */
  function route(path) {
    const page = path.match(/^\/(de|en)(\/.*)$/);
    if (page) {
      const [, lang, rest] = page;
      if (rest === "/") return [join(pages, lang, "index.html"), `= /${lang}/`];
      const location = rest.startsWith("/feedback")
        ? `^~ /${lang}/feedback`
        : `^~ /${lang}/`;
      return [join(pages, lang, `${rest.slice(1)}.html`), location];
    }
    for (const [prefix, dir] of [
      ["/assets/", join(web, "dist/assets")],
      ["/images/", join(web, "public/images")],
      ["/icons/", join(web, "public/icons")],
    ])
      if (path.startsWith(prefix))
        return [join(dir, normalize(path.slice(prefix.length))), prefix];
    return [null, "/"];
  }
  const server = createServer(async (request, response) => {
    const path = decodeURIComponent(new URL(request.url, ORIGIN).pathname);
    if (path === "/") {
      // nginx.conf maps the header the same way.
      const german = /^\s*de\b/i.test(request.headers["accept-language"] ?? "");
      response.writeHead(302, { Location: german ? "/de/" : "/en/" }).end();
      return;
    }
    const [file, location] = route(path);
    const headers = headersOf(location);
    try {
      if (!file || file.includes("..")) throw new Error("outside");
      const body = await readFile(file);
      response
        .writeHead(200, {
          ...headers,
          "Content-Type": TYPES[extname(file)] ?? "application/octet-stream",
        })
        .end(body);
    } catch {
      response.writeHead(404, headers).end();
    }
  });
  await new Promise((resolve) => server.listen(port, "127.0.0.1", resolve));
  return { origin: ORIGIN, close: () => server.close() };
}

if (process.argv[1] === import.meta.filename) {
  const at = process.argv.indexOf("--port");
  const { origin } = await serve({
    port: at === -1 ? undefined : Number(process.argv[at + 1]),
  });
  console.log(`landing page: ${origin}/`);
}
