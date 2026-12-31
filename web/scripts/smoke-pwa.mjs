// Production-build smoke against the real nginx: cache headers and a second
// deployment, real Chromium manifest/SW, emulated mobile UI. Install-dialog
// events, the gateway, the access proxy, the page going to the background and
// the notification tap are synthetic (OS installation and system
// notifications remain device checks).
/* global Buffer, process, URL, window, navigator, caches, document, console, Event,
   fetch, localStorage, getComputedStyle, self, NotificationEvent, setTimeout,
   ServiceWorkerRegistration, indexedDB, DataTransfer, File */
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import {
  cp,
  mkdir,
  mkdtemp,
  readdir,
  readFile,
  rename,
  rm,
  stat,
  utimes,
  writeFile,
} from "node:fs/promises";
import { createServer, request as forward } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { brotliDecompressSync, gunzipSync } from "node:zlib";
import { chromium, devices } from "playwright";

import { compressible } from "./compress-assets.mjs";
import { writeDifferences } from "./release-differences.mjs";

const origin = new URL(process.env.GELABBER_PWA_URL ?? "http://127.0.0.1:4173");
assert(
  ["127.0.0.1", "localhost", "[::1]"].includes(origin.hostname),
  "PWA smoke must use a loopback server",
);
assert(
  !origin.username &&
    !origin.password &&
    origin.pathname === "/" &&
    !origin.search &&
    !origin.hash,
);
// The directory the server under test serves. The second-deployment check
// swaps the build in it and puts the original back.
const dist = process.env.GELABBER_PWA_DIST
  ? resolve(process.env.GELABBER_PWA_DIST)
  : fileURLToPath(new URL("../dist", import.meta.url));
// Playwright's default headless shell has no notifications, so the bundled
// full Chromium is used in headless mode unless an executable is named.
// Headless Chromium still hands notifications to the desktop's notification
// service; without the session bus the test ones stay inside the browser.
const launch = {
  ...(process.env.GELABBER_PWA_BROWSER_EXECUTABLE
    ? { executablePath: process.env.GELABBER_PWA_BROWSER_EXECUTABLE }
    : { channel: "chromium" }),
  headless: true,
  env: { ...process.env, DBUS_SESSION_BUS_ADDRESS: "disabled:" },
};
const browser = await chromium.launch(launch);
const USER = "00000000-0000-4000-8000-000000000006";
const url = (path) => new URL(path, origin).href;
const dm = (id, peer, name) => ({
  id,
  kind: "dm",
  created_at: "2026-01-01T00:00:00Z",
  peer: { id: peer, name, avatar_url: null },
});
const ADA = dm(
  "00000000-0000-4000-8000-0000000000d1",
  "00000000-0000-4000-8000-0000000000a1",
  "Ada",
);
const GRACE = dm(
  "00000000-0000-4000-8000-0000000000d2",
  "00000000-0000-4000-8000-0000000000a2",
  "Grace",
);
const LINUS = dm(
  "00000000-0000-4000-8000-0000000000d3",
  "00000000-0000-4000-8000-0000000000a3",
  "Linus",
);

const said = (conversation, content) => ({
  id: `${conversation.id.slice(0, -1)}f`,
  channel_id: conversation.id,
  author: conversation.peer,
  content,
  created_at: "2026-01-02T00:00:00Z",
  created_order: 1,
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: 1,
});
const readState = (id) => ({
  channel_id: id,
  server_id: null,
  read_message_id: null,
  read_at: "2026-01-03T00:00:00Z",
  read_order: 1,
  membership_at: "2026-01-01T00:00:00Z",
  latest_order: 1,
  unread_count: 0,
  mention_count: 0,
  suppress_everyone: false,
  content_hidden: false,
});

async function contextFor(
  device,
  {
    standalone = false,
    authenticated = false,
    themes = {},
    dms = [],
    // The histories' messages by conversation, and what they wait for.
    messages = {},
    server = { answers: Promise.resolve() },
  } = {},
) {
  const context = await browser.newContext({
    ...device,
    // The labels below are German; the app follows the browser's language.
    locale: "de-DE",
    serviceWorkers: "allow",
  });
  // Isolated fixture responses; this smoke neither connects to a database nor
  // creates real accounts. Real browser and worker behavior remains unmocked.
  let signedIn = authenticated;
  // What the shell's Content-Security-Policy refused in this document.
  await context.addInitScript(() => {
    window.pwaViolations = [];
    document.addEventListener("securitypolicyviolation", (event) =>
      window.pwaViolations.push(
        `${event.effectiveDirective} ${event.blockedURI}`,
      ),
    );
  });
  await context.route("**/api/**", async (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path === "/api/auth/logout") signedIn = false;
    if (path === "/api/auth/login") signedIn = true;
    const user = signedIn
      ? {
          id: USER,
          email: "pwa@example.test",
          name: "PWA",
          username: "pwa",
          username_chosen: true,
          avatar_url: null,
          created_at: "2026-01-01T00:00:00Z",
          bio: null,
          pronouns: null,
          status_text: null,
          accent_color: null,
          banner_color: null,
          banner_url: null,
          avatar_decoration: null,
          locale: "de",
        }
      : null;
    const history = /^\/api\/channels\/([^/]+)\/messages$/.exec(path);
    if (history) await server.answers;
    const json =
      path === "/api/auth/session" || path === "/api/auth/login"
        ? { user, csrf_token: "a".repeat(64), operator: false }
        : path === "/api/dms"
          ? dms
          : path === "/api/messages/unread"
            ? Object.keys(messages).map(readState)
            : path === "/api/servers" ||
                path === "/api/dms/requests" ||
                path === "/api/notification-settings" ||
                path === "/api/category-notification-settings" ||
                path === "/api/users/me/blocks"
              ? []
              : path === "/api/friends"
                ? { friends: [], incoming: [], outgoing: [] }
                : path === "/api/notification-privacy"
                  ? {
                      hide_content: false,
                      reactions: "dms",
                      live_notices: true,
                    }
                  : path === "/api/me/themes/v2"
                    ? themes
                    : path === "/api/me/operator-messages"
                      ? {
                          instance: origin.host,
                          contact: null,
                          unread: 0,
                          messages: [],
                        }
                      : history
                        ? {
                            messages: messages[history[1]] ?? [],
                            has_more: false,
                          }
                        : (dms.find((row) => path === `/api/dms/${row.id}`) ??
                          {});
    await route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify(json),
    });
  });
  if (standalone) {
    await context.addInitScript(() => {
      const original = window.matchMedia.bind(window);
      window.matchMedia = (query) => {
        const media = original(query);
        if (query === "(display-mode: standalone)")
          Object.defineProperty(media, "matches", { value: true });
        return media;
      };
    });
  }
  return context;
}

