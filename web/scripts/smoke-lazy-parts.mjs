// Lazy parts in a real engine, without a server: headless Chromium runs the
// built app from a made-up origin; its files, /api and the gateway are
// answered from here. It checks what the unit tests cannot see:
//  - the first screen asks for none of the lazy chunks, and the workspace
//    fetches all of them once the browser is idle;
//  - voice room, a settings area and the server settings render through
//    their parts;
//  - a chunk the server no longer has (as after a deploy) shows an error in
//    place, with no automatic reload, and "Seite neu laden" recovers.
// Run in web/: node scripts/smoke-lazy-parts.mjs
// GELABBER_WEB_DIST names an app already built (scripts/built-app.mjs).
// GELABBER_LAZY_BROWSER_EXECUTABLE names a Chromium other than Playwright's.
/* global process, console, window, URL, performance */
import assert from "node:assert/strict";
import { readFile, readdir } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { builtApp } from "./built-app.mjs";

const web = fileURLToPath(new URL("..", import.meta.url));
// Every lazy part of the app, by the module its chunk is named after: each
// `lazyPart(() => import("./X.tsx")...)` in src. A new part joins by itself.
const parts = [];
for (const file of await readdir(join(web, "src"), { recursive: true })) {
  if (!/\.tsx?$/.test(file) || /\.test\.tsx?$/.test(file)) continue;
  const text = await readFile(join(web, "src", file), "utf8");
  for (const [, module] of text.matchAll(
    /lazyPart\(\s*\(\)\s*=>\s*import\("[^"]*\/(\w+)\.tsx?"\)/g,
  ))
    parts.push(module);
}
assert.ok(parts.length > 0, "found no lazyPart() in src");
const partChunk = new RegExp(`/(${parts.join("|")})-[^/]*\\.js$`);
const ORIGIN = "https://lazy.test";
const id = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const ME = id(6),
  JONAS = id(7),
  SERVER = id(101),
  TEXT = id(201),
  VOICE = id(202);
const AT = "2026-01-01T00:00:00Z";
const permissions = [
  "send_messages",
  "send_files",
  "join_voice",
  "manage_server",
];
const server = {
  id: SERVER,
  name: "Wohnzimmer",
  owner_id: ME,
  icon_url: null,
  created_at: AT,
  role: "owner",
  permissions,
  member_permissions: permissions,
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  default_notify_level: "all",
  afk_channel_id: null,
  afk_timeout_s: 900,
  system_channel_id: null,
  banner_url: null,
  description: "",
  role_choice: false,
  join_approval: false,
  join_request_prompt: null,
  join_message_required: false,
  needs_rules: false,
  rail_folder: null,
  stats_since: "2026-12-21T00:00:00Z",
  adult: false,
  adult_notice: false,
  accent: null,
  whiteboard: true,
  webhooks: true,
};
const channel = (cid, name, kind) => ({
  id: cid,
  server_id: SERVER,
  category_id: null,
  name,
  kind,
  created_at: AT,
  limited: false,
  role_ids: [],
  user_limit: null,
  audio_quality: "standard",
  topic: null,
  content_warning: null,
});
const person = (uid, name) => ({ id: uid, name, avatar_url: null });
/** A member as `GET /api/servers/{id}` lists them. */
const member = (userId, name, role) => ({
  user_id: userId,
  name,
  username: name.toLowerCase(),
  avatar_url: null,
  joined_at: AT,
  deactivated: false,
  bot: false,
  status_text: null,
  accent_color: null,
  avatar_decoration: null,
  role_ids: [],
  role,
});
const detail = {
  ...server,
  categories: [],
  channels: [
    channel(TEXT, "allgemein", "text"),
    channel(VOICE, "Sofa", "voice"),
  ],
  members: [member(ME, "Lena", "owner"), member(JONAS, "Jonas", "member")],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};
function answer(path) {
  if (path === "/api/auth/session")
    return {
      user: {
        ...person(ME, "Lena"),
        email: "lena@example.test",
        username: "lena",
        username_chosen: true,
        created_at: AT,
        bio: null,
        pronouns: null,
        status_text: null,
        accent_color: null,
        banner_color: null,
        banner_url: null,
        avatar_decoration: null,
        locale: "de",
      },
      csrf_token: "a".repeat(64),
      operator: false,
    };
  if (path === "/api/servers") return [server];
  if (path === `/api/servers/${SERVER}`) return detail;
  if (
    path === "/api/dms" ||
    path === "/api/dms/requests" ||
    path === "/api/messages/unread" ||
    path === "/api/notification-settings" ||
    path === "/api/category-notification-settings" ||
    path === "/api/users/me/blocks"
  )
    return [];
  // The DM button counts the requests that wait (GEL-242).
  if (path === "/api/friends")
    return { friends: [], incoming: [], outgoing: [] };
  if (path === "/api/notification-privacy")
    return { hide_content: false, reactions: "dms", live_notices: true };
  if (path === "/api/me/themes/v2")
    return {
      version: 2,
      revision: 1,
      active: "dark",
      system: { light: "light", dark: "dark" },
      useServerAccents: true,
      customThemes: [],
    };
  if (path.endsWith("/messages")) return { messages: [], has_more: false };
  if (
    path.endsWith("/invites") ||
    path.endsWith("/bans") ||
    path.endsWith("/members/joins")
  )
    return [];
  return {};
}
const { out, files, remove } = await builtApp("lazy");
let browser;
const problems = [];
try {
  browser = await chromium.launch({
    executablePath: process.env.GELABBER_LAZY_BROWSER_EXECUTABLE || undefined,
    headless: true,
  });
  async function open(path, block, { queueIdle = false } = {}) {
    const context = await browser.newContext({
      viewport: { width: 1280, height: 800 },
      locale: "de-DE",
      serviceWorkers: "block",
    });
    const requested = [];
    const blocked = { on: !!block };
    await context.route("**/*", async (route) => {
      const url = new URL(route.request().url());
      if (url.origin !== ORIGIN) return route.abort();
      if (url.pathname.startsWith("/api/"))
        return route.fulfill({
          contentType: "application/json",
          body: JSON.stringify(answer(url.pathname)),
        });
      requested.push(url.pathname);
      if (blocked.on && block?.test(url.pathname))
        return route.fulfill({ status: 404, body: "gone" });
      return route.fulfill({
        path: join(out, files.has(url.pathname) ? url.pathname : "index.html"),
      });
    });
    await context.routeWebSocket(/\/ws(\?|$)/, (socket) =>
      socket.onMessage((raw) => {
        const f = JSON.parse(raw);
        if (f.op === "s")
          socket.send(JSON.stringify({ op: "ok", s: f.s, c: f.c, n: 0 }));
      }),
    );
    // The browser's idle callbacks wait until the test lets them run, so
    // what the first screen asks for is told apart from the idle preload.
    if (queueIdle)
      await context.addInitScript(() => {
        const queued = new Map();
        let next = 0;
        window.requestIdleCallback = (callback) => {
          queued.set(++next, callback);
          return next;
        };
        window.cancelIdleCallback = (id) => queued.delete(id);
        window.releaseIdle = () => {
          const callbacks = [...queued.values()];
          queued.clear();
          for (const callback of callbacks)
            callback({ didTimeout: false, timeRemaining: () => 50 });
        };
      });
    const page = await context.newPage();
    page.setDefaultTimeout(15_000);
    page.on("pageerror", (e) => problems.push(e.message));
    await page.goto(`${ORIGIN}${path}`);
    return { context, page, requested, blocked };
  }
  // 1. Text channel: the first screen asks for no lazy chunk, and the
  // workspace fetches all of them once the browser is idle.
  {
    const { context, page, requested } = await open(
      `/s/${SERVER}/c/${TEXT}`,
      undefined,
      { queueIdle: true },
    );
    await page.locator(".lr-composer textarea").waitFor();
    assert.deepEqual(
      requested.filter((p) => partChunk.test(p)),
      [],
      "the first screen asked for lazy chunks",
    );
    await page.evaluate(() => window.releaseIdle());
    // The workspace preloads every part once the browser is idle. On a
    // timeout the comparison below names the parts that did not come.
    await page
      .waitForFunction(
        (names) =>
          names.every((name) =>
            performance
              .getEntriesByType("resource")
              .some((entry) =>
                new RegExp(`/${name}-[^/]*\\.js$`).test(entry.name),
              ),
          ),
        parts,
      )
      .catch(() => {});
    const late = requested.filter((p) => partChunk.test(p));
    assert.deepEqual(
      late.map((p) => /\/(\w+)-[^/]*$/.exec(p)[1]).sort(),
      [...parts].sort(),
      `idle preload fetched ${late}`,
    );
    console.log(
      "PASS: idle preload fetched",
      late.map((p) => /\/(\w+)-[^/]*$/.exec(p)[1]).join(", "),
    );
    await context.close();
  }
  // 2. Voice channel, settings area, server settings render through their parts.
  {
    const { context, page } = await open(`/s/${SERVER}/c/${VOICE}`);
    await page.locator(".voice-room").waitFor();
    console.log("PASS: voice channel shows the voice room");
    await page.goto(`${ORIGIN}/settings/appearance`);
    await page
      .getByRole("combobox", { name: /^Textgröße(?! der Nachrichten)/ })
      .waitFor();
    console.log("PASS: settings area renders");
    await page.goto(`${ORIGIN}/s/${SERVER}/settings`);
    await page
      .getByRole("heading", { level: 1, name: /Servereinstellungen/ })
      .waitFor();
    console.log("PASS: server settings render");
    await context.close();
  }
  // 3. A chunk the server no longer has: the error in place, no reload.
  {
    const { context, page, blocked } = await open(
      `/settings/appearance`,
      /SettingsAreaContent-/,
    );
    await page
      .getByRole("heading", { level: 2, name: "Darstellung" })
      .waitFor();
    await page.evaluate(() => {
      window.__marker = 1;
    });
    await page
      .getByText("Dieser Bereich konnte nicht geladen werden.")
      .waitFor();
    await page.waitForTimeout(1500);
    assert.equal(
      await page.evaluate(() => window.__marker),
      1,
      "the page reloaded by itself",
    );
    assert.ok(
      await page.getByRole("button", { name: "Seite neu laden" }).isVisible(),
    );
    // The sidebar and header still work.
    assert.ok(
      await page
        .getByRole("navigation", { name: "Einstellungsbereiche" })
        .isVisible(),
    );
    blocked.on = false;
    await page.getByRole("button", { name: "Seite neu laden" }).click();
    await page
      .getByRole("combobox", { name: /^Textgröße(?! der Nachrichten)/ })
      .waitFor();
    console.log(
      "PASS: a missing chunk shows the error in place, no automatic reload; the reload button recovers",
    );
    await context.close();
  }
  assert.deepEqual(problems, [], "the page reported errors");
  console.log(
    `PASS: no page errors, ${browser.browserType().name()} ${browser.version()}`,
  );
} finally {
  await browser?.close();
  await remove();
}
