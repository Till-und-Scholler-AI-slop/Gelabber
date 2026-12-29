// Phone layout in a real engine, without a server, an account or the
// network: headless Chromium with a touch screen runs the built app from a
// made-up origin; its files, /api and the gateway are answered from here.
// It checks what the unit tests cannot see:
//  - the composer sized by script (field-sizing switched off, the way of iOS
//    before 26.2): the message list stays at its end while a draft wraps and
//    is sent, and the field is as tall as the stylesheet makes it, also
//    after the phone was turned;
//  - a phone on its side in a call whose sound the browser blocks: "Ton
//    starten" is on screen in the call bar;
//  - a phone's call bar explains on a tap that going live needs a computer,
//    and gives that control up before any other moves off screen (GEL-352);
//  - on a desktop, the user panel and the call bar form one strip, and the
//    bar's controls keep one height whether they are on or off;
//  - upright, only the navigation drawer's button is at the top left of a
//    text channel and of the settings (GEL-89);
//  - the browser's own touch: a finger scrolls the messages up and down and
//    swipes one to the left to answer it, and drags a sheet down to close it
//    (GEL-341); held on a link it opens the menu with the link's entries, and
//    a tap shows a message's full date or copies its inline code (GEL-343).
// WebKit itself is not covered here; real phones remain device checks.
// Run in web/: node scripts/smoke-phone-layout.mjs
// GELABBER_PHONE_BROWSER_EXECUTABLE names a Chromium other than Playwright's.
/* global process, console, window, document, navigator, CSS, MediaDevices, URL, innerHeight, getComputedStyle, requestAnimationFrame */
import assert from "node:assert/strict";
import { mkdtemp, readFile, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, devices } from "playwright";
import { build } from "vite";

const web = fileURLToPath(new URL("..", import.meta.url));
// Secure, as the session's Web Locks need it, and without a server behind it.
const ORIGIN = "https://phone.test";
/** Built next to the app and loaded into its page: `window.smokeCall`. */
const PAGE = "scripts/smoke-phone-layout.page.mjs";