// For page state that is only readable asynchronously: waitForFunction does
// not await an async predicate, it takes the pending promise for a yes.
async function until(check, message) {
  for (let waited = 0; waited < 15000; waited += 50) {
    if (await check()) return;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.fail(message);
}
const violations = (page) => page.evaluate(() => window.pwaViolations);
const controlled = (page) =>
  page.waitForFunction(
    () => navigator.serviceWorker.controller !== null,
    null,
    { timeout: 15000 },
  );
const installHeading = (page) =>
  page.getByRole("heading", { name: "Gelabber als App" });
// Where signing in comes first, the panel sits behind this one line.
const installEntry = (page) =>
  page.getByText("Gelabber als App installieren", { exact: true });
const openInstall = async (page) => {
  await installEntry(page).click();
  await installHeading(page).waitFor();
};
const installButton = (page) =>
  page.getByRole("button", { name: "App installieren", exact: true });
const offerInstallation = (page) =>
  page.evaluate(() => {
    window.pwaPromptCalls = 0;
    window.dispatchEvent(
      Object.assign(new Event("beforeinstallprompt", { cancelable: true }), {
        prompt: async () => {
          window.pwaPromptCalls++;
        },
        userChoice: Promise.resolve({ outcome: "accepted" }),
      }),
    );
  });

// Plain HTTP, as a browser asks for it. Without these headers an installed
// app keeps an old shell after a server upgrade and can end up blank.
const get = (path, headers = {}) =>
  fetch(url(path), {
    headers: { "accept-encoding": "gzip", ...headers },
    redirect: "manual",
  });

// web/nginx.conf sends these from every location, 404s included.
function secured(response, what) {
  assert.equal(response.headers.get("x-content-type-options"), "nosniff", what);
  assert.equal(response.headers.get("referrer-policy"), "same-origin", what);
  assert.equal(response.headers.get("x-frame-options"), "DENY", what);
  assert.match(
    response.headers.get("permissions-policy") ?? "",
    /^geolocation=\(\), /,
    what,
  );
}

/** A request without what fetch adds: the bytes as nginx sends them. */
const raw = (path, headers) =>
  new Promise((resolve, reject) => {
    forward(url(path), { headers }, (response) => {
      const chunks = [];
      response.on("data", (chunk) => chunks.push(chunk));
      response.on("error", reject);
      response.on("end", () =>
        resolve({
          status: response.statusCode,
          headers: response.headers,
          body: Buffer.concat(chunks),
        }),
      );
    })
      .on("error", reject)
      .end();
  });

// Every hashed text file as brotli, gzip and uncompressed (GEL-845). A wrong
// encoding, or one a cache cannot tell from the others, is a blank app.
async function encodings() {
  const files = await compressible(dist);
  // A kind of file the build did not make before needs a decision: compress
  // it (scripts/compress-assets.mjs) or name it here.
  const covered = new Set(files.map(({ name }) => name));
  for (const name of await readdir(join(dist, "assets"))) {
    if (covered.has(name) || /\.(?:gz|woff2)$/.test(name)) continue;
    const { size } = await stat(join(dist, "assets", name));
    assert(size < 1024, `${name} has no compressed copies`);
  }
  assert(files.length > 0, `no hashed text files in ${dist}`);
  const plain = (body) => body;
  const cases = [
    ["gzip, deflate, br, zstd", "br", brotliDecompressSync],
    ["gzip, deflate", "gzip", gunzipSync],
    ["br;q=0, gzip", "gzip", gunzipSync],
    ["identity", undefined, plain],
    [undefined, undefined, plain],
  ];
  for (const { name, raw: file } of files) {
    const path = `/assets/${name}`;
    const etags = new Map();
    // The entry files may go out as a difference to an older one (GEL-1060).
    const vary = name.startsWith("index-")
      ? "Accept-Encoding, Available-Dictionary"
      : "Accept-Encoding";
    for (const [accepted, encoding, decode] of cases) {
      const what = `${path} for ${accepted}`;
      const headers = accepted ? { "accept-encoding": accepted } : {};
      const answer = await raw(path, headers);
      assert.equal(answer.status, 200, what);
      assert.equal(answer.headers["content-encoding"], encoding, what);
      assert.equal(answer.headers.vary, vary, what);
      assert.match(
        answer.headers["content-type"],
        name.endsWith(".js") ? /javascript/ : /text\/css/,
        what,
      );
      assert.equal(
        answer.headers["cache-control"],
        "public, max-age=31536000, immutable",
        what,
      );
      assert(decode(answer.body).equals(file), `${what}: not the file`);
      if (encoding) assert(answer.body.length < file.length, what);
      etags.set(encoding, answer.headers.etag);
      const again = await raw(path, {
        ...headers,
        "if-none-match": answer.headers.etag,
      });
      assert.equal(again.status, 304, what);
    }
    assert.equal(new Set(etags.values()).size, 3, `${path}: one ETag each`);
    // A part is a part of what the whole answer was.
    for (const accepted of ["br", "identity"]) {
      const headers = { "accept-encoding": accepted };
      const whole = await raw(path, headers);
      const part = await raw(path, { ...headers, range: "bytes=100-199" });
      assert.equal(part.status, 206, path);
      assert(part.body.equals(whole.body.subarray(100, 200)), path);
      assert.equal(
        part.headers["content-encoding"],
        whole.headers["content-encoding"],
        path,
      );
    }
    assert.equal((await raw(`/br${path}`, {})).status, 404, path);
  }
  console.log(
    `PASS: ${files.length} hashed files as brotli, gzip and uncompressed, each the file itself with its own ETag`,
  );
}

async function serving() {
  const html = await (await get("/")).text();
  // The built shell's inline script must be the one the policy pins, or the
  // browser refuses it and the page shows the wrong theme until the app runs.
  const inline = [...html.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script>/g)]
    .filter(([, attributes]) => !/\ssrc=/.test(attributes))
    .map(
      ([, , body]) =>
        `'sha256-${createHash("sha256").update(body).digest("base64")}'`,
    );
  assert.equal(inline.length, 1, "the shell has one inline script");
  for (const path of [
    "/",
    "/login",
    "/s/a/c/b",
    "/invite/code?from=link",
    "/index.html",
  ]) {
    const response = await get(path);
    assert.equal(response.status, 200, path);
    assert.match(response.headers.get("content-type"), /text\/html/, path);
    assert.equal(
      response.headers.get("cache-control"),
      "no-store",
      `${path}: no browser may keep the app shell`,
    );
    assert.equal(response.headers.get("content-encoding"), "gzip", path);
    const policy = response.headers.get("content-security-policy") ?? "";
    assert.match(
      policy,
      /^script-src 'self' 'wasm-unsafe-eval' /,
      `${path}: the app shell comes with its Content-Security-Policy`,
    );
    assert(
      policy.split(";")[0].split(" ").includes(inline[0]),
      `${path}: the policy does not pin the built shell's inline script ${inline[0]}`,
    );
    // The app runs under the fetch directives a Compose stack gets.
    assert.match(
      policy,
      /; default-src 'self'; connect-src 'self' \S+;/,
      `${path}: no fetch directives; start the server with MINIO_PUBLIC_ENDPOINT and the entrypoint script (docs/v0.6-pwa.md)`,
    );
    secured(response, path);
    assert.equal(await response.text(), html, path);
  }

  const assets = [...html.matchAll(/(?:src|href)="(\/assets\/[^"]+)"/g)].map(
    (match) => match[1],
  );
  assert(
    assets.some((asset) => asset.endsWith(".js")),
    "no script in shell",
  );
  assert(
    assets.some((asset) => asset.endsWith(".css")),
    "no styles in shell",
  );
  for (const asset of assets) {
    const response = await get(asset);
    assert.equal(response.status, 200, asset);
    assert.equal(
      response.headers.get("cache-control"),
      "public, max-age=31536000, immutable",
      asset,
    );
    assert.match(
      response.headers.get("content-type"),
      asset.endsWith(".js") ? /javascript/ : /text\/css/,
      asset,
    );
    // Kept as a dictionary for the next release's file (GEL-1060).
    assert.equal(
      response.headers.get("use-as-dictionary"),
      `match="/assets/index-*.${asset.endsWith(".js") ? "js" : "css"}"`,
      asset,
    );
    secured(response, asset);
    await response.arrayBuffer();
  }
  for (const missing of [
    "/assets/index-absent.js",
    "/assets/index-absent.css",
    "/icons/absent.png",
    "/audio/absent.wasm",
    "/images/absent.png",
  ]) {
    const response = await get(missing);
    assert.equal(
      response.status,
      404,
      `${missing}: a missing file must not be answered with the app shell`,
    );
    assert.doesNotMatch(
      response.headers.get("cache-control") ?? "",
      /immutable|max-age/,
      `${missing}: the 404 must not be cacheable for a year`,
    );
    secured(response, missing);
    await response.arrayBuffer();
  }

  const manifest = await get("/manifest.webmanifest");
  assert.match(
    manifest.headers.get("content-type"),
    /application\/manifest\+json/,
  );
  assert.equal(manifest.headers.get("cache-control"), "no-cache");
  const worker = await get("/sw.js");
  assert.match(worker.headers.get("content-type"), /javascript/);
  assert.equal(worker.headers.get("cache-control"), "no-cache");
  const offline = await get("/offline.html");
  assert.equal(offline.headers.get("cache-control"), "no-cache");
  for (const [path, response] of [
    ["/manifest.webmanifest", manifest],
    ["/sw.js", worker],
    ["/offline.html", offline],
  ]) {
    secured(response, path);
    // Only the shell has a policy; the offline page runs inline scripts.
    assert.equal(response.headers.get("content-security-policy"), null, path);
  }

  // The tab icon used to be a 2 MB banner.
  const icon = html.match(/<link\s+rel="icon"[^>]*\shref="([^"]+)"/)?.[1];
  assert(icon, "no favicon in the shell");
  const iconResponse = await get(icon);
  assert.equal(iconResponse.status, 200, icon);
  assert.match(iconResponse.headers.get("content-type"), /image\/png/);
  assert((await iconResponse.arrayBuffer()).byteLength < 64 * 1024, icon);
  assert.match(
    html,
    /<meta\s+name="viewport"\s+content="[^"]*viewport-fit=cover[^"]*"/,
    "safe-area insets need viewport-fit=cover",
  );
  assert.match(
    html,
    /<link\s+rel="manifest"[^>]*\scrossorigin="use-credentials"/,
    "the built shell must ask for the manifest with cookies",
  );
  console.log(
    "PASS: app shell never stored (no-store) and sent with its Content-Security-Policy and fetch directives, security headers everywhere, hashed assets immutable, missing files 404, small favicon",
  );
}

async function androidInstallAndOffline() {
  const android = await contextFor(devices["Pixel 7"]);
  await android.addInitScript(() =>
    localStorage.setItem("gelabber.theme", "light"),
  );
  const page = await android.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(url("/login"));
  await openInstall(page);
  await controlled(page);
  assert.deepEqual(
    await violations(page),
    [],
    "the shell must start under its Content-Security-Policy",
  );
  const cdp = await android.newCDPSession(page);
  const manifest = await cdp.send("Page.getAppManifest");
  assert.deepEqual(
    manifest.errors,
    [],
    "Chrome must accept the served app manifest",
  );
  const installability = await cdp.send("Page.getInstallabilityErrors");
  assert.deepEqual(
    installability.installabilityErrors.filter(
      (error) => error.errorId !== "in-incognito",
    ),
    [],
    "Only the isolated test profile may prevent installation; app criteria must pass",
  );
  const app = JSON.parse(manifest.data);
  assert.equal(app.display, "standalone");
  assert.equal(app.id, "/");
  for (const icon of app.icons) {
    const response = await android.request.get(url(icon.src));
    assert.equal(response.status(), 200);
    assert.match(response.headers()["content-type"], /image\/png/);
  }
  // Before the browser offers a prompt there is no button, only the menu path.
  assert.equal(await installButton(page).count(), 0);
  await page.getByText("Wähle im Browsermenü", { exact: false }).waitFor();
  await offerInstallation(page);
  await installButton(page).click();
  await page
    .getByRole("status")
    .filter({ hasText: "Installation bestätigt" })
    .waitFor();
  assert.equal(await page.evaluate(() => window.pwaPromptCalls), 1);
  await page.evaluate(() => window.dispatchEvent(new Event("appinstalled")));
  await page
    .getByRole("status")
    .filter({ hasText: "schon installiert" })
    .waitFor();
  assert.equal(await installButton(page).count(), 0);
  const cacheEntries = await page.evaluate(async () => {
    const names = (await caches.keys()).filter((name) =>
      name.startsWith("gelabber-pwa-offline-"),
    );
    return Promise.all(
      names.map(async (name) =>
        (await (await caches.open(name)).keys()).map(
          (request) => new URL(request.url).pathname,
        ),
      ),
    );
  });
  assert.deepEqual(cacheEntries, [["/offline.html"]]);

  // Offline at a deep link with a query string. The offline page stands in
  // at that address, and retrying must ask for exactly that address again.
  const deepLink = url("/s/offline/c/offline?from=notification");
  const offlineHeading = page.getByRole("heading", {
    name: "Gerade keine Verbindung",
  });
  // setOffline() fails the requests; the override is what the page sees as
  // navigator.onLine and as `offline`/`online` events.
  const connection = async (offline) => {
    await android.setOffline(offline);
    await cdp.send("Network.overrideNetworkState", {
      offline,
      latency: 0,
      downloadThroughput: -1,
      uploadThroughput: -1,
    });
  };
  await connection(true);
  await page.goto(deepLink);
  await offlineHeading.waitFor();
  assert.equal(page.url(), deepLink);
  // The offline page wears the theme the app last painted (light here).
  assert.deepEqual(
    await page.evaluate(() => [
      getComputedStyle(document.documentElement).backgroundColor,
      document.querySelector('meta[name="theme-color"]').content,
    ]),
    ["rgb(248, 245, 240)", "#f8f5f0"],
  );
  const [retried] = await Promise.all([
    page.waitForRequest((request) => request.isNavigationRequest()),
    page.waitForEvent("load"),
    page.getByRole("link", { name: "Erneut verbinden" }).click(),
  ]);
  assert.equal(retried.url(), deepLink, "retry must keep the deep link");
  await offlineHeading.waitFor();
  assert.equal(page.url(), deepLink);
  // Back online the page reloads by itself; the app then sends the anonymous
  // fixture user to the login page and remembers where they wanted to go.
  // (The emulated state does not survive a navigation, so the page that is
  // showing now is told it is offline before the connection returns.)
  await connection(true);
  assert.equal(await page.evaluate(() => navigator.onLine), false);
  await connection(false);
  await page.getByRole("heading", { name: "Anmelden", exact: true }).waitFor();
  assert.equal(
    new URL(page.url()).searchParams.get("redirect"),
    "/s/offline/c/offline?from=notification",
  );
  assert.deepEqual(errors, []);
  console.log(
    "PASS: production manifest/icons, real service worker, Android install-event UI, offline deep link kept on retry, automatic reload when back online",
  );
  await android.close();
}