const id = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const ME = id(6);
const JONAS = id(7);
const SERVER = id(101);
const TEXT = id(201);
const VOICE = id(202);
const AT = "2026-01-01T00:00:00Z";
const permissions = ["send_messages", "send_files", "join_voice", "camera"];
const server = {
  id: SERVER,
  name: "Wohnzimmer",
  owner_id: JONAS,
  icon_url: null,
  created_at: AT,
  role: "member",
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
const channel = (channelId, name, kind) => ({
  id: channelId,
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
const person = (userId, name) => ({ id: userId, name, avatar_url: null });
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
    // More than the sidebar of a phone on its side has room for.
    ...Array.from({ length: 8 }, (_, i) =>
      channel(id(210 + i), `spiel-${i}`, "text"),
    ),
  ],
  members: [member(ME, "Lena", "member"), member(JONAS, "Jonas", "owner")],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};
// More history than fits the screen, so the list has an end to stay at.
const history = Array.from({ length: 24 }, (_, i) => ({
  id: id(1000 + i),
  revision: 1,
  created_order: i + 1,
  channel_id: TEXT,
  author: i % 2 ? person(ME, "Lena") : person(JONAS, "Jonas"),
  content: `Nachricht ${i}: etwas Text, der auf dem Handy in die nächste Zeile umbricht.${
    i === 21 ? " Mit `npm test` und https://example.org/regeln" : ""
  }`,
  created_at: new Date(Date.UTC(2026, 0, 1, 17, i)).toISOString(),
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
}));

function answer(path, method, body) {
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
  if (path === `/api/channels/${TEXT}/messages`)
    return method === "GET"
      ? { messages: history, has_more: false }
      : {
          ...history[0],
          id: id(9000),
          created_order: history.length + 1,
          author: person(ME, "Lena"),
          content: JSON.parse(body ?? "{}").content ?? "",
          created_at: new Date(Date.UTC(2026, 0, 1, 18)).toISOString(),
        };
  if (path.endsWith("/read"))
    return {
      channel_id: TEXT,
      server_id: SERVER,
      read_message_id: history.at(-1).id,
      read_at: AT,
      read_order: history.at(-1).created_order,
      membership_at: AT,
      latest_order: history.at(-1).created_order,
      unread_count: 0,
      mention_count: 0,
      level: "all",
      muted: false,
      muted_until: null,
      suppress_everyone: false,
      content_hidden: false,
    };
  return {};
}

const out = await mkdtemp(join(tmpdir(), "gelabber-phone-layout-"));
/** What the build wrote, as the paths a browser asks for. */
let files;
/** Where the build put PAGE. */
let callState;
let browser;

const UPRIGHT = { width: 390, height: 664 };
const SIDEWAYS = { width: 844, height: 390 };
/** What the pages reported, as [step, message]. */
const problems = [];
let step = "start";

/** A signed-in browser on the text channel. `inits` run before the app. */
async function browse(options, ...inits) {
  const context = await browser.newContext({
    ...options,
    locale: "de-DE",
    serviceWorkers: "block",
  });
  await context.route("**/*", (route) => {
    const request = route.request();
    const url = new URL(request.url());
    if (url.origin !== ORIGIN) return route.abort();
    if (url.pathname.startsWith("/api/"))
      return route.fulfill({
        contentType: "application/json",
        body: JSON.stringify(
          answer(url.pathname, request.method(), request.postData()),
        ),
      });
    // Any other path is a page of the app and gets its shell.
    return route.fulfill({
      path: join(out, files.has(url.pathname) ? url.pathname : "index.html"),
    });
  });
  await context.routeWebSocket(/\/ws(\?|$)/, (socket) => {
    socket.onMessage((raw) => {
      const frame = JSON.parse(raw);
      if (frame.op === "s")
        socket.send(JSON.stringify({ op: "ok", s: frame.s, c: frame.c, n: 0 }));
    });
  });
  await context.addInitScript(() => {
    // A ResizeObserver loop is reported to the window, not thrown.
    window.smokeErrors = [];
    window.addEventListener("error", (event) =>
      window.smokeErrors.push(event.message),
    );
  });
  for (const init of inits) if (init) await context.addInitScript(init);
  const page = await context.newPage();
  page.setDefaultTimeout(15_000);
  page.on("pageerror", (error) => problems.push([step, error.message]));
  await page.goto(`${ORIGIN}/s/${SERVER}/c/${TEXT}`);
  await page.locator(".lr-composer textarea").waitFor();
  await page.getByText(history.at(-1).content).waitFor();
  await frames(page);
  return { context, page };
}

/** A signed-in phone on the text channel. `init` runs before the app. */
async function phone(viewport, init) {
  const device = await browse(
    { ...devices["iPhone 13"], viewport },
    () => {
      // A phone's browser shares no screen; the call controls follow that.
      delete MediaDevices.prototype.getDisplayMedia;
    },
    init,
  );
  const { page } = device;
  assert.ok(
    await page.evaluate(() => window.matchMedia("(pointer: coarse)").matches),
    "the emulated phone has no touch pointer",
  );
  assert.equal(
    await page.evaluate(
      () => getComputedStyle(document.documentElement).overscrollBehaviorY,
    ),
    "none",
    "pulling down could reload the app and drop a call",
  );
  return device;
}

/** Lets layout, observers and the frames they ask for run. */
const frames = (page, count = 4) =>
  page.evaluate(async (left) => {
    while (left-- > 0) await new Promise(requestAnimationFrame);
  }, count);

async function done({ context, page }) {
  for (const message of await page.evaluate(() => window.smokeErrors))
    problems.push([step, message]);
  await context.close();
}

/** The list against its end, the composer's field, the newest message. */
const chat = (page) =>
  page.evaluate(() => {
    const log = document.querySelector('[role="log"]');
    const field = document.querySelector(".lr-composer textarea");
    const last = [...document.querySelectorAll(".lr-message-row")].at(-1);
    return {
      fromEnd: Math.round(log.scrollHeight - log.scrollTop - log.clientHeight),
      pill: document.querySelector(".lr-jump-latest") !== null,
      field: field.offsetHeight,
      byScript: field.style.height !== "",
      sizing: getComputedStyle(field).fieldSizing,
      newest: last?.querySelector(".lr-message-text")?.textContent ?? "",
      newestBelowList: last
        ? Math.round(
            last.getBoundingClientRect().bottom -
              log.getBoundingClientRect().bottom,
          )
        : null,
    };
  });

async function atEnd(page, when) {
  await frames(page);
  const state = await chat(page);
  assert.ok(
    state.fromEnd <= 1 && !state.pill,
    `${when}: the list is ${state.fromEnd}px from its end${state.pill ? ' and offers "Zu den neuesten Nachrichten"' : ""}`,
  );
  return state;
}

const DRAFT =
  "Das ist ein Satz, der auf dem Handy in die zweite Zeile umbricht, dann weitergeht bis zur dritten und danach noch ein Stück in die vierte Zeile hinein.";

/** Types DRAFT word by word, turns the phone and back, sends by tap.
 * Returns the field's height after each step. */
async function draft(byScript) {
  const who = byScript ? "script" : "stylesheet";
  const device = await phone(
    UPRIGHT,
    byScript &&
      (() => {
        // A browser without field-sizing: unknown to script and stylesheet.
        const supports = CSS.supports.bind(CSS);
        CSS.supports = (...query) =>
          !String(query[0]).includes("field-sizing") && supports(...query);
        document.addEventListener("DOMContentLoaded", () => {
          const style = document.createElement("style");
          style.textContent = "textarea { field-sizing: fixed !important; }";
          document.head.append(style);
        });
      }),
  );
  const { page } = device;
  const start = await atEnd(page, `${who}, channel opened`);
  assert.equal(start.byScript, byScript, `${who}: who sizes the field`);
  assert.equal(start.sizing, byScript ? "fixed" : "content");
  const heights = [start.field];

  await page.tap(".lr-composer textarea");
  for (const [index, word] of DRAFT.split(" ").entries()) {
    await page.keyboard.type(index ? ` ${word}` : word, { delay: 5 });
    heights.push((await atEnd(page, `${who}, after "${word}"`)).field);
  }
  assert.ok(
    Math.max(...heights) >= 34 + 3 * 22,
    `${who}: the draft was meant to wrap into four lines or more, heights ${heights}`,
  );

  // On its side the same draft takes fewer lines, upright as many as
  // before; 320px wide it is more than the field may show.
  for (const viewport of [SIDEWAYS, UPRIGHT, { ...UPRIGHT, width: 320 }]) {
    await page.setViewportSize(viewport);
    heights.push((await atEnd(page, `${who}, ${viewport.width}px wide`)).field);
  }
  await page.setViewportSize(UPRIGHT);
  await atEnd(page, `${who}, upright again`);

  await page.tap(".lr-composer-send");
  await page.locator(".lr-message-row").last().getByText(DRAFT).waitFor();
  const sent = await atEnd(page, `${who}, after sending`);
  assert.equal(sent.newest, DRAFT);
  assert.ok(
    sent.newestBelowList <= 1,
    `${who}: the sent message ends ${sent.newestBelowList}px below the list`,
  );
  heights.push(sent.field);
  await done(device);
  return heights;
}

/** Upright, the page's top left holds the navigation drawer's button and
 * no other: the fold button of wide screens stays hidden there, in a text
 * channel as in the settings (GEL-89; d5b980bb fixed it once). */
async function topLeft() {
  const device = await phone(UPRIGHT);
  const { page } = device;
  for (const [where, path] of [
    ["text channel", null],
    ["settings", "/settings"],
  ]) {
    if (path) {
      await page.goto(`${ORIGIN}${path}`);
      await page.locator(".workspace-navigation-trigger").waitFor();
      await frames(page);
    }
    const found = await page.evaluate(() => {
      const shown = (selector) =>
        [...document.querySelectorAll(selector)].filter((element) => {
          const box = element.getBoundingClientRect();
          return (
            box.width > 0 &&
            box.height > 0 &&
            getComputedStyle(element).visibility !== "hidden"
          );
        }).length;
      const trigger = document.querySelector(".workspace-navigation-trigger");
      const box = trigger?.getBoundingClientRect();
      const corner = box
        ? document.elementFromPoint(box.left + 4, box.top + 4)
        : null;
      return {
        fold: shown(".channel-list-toggle"),
        trigger: shown(".workspace-navigation-trigger"),
        at: box ? [Math.round(box.left), Math.round(box.top)] : null,
        own: Boolean(trigger?.contains(corner)),
      };
    });
    assert.equal(found.fold, 0, `${where}: the fold button is on screen`);
    assert.equal(found.trigger, 1, `${where}: no navigation button`);
    assert.ok(
      found.at[0] < 24 && found.at[1] < 24 && found.own,
      `${where}: the navigation button is not alone at the top left (${found.at})`,
    );
  }
  await done(device);
}

/** One finger from the middle of an element along `way`, a list of
 * distances from there, as the browser's own touch input: the page scrolls
 * and taps by it. Waits before it lifts, so that it ends as no flick. */
async function finger(page, target, ...way) {
  const box = await target.boundingBox();
  const input = await page.context().newCDPSession(page);
  const touch = (type, [dx, dy] = []) =>
    input.send("Input.dispatchTouchEvent", {
      type,
      touchPoints:
        dx === undefined
          ? []
          : [
              {
                x: box.x + box.width / 2 + dx,
                y: box.y + box.height / 2 + dy,
              },
            ],
    });
  await touch("touchStart", [0, 0]);
  let [x, y] = [0, 0];
  for (const [toX, toY] of way) {
    for (let step = 1; step <= 8; step++)
      await touch("touchMove", [
        x + ((toX - x) * step) / 8,
        y + ((toY - y) * step) / 8,
      ]);
    [x, y] = [toX, toY];
  }
  await page.waitForTimeout(150);
  return async () => {
    await touch("touchEnd");
    await input.detach();
  };
}

/** Swiping a message and dragging its menu, with scrolling as it was. */
async function gestures() {
  const device = await phone(UPRIGHT);
  const { page } = device;
  const list = page.locator('[role="log"]');
  const scrolled = () => list.evaluate((log) => Math.round(log.scrollTop));
  const row = page.locator(".lr-message-row").filter({
    hasText: "Nachricht 21:",
  });
  const text = row.locator(".lr-message-text");
  const at = (target) =>
    target.evaluate((element) => {
      const { left, top } = element.getBoundingClientRect();
      return [Math.round(left), Math.round(top)];
    });
  const bar = page.locator(".lr-composer-reply");

  // Up and down, also a little aslant, the finger scrolls and nothing else.
  const start = await scrolled();
  await (
    await finger(page, text, [20, 120])
  )();
  await page.waitForFunction(
    (from) => document.querySelector('[role="log"]').scrollTop < from - 60,
    start,
  );
  assert.equal(await bar.count(), 0, "scrolling started a reply");
  await page.locator(".lr-jump-latest").waitFor();
  await page.tap(".lr-jump-latest");
  await page.waitForFunction(() => {
    const log = document.querySelector('[role="log"]');
    return log.scrollHeight - log.scrollTop - log.clientHeight <= 1;
  });
  await frames(page);

  // A swipe that starts on a control does not press it as well.
  const [rest] = await at(row);
  const name = row.locator(".lr-message-author [data-person]");
  const lift = await finger(page, name, [-70, 5]);
  assert.equal((await at(row))[0], rest - 70, "the row is not at the finger");
  await lift();
  await bar.waitFor();
  // The finger also drifted down a little: that scrolled nothing.
  await atEnd(page, "after swiping a message");
  assert.ok(
    await page.evaluate(() =>
      document.activeElement.matches(".lr-composer textarea"),
    ),
    "the composer has no focus after a swipe",
  );
  assert.equal(
    await page.locator("dialog[open]").count(),
    0,
    "the swipe also pressed the author's name",
  );
  await page.waitForFunction(
    () => !document.querySelector(".lr-message-swipe"),
  );
  assert.equal((await at(row))[0], rest, "the row did not go back");

  // Held, the message opens its menu; the sheet goes with the finger.
  const sheet = page.locator(".ui-sheet");
  const held = await finger(page, text);
  await sheet.waitFor();
  await held();
  const grip = sheet.locator(".ui-sheet__grip");
  const settled = () =>
    sheet.evaluate((element) =>
      Promise.all(
        element.getAnimations().map((animation) => animation.finished),
      ),
    );
  await settled();
  const [, top] = await at(sheet);
  const early = await finger(page, grip, [0, 60]);
  assert.equal(
    (await at(sheet))[1],
    top + 60,
    "the sheet is not at the finger",
  );
  await early();
  await settled();
  assert.equal((await at(sheet))[1], top, "the sheet did not go back up");
  await (
    await finger(page, grip, [0, 160])
  )();
  await sheet.waitFor({ state: "detached" });

  // Held on a link, the menu starts with the link; lifting opens neither.
  const pressed = await finger(page, row.locator(".lr-md-link"));
  await sheet.getByRole("menuitem", { name: "Link öffnen" }).waitFor();
  await pressed();
  await settled();
  assert.match(
    await sheet.locator(".lr-message-menu").innerText(),
    /^https:\/\/example\.org\/regeln\s+Link kopieren\s+Link öffnen/,
    "the menu does not start with the link",
  );
  await sheet.getByRole("menuitem", { name: "Link öffnen" }).tap();
  const question = page.getByRole("alertdialog", {
    name: "Gelabber verlassen?",
  });
  await question.getByRole("button", { name: "Abbrechen" }).tap();
  await question.waitFor({ state: "detached" });

  // A tap on the time shows its date beside it, the next one closes it, also
  // on the line under another message's time: that one keeps its date.
  const date = page.getByRole("dialog", { name: "Datum und Uhrzeit" });
  await row.locator("time").tap();
  await date.getByText("Donnerstag, 1. Januar 2026").waitFor();
  assert.equal(await sheet.count(), 0, "the date opened as a sheet");
  await page.getByText("Nachricht 20:").tap();
  await date.waitFor({ state: "detached" });

  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await row.locator(".lr-md-code").tap();
  await page.locator(".ui-toast").getByText("Kopiert").waitFor();
  assert.equal(
    await page.evaluate(() => navigator.clipboard.readText()),
    "npm test",
  );
  await done(device);
}

const VOICE_STATES = {
  "in a call with a stream": {
    status: "joined",
    serverId: SERVER,
    channelId: VOICE,
    channelName: "Sofa",
    sourceSubscriptions: { [JONAS]: { s: true } },
  },
  "in a call": {
    status: "joined",
    serverId: SERVER,
    channelId: VOICE,
    channelName: "Sofa",
  },
};

const CALL_BAR = ".voice-session-dock";

/** Where the unblock row and the rows it shares the call bar with are. */
const call = (page) =>
  page.evaluate((selector) => {
    const box = (element) => {
      const rect = element?.getBoundingClientRect();
      return rect && rect.height > 0 ? rect : null;
    };
    const root = document.querySelector(selector);
    const button = root?.querySelector(".voice-session-playback button");
    const rect = box(button);
    return {
      button: rect && [Math.round(rect.top), Math.round(rect.bottom)],
      // Without scrolling: all of it on screen, and a tap near any of its
      // (rounded) corners is a tap on it.
      reachable:
        rect !== null &&
        rect.top >= 0 &&
        rect.bottom <= innerHeight &&
        [rect.left + 8, rect.right - 8].every((x) =>
          [rect.top + 8, rect.bottom - 8].every((y) =>
            button.contains(document.elementFromPoint(x, y)),
          ),
        ),
      others: [...(root?.children ?? [])]
        .filter((row) => !row.matches(".voice-session-playback"))
        .map((row) => box(row)?.top)
        .filter((top) => top !== undefined),
      height: innerHeight,
    };
  }, CALL_BAR);

async function blockedSound() {
  const sizes = [
    // The call bar sits at the bottom at every width.
    [844, 390],
    [915, 412],
    [740, 360],
    [667, 375],
    // Upright: the row keeps its place below the controls.
    [390, 664],
  ];
  for (const [width, height] of sizes) {
    const device = await phone({ width, height });
    const { page } = device;
    await page.addScriptTag({ type: "module", url: callState });
    await page.waitForFunction(() => window.smokeCall);
    for (const [name, state] of Object.entries(VOICE_STATES)) {
      await page.evaluate((next) => window.smokeCall(next), {
        ...state,
        playbackBlocked: true,
      });
      await page.locator(`${CALL_BAR} .voice-session-playback`).waitFor();
      await frames(page);
      // The call bar rises from the bottom edge when it opens; measure where
      // it comes to rest, not a frame of the way up.
      await page.evaluate(
        (selector) =>
          Promise.all(
            (document.querySelector(selector)?.getAnimations() ?? []).map(
              (animation) => animation.finished,
            ),
          ),
        CALL_BAR,
      );
      const seen = await call(page);
      const where = `${width}x${height}, ${name}`;
      assert.equal(
        await page
          .locator(CALL_BAR)
          .getByRole("button", { name: "Live-Ton", exact: true })
          .count(),
        state.sourceSubscriptions ? 1 : 0,
        `${where}: "Live-Ton" is there while a Live is watched, and only then`,
      );
      assert.ok(
        seen.reachable,
        `${where}: "Ton starten" at ${seen.button} is not on a screen ${seen.height}px high`,
      );
      if (height > width)
        assert.ok(
          seen.others.every((top) => top < seen.button[0]),
          `${where}: upright, the unblock row belongs below the controls`,
        );
    }
    await done(device);
  }
}

const IN_A_CALL = VOICE_STATES["in a call"];

/** The call bar's buttons that are drawn, which of them are not whole on the
 * screen or lie under another, and whether the status word is whole. */
const phoneBar = (page) =>
  page.evaluate(() => {
    const buttons = [
      ...document.querySelectorAll(
        ".voice-session-dock :is(.voice-controls button, .voice-call-view-open, .voice-control-leave)",
      ),
    ].filter((button) => button.getClientRects().length > 0);
    const name = (button) => button.getAttribute("aria-label");
    return {
      names: buttons.map(name),
      status: (() => {
        const word = document.querySelector(".voice-session-status strong");
        return word.scrollWidth <= word.clientWidth;
      })(),
      cut: buttons
        .filter((button) => {
          const box = button.getBoundingClientRect();
          const y = (box.top + box.bottom) / 2;
          return ![box.left + 2, box.right - 2].every((x) =>
            button.contains(document.elementFromPoint(x, y)),
          );
        })
        .map(name),
    };
  });

const GO_LIVE = "Live gehen, nur am Computer";
const CALL_VIEW = "Anrufansicht öffnen";

/** "Live gehen" on a phone (GEL-352): there wherever it fits, and never at
 * the cost of the controls that do something. */
async function goLiveOnPhone() {
  const device = await phone(UPRIGHT);
  const { page } = device;
  await page.addScriptTag({ type: "module", url: callState });
  await page.waitForFunction(() => window.smokeCall);
  const seat = { channelId: VOICE, muted: false, deafened: false };
  await page.evaluate((roster) => window.smokeRoster(roster), {
    [SERVER]: { [ME]: seat, [JONAS]: seat },
  });
  const inACall = { ...IN_A_CALL, connection: "connected" };
  const watching = {
    ...inACall,
    sourceSubscriptions: { [JONAS]: { s: true } },
  };
  const always = [
    "Stummschalten",
    "Eingabeeinstellungen",
    "Taubschalten",
    "Ausgabeeinstellungen",
    "Kamera",
    "Verlassen",
  ];
  for (const [width, height, state, fits, callView = true] of [
    [320, 568, inACall, true],
    // One button more, and the narrowest phone has no room left.
    [320, 568, watching, false],
    [360, 640, watching, true],
    [390, 664, watching, true],
    // On its side the controls share a row with the call's status and people.
    [568, 320, watching, false, false],
    [740, 360, watching, true],
    // The channel list takes its place beside the bar from 801px on.
    [844, 390, watching, false, false],
    [932, 430, watching, false],
    // A tablet has no call view.
    [1180, 820, watching, true, false],
  ]) {
    const where = `${width}x${height}${state === watching ? ", watching a Live" : ""}`;
    await page.setViewportSize({ width, height });
    await page.evaluate((next) => window.smokeCall(next), state);
    await page.locator(".voice-session-dock .voice-control-leave").waitFor();
    await frames(page);
    await page.evaluate(() =>
      Promise.all(
        document
          .querySelector(".voice-session-dock")
          .getAnimations()
          .map((animation) => animation.finished),
      ),
    );
    const bar = await phoneBar(page);
    assert.deepEqual(bar.cut, [], `${where}: controls cut off or covered`);
    if (fits) assert.ok(bar.status, `${where}: "Verbunden" is cut off`);
    assert.deepEqual(
      [...bar.names].sort(),
      [
        ...always,
        ...(state === watching ? ["Live-Ton"] : []),
        ...(fits ? [GO_LIVE] : []),
        ...(callView ? [CALL_VIEW] : []),
      ].sort(),
      `${where}: the call bar's controls`,
    );
  }
  await page.setViewportSize(UPRIGHT);
  // Forced: Playwright waits for a control marked unavailable to be enabled.
  await page.getByRole("button", { name: GO_LIVE }).tap({ force: true });
  await page
    .getByRole("dialog", { name: "Live gehen" })
    .getByText("Live gehen geht nur am Computer")
    .waitFor();
  await done(device);
}

/** The call view (GEL-350) on every size of phone: its title, who speaks and
 * its controls are on screen however many people are in the call, the
 * controls as large as a finger. */
async function callView() {
  const device = await phone(UPRIGHT);
  const { page } = device;
  await page.addScriptTag({ type: "module", url: callState });
  await page.waitForFunction(() => window.smokeCall);
  const seat = { channelId: VOICE, muted: false, deafened: false };
  const crowd = Array.from({ length: 20 }, (_, i) => id(300 + i));
  await page.evaluate((roster) => window.smokeRoster(roster), {
    [SERVER]: Object.fromEntries(
      [ME, JONAS, ...crowd].map((userId) => [userId, seat]),
    ),
  });
  const open = page.getByRole("button", { name: CALL_VIEW });
  const sheet = page.getByRole("dialog", { name: "Sofa" });
  for (const [width, height] of [
    [320, 568],
    [390, 664],
    [740, 360],
    [932, 430],
  ]) {
    const where = `${width}x${height}`;
    await page.setViewportSize({ width, height });
    await page.evaluate((next) => window.smokeCall(next), {
      ...IN_A_CALL,
      connection: "connected",
    });
    await open.waitFor();
    assert.equal(await sheet.count(), 0, `${where}: opened by itself`);
    await open.tap();
    await sheet.waitFor();
    await sheet.evaluate((element) =>
      Promise.all(element.getAnimations().map(({ finished }) => finished)),
    );
    await frames(page);
    const seen = await sheet.evaluate((element) => {
      const whole = (target) => {
        const box = target.getBoundingClientRect();
        const y = (box.top + box.bottom) / 2;
        return (
          box.top >= 0 &&
          box.bottom <= innerHeight &&
          [box.left + 8, box.right - 8].every((x) =>
            target.contains(document.elementFromPoint(x, y)),
          )
        );
      };
      const buttons = [
        ...element.querySelectorAll(".voice-call-view-controls button"),
      ];
      return {
        names: buttons.map((button) => button.getAttribute("aria-label")),
        hidden: [
          ...buttons,
          element.querySelector(".voice-call-view-speaking"),
        ].filter((target) => !whole(target)).length,
        small: buttons.filter((button) => {
          const box = button.getBoundingClientRect();
          return box.width < 44 || box.height < 44;
        }).length,
        // Nobody of the list shows below the controls.
        below: !element
          .querySelector(".voice-call-view-controls")
          .contains(document.elementFromPoint(40, innerHeight - 4)),
        sideways: element.scrollWidth > element.clientWidth,
      };
    });
    assert.deepEqual(
      seen,
      {
        names: ["Stummschalten", "Taubschalten", "Verlassen"],
        hidden: 0,
        small: 0,
        below: false,
        sideways: false,
      },
      `${where}: the call view`,
    );
    await sheet.getByRole("button", { name: "Verlassen" }).tap();
    await sheet.waitFor({ state: "detached" });
  }
  await done(device);
}

const DESK_STATES = {
  "in a call": IN_A_CALL,
  "with camera and Live on, muted": {
    ...IN_A_CALL,
    camera: true,
    sharing: true,
    muted: true,
  },
  "after the connection failed": { ...IN_A_CALL, connection: "failed" },
};

/** Where an element starts and ends on the page. */
const span = (page, selector) =>
  page.evaluate((target) => {
    const rect = document.querySelector(target).getBoundingClientRect();
    return [rect.top, rect.bottom];
  }, selector);

/** The call bar's colour next to the user panel's, and its controls. */
const callBar = (page) =>
  page.evaluate(() => {
    const dock = document.querySelector(".voice-session-dock");
    return {
      colours: [document.querySelector(".user-panel"), dock].map(
        (element) => getComputedStyle(element).backgroundColor,
      ),
      // The status left of them is text that opens the connection (#521),
      // not one of the controls.
      controls: [...dock.querySelectorAll("button")]
        .filter((button) => !button.closest(".voice-session-head"))
        .map((button) => [
          button.getAttribute("aria-label") ?? button.textContent,
          button.getBoundingClientRect().height,
          getComputedStyle(button).borderRadius,
        ]),
    };
  });

/** On a desktop the user panel and the call bar beside it are one strip:
 * one top line, height and colour, with the chat and the member list
 * ending on that line. The panel has that height before the call, so
 * nothing moves when it starts. Every control in the bar is as tall and as
 * round as the others, whichever state it is in. */
async function deskStrip() {
  const device = await browse({ viewport: { width: 1440, height: 900 } });
  const { page } = device;
  const panel = await span(page, ".user-panel");
  await page.addScriptTag({ type: "module", url: callState });
  await page.waitForFunction(() => window.smokeCall);
  const heights = new Set();
  for (const [name, state] of Object.entries(DESK_STATES)) {
    await page.evaluate((next) => window.smokeCall(next), state);
    await page.locator(".voice-session-dock .voice-control-leave").waitFor();
    await frames(page);
    // Measure where the bar comes to rest, not a frame of its way up.
    await page.evaluate(() =>
      Promise.all(
        document
          .querySelector(".voice-session-dock")
          .getAnimations()
          .map((animation) => animation.finished),
      ),
    );
    const dock = await span(page, ".voice-session-dock");
    assert.deepEqual(
      await span(page, ".user-panel"),
      panel,
      `${name}: the user panel moved`,
    );
    assert.deepEqual(
      dock,
      panel,
      `${name}: the call bar spans ${dock}, the user panel ${panel}`,
    );
    for (const above of [".lr-composer", ".member-panel"]) {
      const [, bottom] = await span(page, above);
      assert.equal(
        bottom,
        dock[0],
        `${name}: ${above} ends at ${bottom}, the strip starts at ${dock[0]}`,
      );
    }
    const bar = await callBar(page);
    assert.equal(
      bar.colours[0],
      bar.colours[1],
      `${name}: the user panel and the call bar differ in colour`,
    );
    const [, , round] = bar.controls[0];
    for (const [label, height, radius] of bar.controls) {
      heights.add(height);
      assert.equal(
        radius,
        round,
        `${name}: "${label}" has corners of ${radius}, the others ${round}`,
      );
    }
    assert.equal(
      heights.size,
      1,
      `${name}: the call bar's controls are ${[...heights].join("px, ")}px high`,
    );
  }
  await done(device);
}

try {
  // The app as it ships, and PAGE in the same build so both share modules.
  await build({
    root: web,
    logLevel: "error",
    build: {
      outDir: out,
      emptyOutDir: true,
      // Not public/ (27 MB): of it the pages ask only for the app icon,
      // which nothing here checks.
      copyPublicDir: false,
      manifest: true,
      rollupOptions: { input: [join(web, "index.html"), join(web, PAGE)] },
    },
  });
  files = new Set(
    (await readdir(out, { recursive: true })).map((name) => `/${name}`),
  );
  const manifest = JSON.parse(
    await readFile(join(out, ".vite/manifest.json"), "utf8"),
  );
  callState = `/${manifest[PAGE].file}`;
  browser = await chromium.launch({
    executablePath: process.env.GELABBER_PHONE_BROWSER_EXECUTABLE || undefined,
    // Never a window, and nothing on the desktop's session bus.
    headless: true,
    env: { ...process.env, DBUS_SESSION_BUS_ADDRESS: "disabled:" },
  });

  step = "draft";
  const stylesheet = await draft(false);
  console.log(
    `PASS: sized by the stylesheet, the list stays at its end (field up to ${Math.max(...stylesheet)}px)`,
  );
  step = "draft turning the phone";
  const script = await draft(true);
  console.log(
    "PASS: sized by script, the list stays at its end while a draft wraps, the phone turns and the message is sent",
  );
  assert.deepEqual(
    script,
    stylesheet,
    "the script sizes the field differently from the stylesheet",
  );
  console.log("PASS: the script's heights are the stylesheet's at every step");
  step = "top left";
  await topLeft();
  console.log(
    "PASS: upright, only the navigation button is at the top left, in a text channel and in the settings",
  );
  step = "gestures";
  await gestures();
  console.log(
    "PASS: a finger scrolls the messages, swipes one to answer it, drags its menu down to close it, holds a link for its entries, and taps the time and inline code",
  );
  step = "phone on its side";
  await blockedSound();
  console.log(
    'PASS: "Ton starten" is on screen on a phone on its side, in the call bar',
  );
  step = "go live on a phone";
  await goLiveOnPhone();
  console.log(
    "PASS: a phone's call bar says that going live needs a computer, and keeps every other control on screen from 320px on",
  );
  step = "call view";
  await callView();
  console.log(
    "PASS: the call view opens on a press only and keeps who speaks, mute, headset and hang-up on screen, from 320px on and on its side",
  );
  step = "desk";
  await deskStrip();
  console.log(
    "PASS: on a desktop the user panel and the call bar form one strip, its controls equally high",
  );
  // With the phone on its side Chromium may report a ResizeObserver loop
  // (seen locally and in CI, job 140532111325, so not a matter of load).
  // Said there, not failed; anywhere else it fails.
  const loop = "ResizeObserver loop completed with undelivered notifications.";
  const sideways = ["draft turning the phone", "phone on its side"];
  const said = ([where, message]) =>
    message === loop && sideways.includes(where);
  const loops = problems.filter(said).length;
  assert.deepEqual(
    problems.filter((problem) => !said(problem)),
    [],
    "the page reported errors",
  );
  console.log(
    `PASS: no page errors${loops ? ` (besides ${loops} ResizeObserver loop notices with the phone on its side)` : ""}, ${browser.browserType().name()} ${browser.version()}`,
  );
} finally {
  await browser?.close();
  await rm(out, { recursive: true, force: true });
}