// Behind an access proxy that lets nothing through without its cookie
// (Authelia, oauth2-proxy, Cloudflare Access). A browser asks for a manifest
// without cookies unless the link says `use-credentials`. The proxy then
// answers with its own login, the browser has no manifest and never offers
// installation. The stand-in sends a visitor without its cookie through a
// sign-in address and passes every request that carries the cookie on to the
// server under test.
async function manifestBehindAccessProxy() {
  const refused = [];
  const proxy = createServer((request, response) => {
    if (request.url === "/access") {
      response.writeHead(302, {
        "set-cookie": "access=granted; Path=/; HttpOnly; SameSite=Lax",
        location: "/login",
      });
      response.end();
      return;
    }
    if (!/(?:^|;\s*)access=granted(?:;|$)/.test(request.headers.cookie ?? "")) {
      refused.push(request.url);
      response.writeHead(302, { location: "/access" });
      response.end();
      return;
    }
    request.pipe(
      forward(
        new URL(request.url, origin),
        { method: request.method, headers: request.headers },
        (answer) => {
          response.writeHead(answer.statusCode, answer.headers);
          answer.pipe(response);
        },
      ),
    );
  });
  await new Promise((resolve) => proxy.listen(0, "127.0.0.1", resolve));
  const context = await contextFor(devices["Pixel 7"]);
  try {
    const page = await context.newPage();
    await page.goto(`http://127.0.0.1:${proxy.address().port}/login`);
    await openInstall(page);
    await controlled(page);
    const cdp = await context.newCDPSession(page);
    const manifest = await cdp.send("Page.getAppManifest");
    assert.deepEqual(manifest.errors, []);
    assert.equal(
      manifest.data ? JSON.parse(manifest.data).id : undefined,
      "/",
      "the browser must get the manifest through the access proxy",
    );
    const installability = await cdp.send("Page.getInstallabilityErrors");
    assert.deepEqual(
      installability.installabilityErrors.filter(
        (error) => error.errorId !== "in-incognito",
      ),
      [],
    );
    assert.deepEqual(
      refused,
      ["/login"],
      "after the first visit every request must carry the proxy's cookie",
    );
  } finally {
    await context.close();
    proxy.close();
    proxy.closeAllConnections();
  }
  console.log(
    "PASS: manifest and installability behind an access proxy that requires its cookie on every path",
  );
}

// The installed app keeps the conversations opened last on the device
// (GEL-339): there after a start before the server answered, readable while
// the network is off, and gone with the sign-out.
async function savedConversations() {
  const server = { answers: Promise.resolve() };
  const app = await contextFor(devices["Desktop Chrome"], {
    standalone: true,
    authenticated: true,
    dms: [ADA, GRACE],
    messages: {
      [ADA.id]: [said(ADA, "Hallo von Ada")],
      [GRACE.id]: [said(GRACE, "Hallo von Grace")],
    },
    server,
  });
  const page = await app.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  const field = page.getByRole("combobox", { name: /^Nachricht an/ });
  const text = (content) =>
    page.getByRole("log").getByText(content, { exact: true });
  const stored = () =>
    page.evaluate(async () => {
      const answer = (request) =>
        new Promise((resolve, reject) => {
          request.onsuccess = () => resolve(request.result);
          request.onerror = () => reject(request.error);
        });
      const db = await answer(indexedDB.open("gelabber-saved"));
      const keys = await answer(
        db.transaction("records").objectStore("records").getAllKeys(),
      );
      db.close();
      return keys.filter(([, kind]) => kind === "messages").length;
    });

  await page.goto(url(`/d/${GRACE.id}`));
  await text("Hallo von Grace").waitFor();
  await until(
    async () => (await stored()) === 1,
    "the opened conversation must be stored",
  );
  await page.goto(url(`/d/${ADA.id}`));
  await text("Hallo von Ada").waitFor();
  await until(
    async () => (await stored()) === 2,
    "both opened conversations must be stored",
  );
  await controlled(page);

  // The app starts again, and the server takes its time.
  let answer;
  server.answers = new Promise((resolve) => (answer = resolve));
  await page.reload();
  await text("Hallo von Ada").waitFor();
  await page
    .getByText("Gespeicherte Nachrichten, sie werden gerade aktualisiert.", {
      exact: false,
    })
    .waitFor();
  assert.equal(await field.count(), 0, "no writing before the server answered");
  answer();
  await field.waitFor();

  // The network goes away: the other conversation, not opened since the start.
  const cdp = await app.newCDPSession(page);
  const connection = async (offline) => {
    await app.setOffline(offline);
    await cdp.send("Network.overrideNetworkState", {
      offline,
      latency: 0,
      downloadThroughput: -1,
      uploadThroughput: -1,
    });
  };
  await connection(true);
  await page.locator(`a[href$="/d/${GRACE.id}"]`).first().click();
  await text("Hallo von Grace").waitFor();
  await page
    .getByText("Offline. Das sind gespeicherte Nachrichten.", { exact: false })
    .waitFor();
  assert.equal(await field.count(), 0, "no writing without a connection");
  // The app itself is not stored: a start without the network is the offline
  // page.
  await page.reload();
  await page
    .getByRole("heading", { name: "Gerade keine Verbindung" })
    .waitFor();
  await connection(true);
  await connection(false);
  await field.waitFor();

  await page.locator(".user-panel-profile").first().click();
  await page.getByRole("menuitem", { name: "Abmelden", exact: true }).click();
  await page
    .getByRole("alertdialog", { name: "Von Gelabber abmelden?" })
    .getByRole("button", { name: "Abmelden", exact: true })
    .click();
  await page.getByRole("heading", { name: "Anmelden", exact: true }).waitFor();
  await until(
    async () => (await stored()) === 0,
    "signing out must delete the stored conversations",
  );
  assert.deepEqual(errors, []);
  await app.close();
  console.log(
    "PASS: opened conversations shown before the server answers and with the network off, app itself not cached, deleted on sign-out",
  );
}

async function installPanelPlacement() {
  const ios = await contextFor(devices["iPhone 13"]);
  const iphone = await ios.newPage();
  await iphone.goto(url("/login"));
  await openInstall(iphone);
  await iphone
    .getByText("Öffne Gelabber in Safari.", { exact: true })
    .waitFor();
  await iphone
    .getByText("Tippe auf „Teilen“, dann auf „Zum Home-Bildschirm“.", {
      exact: true,
    })
    .waitFor();
  assert.equal(await installButton(iphone).count(), 0);
  assert.equal(
    await iphone.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth,
    ),
    false,
  );
  console.log(
    "PASS: iPhone instruction UI at mobile width (Chromium emulation, not physical Safari acceptance)",
  );
  await ios.close();

  // Inside the installed app there is nothing left to install, but the App
  // area stays listed, with its other settings (GEL-133).
  const installed = await contextFor(devices["Pixel 7"], {
    standalone: true,
    authenticated: true,
  });
  const standalonePage = await installed.newPage();
  await standalonePage.goto(url("/settings"));
  await standalonePage
    .getByRole("link", { name: "Darstellung", exact: true })
    .waitFor();
  const appArea = standalonePage.getByRole("link", {
    name: "App & Hilfe",
    exact: true,
  });
  assert.equal(await appArea.count(), 1);
  await appArea.click();
  await standalonePage
    .getByRole("heading", { name: "App & Hilfe", exact: true })
    .waitFor();
  assert.equal(await installEntry(standalonePage).count(), 0);
  assert.equal(await installButton(standalonePage).count(), 0);
  await installed.close();
  const installedAnonymous = await contextFor(devices["Pixel 7"], {
    standalone: true,
  });
  const standaloneLogin = await installedAnonymous.newPage();
  await standaloneLogin.goto(url("/login"));
  await standaloneLogin
    .getByRole("heading", { name: "Anmelden", exact: true })
    .waitFor();
  assert.equal(await installEntry(standaloneLogin).count(), 0);
  await installedAnonymous.close();
  console.log("PASS: standalone mode lists the App area and offers no install");

  // A desktop browser gets the panel on the login page only once it offers a
  // prompt, and without the phone wording.
  const desktop = await contextFor(devices["Desktop Chrome"]);
  const desktopPage = await desktop.newPage();
  await desktopPage.goto(url("/login"));
  await desktopPage
    .getByRole("heading", { name: "Anmelden", exact: true })
    .waitFor();
  assert.equal(await installEntry(desktopPage).count(), 0);
  await offerInstallation(desktopPage);
  await openInstall(desktopPage);
  await installButton(desktopPage).waitFor();
  assert.equal(await desktopPage.getByText("Startbildschirm").count(), 0);
  await desktop.close();
  console.log("PASS: desktop login offers installation only with a prompt");

  const settings = await contextFor(devices["Pixel 7"], {
    authenticated: true,
  });
  const settingsPage = await settings.newPage();
  await settingsPage.goto(url("/settings"));
  await settingsPage
    .getByRole("link", { name: "App & Hilfe", exact: true })
    .click();
  await installEntry(settingsPage).click();
  await settingsPage
    .getByText("Wähle im Browsermenü", { exact: false })
    .waitFor();
  assert.equal(
    await settingsPage.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth,
    ),
    false,
  );
  await settings.close();
  console.log("PASS: install panel reachable from authenticated settings");
}

async function themeColour() {
  const colours = (page) =>
    page.evaluate(() => ({
      meta: document.querySelector('meta[name="theme-color"]').content,
      page: getComputedStyle(document.documentElement)
        .getPropertyValue("--lr-bg")
        .trim(),
    }));
  const follows = (page, colour) =>
    page.waitForFunction(
      (expected) =>
        document.querySelector('meta[name="theme-color"]').content === expected,
      colour,
    );

  // Device preference of a signed-out user: light, then following the system.
  const light = await contextFor(devices["Pixel 7"]);
  await light.addInitScript(() =>
    localStorage.setItem("gelabber.theme", "light"),
  );
  const lightPage = await light.newPage();
  await lightPage.goto(url("/login"));
  await lightPage
    .getByRole("heading", { name: "Anmelden", exact: true })
    .waitFor();
  assert.deepEqual(await colours(lightPage), {
    meta: "#f8f5f0",
    page: "#f8f5f0",
  });
  await light.close();

  const system = await contextFor({
    ...devices["Pixel 7"],
    colorScheme: "light",
  });
  await system.addInitScript(() =>
    localStorage.setItem("gelabber.theme", "system"),
  );
  const systemPage = await system.newPage();
  await systemPage.goto(url("/login"));
  await systemPage
    .getByRole("heading", { name: "Anmelden", exact: true })
    .waitFor();
  assert.equal((await colours(systemPage)).meta, "#f8f5f0");
  await systemPage.emulateMedia({ colorScheme: "dark" });
  await follows(systemPage, "#17191a");
  await system.close();

  // Account theme: a custom palette from the server, then the same palette
  // from the paint cache with the bundle blocked, i.e. before React starts.
  const custom = {
    version: 1,
    id: "custom-00000000-0000-4000-8000-0000000000aa",
    name: "Smoke",
    mode: "light",
    style: "clear",
    colors: {
      background: "#d8e6f0",
      panel: "#cfdde8",
      surface: "#c3d2de",
      rail: "#c9d8e3",
      text: "#10202c",
      muted: "#40525f",
      accent: "#1f5f8b",
      border: "#aebfcc",
    },
  };
  const account = await contextFor(devices["Pixel 7"], {
    authenticated: true,
    themes: {
      version: 2,
      revision: 3,
      active: custom.id,
      system: { light: "light", dark: "dark" },
      useServerAccents: true,
      customThemes: [custom],
    },
  });
  const accountPage = await account.newPage();
  await accountPage.goto(url("/settings"));
  await follows(accountPage, "#d8e6f0");
  assert.equal((await colours(accountPage)).page, "#d8e6f0");
  await account.route("**/assets/*.js", (route) => route.abort());
  await accountPage.reload();
  assert.deepEqual(await colours(accountPage), {
    meta: "#d8e6f0",
    page: "#d8e6f0",
  });
  await account.close();
  console.log(
    "PASS: theme-color follows light, system and a custom account theme, also before the app starts",
  );
}

// A gateway that acknowledges subscriptions and delivers what the test says.
async function gatewayFor(context) {
  const sockets = new Set();
  const subscribed = new Set();
  const heads = new Map();
  // When each message was written, by its id: notifications carry it.
  const written = new Map();
  await context.routeWebSocket(/\/ws(\?|$)/, (socket) => {
    sockets.add(socket);
    socket.onMessage((raw) => {
      const frame = JSON.parse(raw);
      if (frame.op !== "s") return;
      subscribed.add(frame.c);
      socket.send(
        JSON.stringify({
          op: "ok",
          s: frame.s,
          c: frame.c,
          n: heads.get(frame.c) ?? 0,
        }),
      );
    });
  });
  return {
    subscribed: (...conversations) =>
      until(
        () => conversations.every((row) => subscribed.has(row.id)),
        "the app did not subscribe to its conversations",
      ),
    /** Delivers a message to every window and returns its id. */
    message(conversation, content) {
      const n = (heads.get(conversation.id) ?? 0) + 1;
      heads.set(conversation.id, n);
      const id = `00000000-0000-4000-8000-${String(n).padStart(8, "0")}${conversation.id.slice(-4)}`;
      written.set(id, new Date().toISOString());
      const frame = JSON.stringify({
        op: "e",
        t: "c",
        s: conversation.id,
        c: conversation.id,
        n,
        d: {
          id,
          channel_id: conversation.id,
          author: conversation.peer,
          content,
          created_at: written.get(id),
          edited_at: null,
          revision: 1,
          created_order: n,
          attachments: [],
          reactions: [],
          mentions: [],
          mention_everyone: false,
        },
      });
      for (const socket of sockets) socket.send(frame);
      return id;
    },
    /** When message `id` was written. */
    at: (id) => written.get(id),
  };
}

// From a gateway message to a notification on a phone, and what takes it away
// again. Headless Chromium never hides a page, so the page is told it is in
// the background; the gateway is the stand-in above. The rest is the real
// app: its decision, the worker registration and the browser's own list.
async function messageNotifications() {
  const context = await contextFor(devices["Pixel 7"], {
    authenticated: true,
    dms: [ADA, GRACE, LINUS],
  });
  await context.grantPermissions(["notifications"], { origin: origin.origin });
  const gateway = await gatewayFor(context);
  await context.addInitScript(() => {
    // "Benachrichtigung, wenn der Tab im Hintergrund ist" switched on.
    localStorage.setItem(
      "gelabber.media",
      JSON.stringify({ state: { desktopNotify: true }, version: 0 }),
    );
    let hidden = false;
    Object.defineProperty(document, "hidden", { get: () => hidden });
    Object.defineProperty(document, "visibilityState", {
      get: () => (hidden ? "hidden" : "visible"),
    });
    window.pwaBackground = (value) => {
      hidden = value;
      document.dispatchEvent(new Event("visibilitychange"));
    };
    // How often this window asks the browser for a notification.
    window.pwaAsked = 0;
    const show = ServiceWorkerRegistration.prototype.showNotification;
    ServiceWorkerRegistration.prototype.showNotification = function (...args) {
      window.pwaAsked++;
      return show.apply(this, args);
    };
  });
  const errors = [];
  const page = await context.newPage();
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(url(`/d/${ADA.id}`));
  await page.getByTestId("message-pane").waitFor();
  await controlled(page);
  await gateway.subscribed(ADA, GRACE, LINUS);
  // A notification that one window shows while another one lists them can be
  // missing from every later list (Chromium 153: 95 of 150 tries, none with
  // both under one lock). The app's windows show and list under a lock of
  // their own; the test lists under the same one, or its looking now and then
  // loses the notification it is waiting for.
  const shown = () =>
    page.evaluate(async (lock) => {
      const registration = await navigator.serviceWorker.getRegistration();
      return (
        await navigator.locks.request(lock, () =>
          registration.getNotifications(),
        )
      )
        .map(({ title, body, tag, data, silent, renotify }) => ({
          title,
          body,
          tag,
          data,
          silent,
          renotify,
        }))
        .sort((a, b) => a.tag.localeCompare(b.tag));
    }, `gelabber:notifications:${USER}`);
  const tags = async () =>
    (await shown()).map((notification) => notification.tag);
  const left = (count) =>
    until(
      async () => (await shown()).length === count,
      `expected ${count} notification(s) on screen`,
    );

  // In the foreground a message is a toast in the app, not a notification.
  gateway.message(GRACE, "Bist du da?");
  await page.getByText("Bist du da?").first().waitFor();
  await page.waitForTimeout(500);
  assert.deepEqual(await shown(), []);

  // On a phone (this is one, by its user agent) the notification sounds and
  // vibrates as the device is set, and again for a later message of the
  // conversation: nothing else tells of a message while the app is not in
  // front. Each one says how many messages it stands for (GEL-201), after
  // the message; a direct message is titled by its author (GEL-514).
  await page.evaluate(() => window.pwaBackground(true));
  const hallo = gateway.message(ADA, "Hallo");
  const nochDa = gateway.message(GRACE, "Noch da?");
  await left(2);
  assert.deepEqual(await shown(), [
    {
      title: "Ada",
      body: "Hallo",
      tag: `gelabber:${USER}:${ADA.id}`,
      data: {
        path: `/d/${ADA.id}`,
        user: USER,
        message: hallo,
        at: gateway.at(hallo),
        count: 1,
      },
      silent: false,
      renotify: true,
    },
    {
      title: "Grace",
      body: "Noch da?",
      tag: `gelabber:${USER}:${GRACE.id}`,
      data: {
        path: `/d/${GRACE.id}`,
        user: USER,
        message: nochDa,
        at: gateway.at(nochDa),
        count: 1,
      },
      silent: false,
      renotify: true,
    },
  ]);

  // A second app window starts, as after a tap when the phone had discarded
  // the app, and is reloaded. Each time it learns who is signed in and must
  // leave both notifications where they are.
  const both = [`gelabber:${USER}:${ADA.id}`, `gelabber:${USER}:${GRACE.id}`];
  const second = await context.newPage();
  second.on("pageerror", (error) => errors.push(error.message));
  // Not the start page: signed in, it opens the last conversation, and a
  // conversation on screen takes its notification away (checked below).
  await second.goto(url("/settings/appearance"));
  await second
    .getByRole("combobox", { name: /^Textgröße(?! der Nachrichten)/ })
    .waitFor();
  await second.waitForTimeout(500);
  assert.deepEqual(
    await tags(),
    both,
    "a starting app window must not close the notifications on screen",
  );
  await second.goto(url("/settings"));
  await second
    .getByRole("link", { name: "Darstellung", exact: true })
    .waitFor();
  await second.waitForTimeout(500);
  assert.deepEqual(await tags(), both);

  // Back through the app switcher instead of the tap: the conversation that
  // is on screen loses its notification, the other one keeps it.
  await page.evaluate(() => window.pwaBackground(false));
  await left(1);
  await page.waitForTimeout(500);
  assert.deepEqual(await tags(), [`gelabber:${USER}:${GRACE.id}`]);

  // Two windows of the app, as with the browser tab that stays behind after
  // installing. The one in front shows Ada's conversation, the one in the
  // background hears the same messages and decides from its own visibility.
  // (A toast in the second window first: it is connected and listening.)
  gateway.message(GRACE, "Hörst du mich?");
  await second.getByText("Hörst du mich?").first().waitFor();
  await second.evaluate(() => window.pwaBackground(true));
  const read = Date.now();
  gateway.message(ADA, "Liest du das gerade?");
  await page.getByText("Liest du das gerade?").first().waitFor();
  // What it does about Grace's message comes after what it did about Ada's.
  const undDu = gateway.message(GRACE, "Und du?");
  await until(
    async () => (await shown()).some(({ data }) => data.message === undDu),
    "a window in the background must still notify about other conversations",
  );
  // It replaces Grace's notification that still stood for "Noch da?" and
  // counts on from it: two messages ("Hörst du mich?" was a toast in front).
  assert.deepEqual(
    await shown(),
    [
      {
        title: "Grace",
        body: "Und du?\n2 neue Nachrichten",
        tag: `gelabber:${USER}:${GRACE.id}`,
        data: {
          path: `/d/${GRACE.id}`,
          user: USER,
          message: undDu,
          at: gateway.at(undDu),
          count: 2,
        },
        silent: false,
        renotify: true,
      },
    ],
    "a conversation that is on screen in another window must not raise a notification",
  );

  // The window in front moves on to Grace. Ada's next message is on nobody's
  // screen, and the window behind, which kept quiet about her a moment ago,
  // must not make her wait out its pause between two notifications for that.
  await page.evaluate(
    (path) => window.history.pushState({}, "", path),
    `/d/${GRACE.id}`,
  );
  await left(0);
  const intoThePause = Date.now() - read < 5000;
  const next = gateway.message(ADA, "Und jetzt?");
  await until(
    async () => (await shown()).some(({ data }) => data.message === next),
    "a message that was read in another window must not hold back the next notification",
  );
  if (!intoThePause)
    console.log(
      "NOTE: too slow to tell whether a message read in another window holds back the next notification (the pause of five seconds was over)",
    );

  // Both windows in the background, as with the phone in a pocket. Each of
  // them hears Linus, and the phone must sound once.
  const asked = async () =>
    (await page.evaluate(() => window.pwaAsked)) +
    (await second.evaluate(() => window.pwaAsked));
  const askedBefore = await asked();
  await page.evaluate(() => window.pwaBackground(true));
  const linus = gateway.message(LINUS, "Zwei Fenster");
  await until(
    async () => (await shown()).some(({ data }) => data.message === linus),
    "two windows in the background must still announce a message",
  );
  await page.waitForTimeout(500);
  assert.equal(
    (await asked()) - askedBefore,
    1,
    "two windows in the background must announce a message once",
  );
  await page.evaluate(() => window.pwaBackground(false));
  await second.evaluate(() => window.pwaBackground(false));
  // The signed-in app, its toasts and notifications ran under the policy.
  assert.deepEqual(await violations(page), []);
  assert.deepEqual(await violations(second), []);

  // Signing out in any window takes the account's notifications along.
  // Sign-out is an entry of the menu under the avatar, which a phone keeps
  // in the navigation drawer.
  await second.getByRole("button", { name: /^Navigation öffnen/ }).click();
  await second.locator(".user-panel-profile").first().click();
  await second.getByRole("menuitem", { name: "Abmelden", exact: true }).click();
  await second
    .getByRole("alertdialog", { name: "Von Gelabber abmelden?" })
    .getByRole("button", { name: "Abmelden", exact: true })
    .click();
  await second
    .getByRole("heading", { name: "Anmelden", exact: true })
    .waitFor();
  await left(0);
  assert.deepEqual(errors, []);
  await context.close();
  console.log(
    "PASS: gateway message in the background becomes an audible notification through the worker; a starting window keeps them, the conversation on screen and a sign-out withdraw them; a window in the background stays quiet about what another one shows and speaks up once that one has moved on, two of them announce a message once (scripted gateway and visibility)",
  );
}

async function notificationTap() {
  const context = await contextFor(devices["Pixel 7"], {
    authenticated: true,
    dms: [ADA, GRACE],
  });
  await context.grantPermissions(["notifications"], { origin: origin.origin });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(url("/settings"));
  await controlled(page);
  // What src/pwa/notifications.ts sends through the worker's registration.
  const show = (user, conversation) =>
    page.evaluate(
      async ({ user, conversation }) => {
        const registration = await navigator.serviceWorker.getRegistration();
        await registration.showNotification("Ada · DM", {
          body: "Hallo",
          silent: false,
          tag: `gelabber:${user}:${conversation}`,
          renotify: true,
          icon: "/icons/icon-192.png",
          data: { path: `/d/${conversation}`, user, message: "message-1" },
        });
        return (await registration.getNotifications()).map(
          (notification) => notification.tag,
        );
      },
      { user, conversation },
    );
  // A script-made event is not trusted: the browser refuses its waitUntil()
  // and the window focus. The rest of the worker's handler runs for real:
  // closing the notification, finding the app window, telling it where to go.
  const tap = () =>
    context.serviceWorkers()[0].evaluate(async () => {
      const [notification] = await self.registration.getNotifications();
      self.dispatchEvent(
        new NotificationEvent("notificationclick", { notification }),
      );
    });
  const shown = () =>
    page.evaluate(async () => {
      const registration = await navigator.serviceWorker.getRegistration();
      return (await registration.getNotifications()).length;
    });

  const conversation = ADA.id;
  assert.deepEqual(await show(USER, conversation), [
    `gelabber:${USER}:${conversation}`,
  ]);
  await page.evaluate(() => {
    window.pwaSamePage = true;
  });
  await tap();
  await page.waitForURL(url(`/d/${conversation}`));
  await page.getByTestId("message-pane").waitFor();
  assert.equal(
    await page.evaluate(() => window.pwaSamePage),
    true,
    "a tap must change the route inside the running app, not reload it",
  );
  assert.equal(await shown(), 0, "a tapped notification must be closed");

  // Shown for another account: the tap leads nowhere.
  await show("someone-else", GRACE.id);
  await tap();
  await until(
    async () => (await shown()) === 0,
    "a tapped notification of another account must be closed too",
  );
  await page.waitForTimeout(300);
  assert.equal(page.url(), url(`/d/${conversation}`));
  assert.deepEqual(errors, []);
  await context.close();
  console.log(
    "PASS: notification through the worker registration, tap takes the running app to the conversation (synthetic tap event)",
  );
}

// Another app's share to the installed app (GEL-348), as Android sends it: a
// form posted to /share as a navigation. The system's share sheet is a device
// check.
const shareTo = (page, { text = "", link = "", files = [] }) =>
  page.evaluate(
    ([text, link, files]) => {
      const form = Object.assign(document.createElement("form"), {
        action: "/share",
        method: "post",
        enctype: "multipart/form-data",
      });
      const field = (name, value) =>
        form.append(
          Object.assign(document.createElement("input"), { name, value }),
        );
      field("text", text);
      field("url", link);
      const given = new DataTransfer();
      for (const [name, type] of files)
        given.items.add(new File([`bytes of ${name}`], name, { type }));
      const picked = Object.assign(document.createElement("input"), {
        type: "file",
        name: "files",
        multiple: true,
      });
      picked.files = given.files;
      form.append(picked);
      document.body.append(form);
      form.submit();
    },
    [text, link, files],
  );
const sharePicker = (page) => page.getByRole("dialog", { name: "Teilen in …" });
/** Picks `name` for the share, and waits for its text in the composer. */
async function pickForShare(page, conversation, text) {
  await sharePicker(page)
    .getByRole("option", { name: new RegExp(conversation.peer.name) })
    .click();
  await page.waitForURL(url(`/d/${conversation.id}`));
  const field = page.getByRole("combobox", { name: /^Nachricht an/ });
  await until(
    async () => (await field.inputValue()) === text,
    `the composer must hold what was shared: ${text}`,
  );
}
const PHOTO = ["foto.png", "image/png"];

async function shareTarget() {
  // Without a worker nginx takes the post, larger than its usual limit.
  const unclaimed = await fetch(url("/share"), {
    method: "POST",
    body: new Uint8Array(3 * 1024 * 1024),
    redirect: "manual",
  });
  assert.equal(unclaimed.status, 303, "a share without a worker");
  assert.equal(
    new URL(unclaimed.headers.get("location"), origin).pathname,
    "/",
  );
  secured(unclaimed, "POST /share");

  for (const authenticated of [true, false]) {
    const app = await contextFor(devices["Pixel 7"], {
      standalone: true,
      authenticated,
      dms: [ADA, GRACE],
    });
    const page = await app.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    const posted = [];
    page.on("request", (request) => {
      const { pathname } = new URL(request.url());
      if (request.method() === "POST" && pathname.startsWith("/api/"))
        posted.push(pathname);
    });
    await page.goto(url("/"));
    await controlled(page);
    await shareTo(page, {
      text: "Schau mal",
      link: "https://example.org/a",
      files: [PHOTO],
    });
    if (!authenticated) {
      await page.waitForURL(/\/login\?redirect=/);
      await page.getByLabel("E-Mail").fill("pwa@example.test");
      await page.getByLabel("Passwort", { exact: true }).fill("a password");
      await page.getByRole("button", { name: "Anmelden", exact: true }).click();
    }
    await sharePicker(page).getByText("foto.png").waitFor();
    assert.equal(new URL(page.url()).pathname, "/share");
    await pickForShare(page, ADA, "Schau mal\nhttps://example.org/a");
    await page
      .getByRole("list", { name: "Anhänge" })
      .getByText("foto.png")
      .waitFor();
    assert.deepEqual(
      posted.filter((path) => /channels|uploads|attachments/.test(path)),
      [],
      "nothing shared may leave the device before it is sent",
    );
    // Taken once: the page has nothing more to offer.
    await page.goto(url("/share"));
    await page.getByText("Es liegt nichts Geteiltes mehr bereit.").waitFor();
    assert.deepEqual(errors, []);
    await app.close();
  }
  console.log(
    "PASS: text, link and photo shared to the app reach the composer picked, signed in and after a sign-in, nothing sent; without a worker the start page",
  );
}

// An installed app whose worker knows no shares yet gets the new one. The
// previous one is this worker without that branch, or the file
// GELABBER_PWA_PREVIOUS_WORKER names (`git show v0.31.0:web/public/sw.js`).
async function workerUpdate() {
  const file = join(dist, "sw.js");
  const next = await readFile(file, "utf8");
  const named = process.env.GELABBER_PWA_PREVIOUS_WORKER;
  const previous = named
    ? await readFile(named, "utf8")
    : next.replace('request.method === "POST" &&', "false &&");
  assert.notEqual(previous, next, "the previous worker takes no shares");
  const app = await contextFor(devices["Pixel 7"], {
    standalone: true,
    authenticated: true,
    dms: [ADA],
  });
  await app.grantPermissions(["notifications"], { origin: origin.origin });
  try {
    await writeFile(file, previous);
    const page = await app.newPage();
    await page.goto(url(`/d/${ADA.id}`));
    await controlled(page);
    await page.evaluate(() => {
      window.stillRunning = true;
    });

    await writeFile(file, next);
    await page.evaluate(async () => {
      await (await navigator.serviceWorker.ready).update();
    });
    await until(
      () =>
        page.evaluate(async () =>
          Boolean((await navigator.serviceWorker.ready).waiting),
        ),
      "the new worker must be installed and wait",
    );
    // An app that runs, with a call or without, goes on undisturbed.
    assert.equal(await page.evaluate(() => window.stillRunning), true);
    const other = await app.newPage();
    await other.goto(url("/"));
    await shareTo(other, { text: "Zu früh" });
    await other.waitForURL(url("/"));
    await other.close();
    await page.close();

    let later;
    await until(async () => {
      later = await app.newPage();
      await later.goto(url("/"));
      const waiting = await later.evaluate(async () =>
        Boolean((await navigator.serviceWorker.ready).waiting),
      );
      if (waiting) await later.close();
      return !waiting;
    }, "the new worker must take over once the app was closed");
    await shareTo(later, { text: "Nach dem Update" });
    await pickForShare(later, ADA, "Nach dem Update");
    const titles = await later.evaluate(async () => {
      const registration = await navigator.serviceWorker.ready;
      await registration.showNotification("Ada", { tag: "t" });
      return (await registration.getNotifications()).map(({ title }) => title);
    });
    assert.deepEqual(titles, ["Ada"], "notifications after the update");
    await app.setOffline(true);
    await later.reload();
    await later
      .getByRole("heading", { name: "Gerade keine Verbindung" })
      .waitFor();
  } finally {
    await writeFile(file, next);
    await app.close();
  }
  console.log(
    `PASS: ${named ? "the named previous" : "a previous"} worker is replaced once the app was closed, an open app is not reloaded; shares, notifications and the offline page work after it`,
  );
}

// The app after a server upgrade. A real browser profile with its HTTP cache
// and no request routing (routing would switch the cache off). The first
// build's shell is given an old date, as on a server that has been running
// for weeks: a browser that is allowed to keep it then treats it as fresh for
// days and never asks for the new one.
//
// Going back to the app stands for every load that takes a stored copy
// without asking the server, whatever its age: Chromium loads a tab restored
// at browser start and a discarded tab coming back the same way. Under
// `no-cache` this step starts the old client. (Playwright runs Chromium
// without the back/forward cache, so going back builds the document anew
// instead of reviving the page that was left.)
async function secondDeployment() {
  const indexFile = join(dist, "index.html");
  const html = await readFile(indexFile, "utf8");
  assert.equal(
    await (await get("/index.html")).text(),
    html,
    `the server at ${origin.origin} does not serve ${dist}; set GELABBER_PWA_DIST`,
  );
  const entry = html.match(/<script[^>]*\ssrc="\/assets\/([^"]+\.js)"/)?.[1];
  assert(entry, "no entry script in the shell");
  const nextEntry = entry.replace(/\.js$/, "-next.js");
  const { atime, mtime } = await stat(indexFile);
  const weeksAgo = new Date(Date.now() - 30 * 24 * 60 * 60 * 1000);
  const profile = await mkdtemp(join(tmpdir(), "gelabber-pwa-smoke-"));
  const previous = await mkdtemp(join(tmpdir(), "gelabber-pwa-previous-"));
  const entryOf = (page) =>
    page.evaluate(
      () =>
        new URL(document.querySelector('script[type="module"]').src).pathname,
    );
  const started = (page) =>
    page.waitForFunction(
      () => document.getElementById("root").childElementCount > 0,
    );
  const failures = [];
  const watched = (page) => {
    page.on("console", (message) => {
      if (message.type() === "error") failures.push(message.text());
    });
    return page;
  };
  // Another site, to leave the app for and come back from.
  const elsewhere = createServer((_request, response) => {
    response.writeHead(200, {
      "content-type": "text/html",
      "cache-control": "no-store",
    });
    response.end("<!doctype html><title>Elsewhere</title>");
  });
  await new Promise((resolve) => elsewhere.listen(0, "127.0.0.1", resolve));
  let context;
  try {
    await utimes(indexFile, weeksAgo, weeksAgo);
    context = await chromium.launchPersistentContext(profile, launch);
    let page = watched(await context.newPage());
    await page.goto(url("/login"));
    await started(page);
    await controlled(page);
    assert.equal(await entryOf(page), `/assets/${entry}`);
    await page.goto(`http://127.0.0.1:${elsewhere.address().port}/`);

    // Deploy: same code under a new hashed name, the old file is gone. The
    // image build writes the difference to it (GEL-1061).
    await mkdir(join(previous, "old"));
    await cp(join(dist, "assets", entry), join(previous, "old", entry));
    for (const folder of [["assets"], ["br", "assets"]])
      await rename(
        join(dist, ...folder, entry),
        join(dist, ...folder, nextEntry),
      );
    await writeDifferences(dist, previous);
    await writeFile(indexFile, html.replace(entry, nextEntry));

    const script = page.waitForResponse(url(`/assets/${nextEntry}`));
    await page.goBack();
    assert.equal(page.url(), url("/login"));
    assert.equal(
      (await (await script).allHeaders())["content-encoding"],
      "dcz",
      "a browser with the old build must get the new entry as a difference to it",
    );
    assert.equal(
      await entryOf(page),
      `/assets/${nextEntry}`,
      "going back to the app after a deployment must load the new shell, not a copy the browser kept",
    );
    await started(page);
    await context.close();

    context = await chromium.launchPersistentContext(profile, launch);
    page = watched(await context.newPage());
    await page.goto(url("/login"));
    assert.equal(
      await entryOf(page),
      `/assets/${nextEntry}`,
      "the next launch after a deployment must load the new shell",
    );
    await started(page);
    await page.reload();
    await started(page);
    assert.equal(await entryOf(page), `/assets/${nextEntry}`);
    assert.deepEqual(
      failures.filter((text) => /module script|MIME/i.test(text)),
      [],
    );
    // A tab that still runs the old shell gets a plain 404 for its chunk.
    assert.equal((await get(`/assets/${entry}`)).status, 404);
  } finally {
    await context?.close().catch(() => {});
    elsewhere.close();
    elsewhere.closeAllConnections();
    for (const folder of [["assets"], ["br", "assets"]])
      await rename(
        join(dist, ...folder, nextEntry),
        join(dist, ...folder, entry),
      ).catch(() => {});
    await rm(join(dist, "dcz"), { recursive: true, force: true });
    await writeFile(indexFile, html);
    await utimes(indexFile, atime, mtime);
    await rm(profile, { recursive: true, force: true });
    await rm(previous, { recursive: true, force: true });
  }
  console.log(
    "PASS: second deployment with new asset names is loaded, as a difference to the old one, when going back to the app, on the next launch and after reload; removed chunk is a 404",
  );
}

try {
  await serving();
  await encodings();
  await androidInstallAndOffline();
  await manifestBehindAccessProxy();
  await installPanelPlacement();
  await themeColour();
  await messageNotifications();
  await notificationTap();
  await savedConversations();
  await shareTarget();
  await workerUpdate();
  await secondDeployment();
} finally {
  await browser.close();
}
