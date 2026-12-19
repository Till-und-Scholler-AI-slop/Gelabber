/* global process, document, sessionStorage, localStorage, Event, console, setTimeout, Buffer, requestAnimationFrame, MessageChannel, getComputedStyle */
// Local browser integration for scoped search navigation; no physical-device claim.
import assert from "node:assert/strict";
import { mkdir, writeFile } from "node:fs/promises";
import { randomBytes } from "node:crypto";
import { chromium } from "playwright";
import { api, until, safeTarget } from "./harness.mjs";
import { settle } from "./expected-failures.mjs";

// Known failures, each under the issue that ends it (expected-failures.mjs).
const EXPECTED_FAILURES = {};
const base = safeTarget(
  process.env.GELABBER_SMOKE_URL ?? "http://127.0.0.1:5174",
);
const output =
  process.env.GELABBER_SEARCH_REPORT ?? "/tmp/gelabber-search-context";
await mkdir(output, { recursive: true });
const browser = await chromium.launch();
const contexts = [];
const suffix = randomBytes(6).toString("hex");
const password = randomBytes(20).toString("base64url");
const checks = [];
const failures = [];
let server, owner, memberDebug;
/** The top row of the chat's list and its offset, once it holds still. */
const place = (page) =>
  page.locator('[role="log"]').evaluate(async (el) => {
    let still = 0;
    let last = el.scrollTop;
    // At most 2 s of frames; a place that never held does not compare.
    for (let frame = 0; still < 5 && frame < 120; frame++) {
      await new Promise(requestAnimationFrame);
      still = el.scrollTop === last ? still + 1 : 0;
      last = el.scrollTop;
    }
    if (still < 5) return { held: false, top: el.scrollTop };
    const box = el.getBoundingClientRect();
    const top = [...el.querySelectorAll("[data-index]")]
      .map((row) => ({ row, rect: row.getBoundingClientRect() }))
      .filter(({ rect }) => rect.bottom > box.top + 1)
      .sort((a, b) => a.rect.top - b.rect.top)[0];
    return top
      ? {
          held: true,
          first: top.row.querySelector(".lr-message-text")?.textContent ?? "",
          offset: Math.round(top.rect.top - box.top),
        }
      : null;
  });
const check = async (name, run) => {
  try {
    await run();
  } catch (error) {
    await memberDebug?.screenshot({ path: `${output}/failure.png` });
    if (memberDebug)
      await writeFile(
        `${output}/debug.json`,
        JSON.stringify(
          await memberDebug.evaluate(async () => {
            const { queryClient } = await import("/src/queryClient.ts");
            const { getGateway } = await import("/src/ws/client.ts");
            return {
              text: document.body.innerText,
              cursors: [...getGateway().topicCursorsSnapshot],
              queries: queryClient
                .getQueryCache()
                .getAll()
                .filter((q) =>
                  ["message-context", "message-search"].includes(
                    String(q.queryKey[3]),
                  ),
                )
                .map((q) => ({
                  key: q.queryKey,
                  status: q.state.status,
                  fetch: q.state.fetchStatus,
                  error: q.state.error,
                  data: q.state.data,
                })),
            };
          }),
          null,
          2,
        ),
      );
    // The next checks still run; settle() at the end decides. A wait that
    // ran out (until) says what it saw last, and what else it was given.
    const message = error.metrics
      ? `${error.message} ${JSON.stringify(error.metrics)}`
      : error.message;
    failures.push({ name, message });
    console.log(`FAIL ${name}: ${message}`);
    return;
  }
  checks.push(name);
  console.log(`PASS ${name}`);
};
async function actor(label, credentials) {
  // The labels below are German; the app follows the browser's language.
  const context = await browser.newContext({
    hasTouch: true,
    locale: "de-DE",
  });
  contexts.push(context);
  // Told about the desktop app already: its toast comes 3 s after the
  // workspace opens, stays 10 s, and the list makes room for it (80 px),
  // which moves the end under the checks that measure where the list stands.
  await context.addInitScript(() =>
    localStorage.setItem("gelabber.desktopApp.offered", "1"),
  );
  const page = await context.newPage();
  const frames = [];
  page.on("websocket", (ws) =>
    ws.on("framereceived", (event) => {
      try {
        frames.push(JSON.parse(String(event.payload)));
      } catch {
        /* heartbeat data */
      }
    }),
  );
  page.setDefaultTimeout(12_000);
  const who = {
    context,
    page,
    frames,
    email: credentials?.email ?? `chat-${label}-${suffix}@example.test`,
    password,
  };
  await page.goto(`${base}/${credentials ? "login" : "register"}`);
  if (!credentials)
    await page
      .getByLabel("Name", { exact: true })
      .waitFor()
      .catch(async (error) => {
        await page.screenshot({
          path: `${output}/fixture-${label}-failure.png`,
        });
        await writeFile(
          `${output}/fixture-${label}-failure.txt`,
          await page.locator("body").innerText(),
        );
        throw error;
      });
  if (!credentials) {
    await page.getByLabel("Name", { exact: true }).fill(`Chat ${label}`);
    await page
      .getByLabel("Benutzername")
      .fill(`chat.${randomBytes(6).toString("hex")}`);
  }
  await page.getByLabel("E-Mail-Adresse").fill(who.email);
  await page.getByLabel("Passwort", { exact: true }).fill(password);
  await page
    .getByRole("button", {
      name: credentials ? "Anmelden" : "Registrieren",
      exact: true,
    })
    .click();
  await page.waitForURL((url) => !/(login|register)$/.test(url.pathname));
  who.id = (await api(who, "/auth/session")).body.user.id;
  return who;
}
const channelState = async (who, id) =>
  (await api(who, "/messages/unread")).body.find(
    (row) => row.channel_id === id,
  );
const send = async (who, id, content) => {
  for (let attempt = 0; attempt < 3; attempt++) {
    const r = await api(who, `/channels/${id}/messages`, "POST", { content });
    if (r.status === 429 && attempt < 2) {
      const delay = Math.min(
        60_000,
        Math.max(1000, (r.body.retry_after ?? 1) * 1000 + 100),
      );
      await new Promise((resolve) => setTimeout(resolve, delay));
      continue;
    }
    assert.equal(r.status, 201);
    return r.body;
  }
  throw new Error("fixture message retry exhausted");
};
try {
  owner = await actor("owner");
  const member = await actor("member");
  memberDebug = member.page;
  const replacement = await actor("replacement");
  const created = await api(owner, "/servers", "POST", {
    name: `Chat ${suffix}`,
  });
  assert.equal(created.status, 201);
  server = created.body.id;
  const { id: channel, name: channelName } = created.body.channels.find(
    (c) => c.kind === "text",
  );
  const second = (
    await api(owner, `/servers/${server}/channels`, "POST", {
      name: "draft-room",
      kind: "text",
    })
  ).body.id;
  const invite = (await api(owner, `/servers/${server}/invites`, "POST", {}))
    .body.code;
  assert.equal(
    (await api(member, `/invites/${invite}/join`, "POST")).status,
    200,
  );
  const path = `/s/${server}/c/${channel}`,
    other = `/s/${server}/c/${second}`;
  await member.page.goto(`${base}${other}`);

  const needle = "contextneedle";
  const target = await send(owner, channel, `${needle} original`);
  for (let i = 0; i < 55; i++) await send(owner, channel, `filler ${i}`);
  const latest = (await api(member, `/channels/${channel}/messages`)).body
    .messages;
  assert.ok(
    !latest.some((row) => row.id === target.id),
    "fixture target must precede latest page",
  );
  await member.page.evaluate(() =>
    Object.defineProperty(document, "visibilityState", {
      configurable: true,
      get: () => "hidden",
    }),
  );
  await member.page
    .locator(`.channel-sidebar a[href="${path}"]`)
    .first()
    .click();
  const log = member.page.getByRole("log", { name: "Nachrichten" });
  const hiddenLog = member.page.locator('[role="log"]');
  await log.waitFor();
  await until(
    () => log.getAttribute("aria-busy"),
    (busy) => !busy,
    "canonical-history-ready",
  );
  const composer = member.page.locator("form textarea").last();
  await composer.fill("unsent preserved draft");
  await member.page
    .locator('input[type="file"]')
    .first()
    .setInputFiles({
      name: "context-draft.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("unsent"),
    });
  // Establish real history-reading intent once rows and composer are
  // measured: the draft's file chip makes the composer taller and the list
  // shorter, so the list is placed only after it is drawn and the list holds
  // still. The phone viewport below makes the list taller than this small
  // gap and clamps it to its end while the search hides it; that geometry
  // change must not turn into a read while the search is open.
  await member.page
    .locator("form")
    .last()
    .getByText("context-draft.txt", { exact: true })
    .waitFor();
  // Places the list `offset` px from its end, waits until its height, visible
  // height and position hold for 5 frames, and reads where it stands.
  // `list` is `log`, or `hiddenLog` while the search context hides it: a
  // hidden list is in no accessibility tree, so `log` does not find it.
  const settleList = (offsetFromEnd, list = log) =>
    list.evaluate(async (el, offset) => {
      // While the jump pills show, the list stops above them (GEL-213): a
      // bottom margin shortens it and leaves its scroll position as it was.
      // Its gap counts down to the bottom of that margin, which stays where
      // it is when the pills come or go.
      const state = () => [
        el.scrollHeight,
        el.clientHeight,
        el.scrollTop,
        parseFloat(getComputedStyle(el).marginBottom),
      ];
      let still = 0;
      let last = state();
      // The composer may still be growing or shrinking (its animation) when
      // the list is placed: a list the app left where it was put, whose gap
      // the layout changed around it, is placed again, at most three times.
      // A list the app moved is not, and fails where it is used. A move down
      // that ends near the end is the reader coming back to it (the list
      // pins), so a place below the current one is reached as the first
      // was: from the end, upwards.
      // Writes leave the animation frame first: a scroll written inside
      // one has its event after that frame's ResizeObserver, which records
      // the new position first, so the list would see no move.
      const task = () =>
        new Promise((resolve) => {
          const channel = new MessageChannel();
          channel.port1.onmessage = resolve;
          channel.port2.postMessage(0);
        });
      for (let placement = 0; placement < 3; placement++) {
        if (placement > 0) {
          await task();
          if (el.scrollHeight - el.clientHeight - offset > el.scrollTop) {
            el.scrollTop = el.scrollHeight;
            await new Promise(requestAnimationFrame);
            await new Promise(requestAnimationFrame);
            await task();
          }
        }
        el.scrollTop = el.scrollHeight - el.clientHeight - offset;
        const placed = el.scrollTop;
        still = 0;
        last = state();
        // At most 2 s of frames: a list that never holds says so.
        for (let frame = 0; still < 5 && frame < 120; frame++) {
          await new Promise(requestAnimationFrame);
          const now = state();
          still = now.every((v, i) => v === last[i]) ? still + 1 : 0;
          last = now;
        }
        const [height, visible, top, pillSpace] = last;
        if (
          top !== placed ||
          Math.abs(height - top - visible - pillSpace - offset) <= 2
        )
          break;
      }
      const [height, visible, top, pillSpace] = last;
      return {
        held: still >= 5,
        height,
        visible,
        top,
        pillSpace,
        gap: height - top - visible - pillSpace,
      };
    }, offsetFromEnd);
  await until(
    () => settleList(0),
    (state) => state.held && state.gap <= 1,
    "canonical-end-before-native-up",
  );
  // The reader leaves the end with a plain move, as a scrollbar does: a
  // wheel moves 25 px here and 85 to 105 px on a CI runner, too far for this
  // place. The list must stay where the move put it, also when its height
  // changed at the same time (GEL-461).
  const leaveEnd = (offset, list) => settleList(offset, list);
  // One move, no retry: a list pulled back to its end fails here.
  const near = await leaveEnd(40);
  assert.ok(
    near.held && near.gap > 16 && near.gap < 64,
    `history-place-before-search: ${JSON.stringify(near)}`,
  );
  const beforeUnread = (await channelState(member, channel)).unread_count;
  const search = async (value) => {
    // Typing filters in place (#377); there is no submit button.
    await member.page
      .getByRole("searchbox", { name: "Auf diesem Server suchen" })
      .fill(value);
  };
  const contextRegion = () =>
    member.page.getByRole("region", { name: "Nachrichtenkontext" });
  let failed = true;
  const contextUrl = `**/api/channels/${channel}/messages/${target.id}/context`;
  await member.page.route(contextUrl, async (route) => {
    if (failed)
      await route.fulfill({
        status: 500,
        contentType: "application/json",
        body: JSON.stringify({
          error: "internal",
          message: "local retry seam",
          fields: {},
        }),
      });
    else await route.continue();
  });
  await check(
    "keyboard opens bounded old-message context and retry focuses target",
    async () => {
      await search(needle);
      const hit = member.page.getByRole("button", {
        name: `Zur Nachricht von Chat owner in #${channelName}: ${needle} original`,
        exact: true,
      });
      await hit.focus();
      await member.page.keyboard.press("Enter");
      await contextRegion().getByRole("alert").waitFor();
      failed = false;
      await contextRegion()
        .getByRole("button", { name: "Erneut laden" })
        .click();
      const focused = contextRegion().locator(
        `[data-message-id="${target.id}"]`,
      );
      await focused.waitFor();
      await until(
        () => focused.evaluate((el) => document.activeElement === el),
        Boolean,
        "target-keyboard-focus",
      );
      assert.ok((await contextRegion().locator("article").count()) <= 61);
      await member.page.bringToFront();
      await member.page.evaluate(() => {
        delete document.visibilityState;
        document.dispatchEvent(new Event("visibilitychange"));
      });
      await new Promise((r) => setTimeout(r, 900));
      assert.equal(
        (await channelState(member, channel)).unread_count,
        beforeUnread,
      );
      assert.equal(await composer.inputValue(), "unsent preserved draft");
      await member.page
        .getByText("context-draft.txt", { exact: true })
        .waitFor();
      await member.page.screenshot({ path: `${output}/context-desktop.png` });
    },
  );
  await check(
    "touch opens the same old target at a phone viewport",
    async () => {
      // The reader in the history behind the context, 40 px above the end,
      // whatever the checks before left: the phone viewport makes the list
      // taller by about 126 px, so it is clamped to its end, a move the
      // reader did not make. Reads wait while the search is open, so the way
      // to the end reads nothing. The list stands at its end from then on
      // and counts as at the end (GEL-464): back in the chat, it would read.
      const end = await settleList(0, hiddenLog);
      assert.ok(
        end.held && end.gap <= 1,
        `hidden-history-end-before-phone: ${JSON.stringify(end)}`,
      );
      const before = await leaveEnd(40, hiddenLog);
      assert.ok(
        before.held && before.gap > 16 && before.gap < 64,
        `hidden-history-place-before-phone: ${JSON.stringify(before)}`,
      );
      await member.page.setViewportSize({ width: 390, height: 844 });
      await until(
        () =>
          hiddenLog.evaluate((el) => ({
            gap: el.scrollHeight - el.scrollTop - el.clientHeight,
            height: el.scrollHeight,
            visible: el.clientHeight,
            top: el.scrollTop,
          })),
        (list) => list.gap <= 16,
        "larger-viewport-clamps-hidden-history",
      ).catch((error) => {
        error.metrics = { ...error.metrics, before };
        throw error;
      });
      await contextRegion()
        .getByRole("button", { name: "Zurück zu den Treffern" })
        .tap();
      await member.page
        .getByRole("button", {
          name: `Zur Nachricht von Chat owner in #${channelName}: ${needle} original`,
          exact: true,
        })
        .tap();
      const focused = contextRegion().locator(
        `[data-message-id="${target.id}"]`,
      );
      await focused.waitFor();
      await until(
        () => focused.evaluate((el) => document.activeElement === el),
        Boolean,
        "touch-target-focus",
      );
      assert.equal(
        (await channelState(member, channel)).unread_count,
        beforeUnread,
      );
      await member.page.screenshot({
        path: `${output}/touch-context-mobile.png`,
      });
    },
  );
  await check(
    "edit and delete converge in open context without marking latest read",
    async () => {
      // The check before left the hidden list at its end, where coming back
      // reads (GEL-464, GEL-501). The reader goes back into the history,
      // farther up than anything below can bring them to the end: the
      // deleted target is above them, and the switch back to 1280×720 makes
      // the list shorter, not taller.
      const end = await settleList(0, hiddenLog);
      assert.ok(
        end.held && end.gap <= 1,
        `hidden-history-end-before-edit: ${JSON.stringify(end)}`,
      );
      const away = await leaveEnd(400, hiddenLog);
      assert.ok(
        away.held && away.gap > 350,
        `hidden-history-place-before-edit: ${JSON.stringify(away)}`,
      );
      assert.equal(
        (
          await api(owner, `/messages/${target.id}`, "PATCH", {
            content: `${needle} edited`,
          })
        ).status,
        200,
      );
      await contextRegion()
        .getByText(`${needle} edited`, { exact: false })
        .waitFor();
      await member.page.setViewportSize({ width: 390, height: 844 });
      await member.page.screenshot({ path: `${output}/context-mobile.png` });
      assert.equal(
        (await api(owner, `/messages/${target.id}`, "DELETE")).status,
        204,
      );
      await contextRegion()
        .getByText(
          "Diese Nachricht ist nicht mehr verfügbar oder du hast keinen Zugriff mehr.",
          { exact: true },
        )
        .waitFor();
      assert.equal(await contextRegion().locator("article").count(), 0);
      await contextRegion()
        .getByRole("button", { name: "Erneut laden" })
        .click();
      await contextRegion()
        .getByText(
          "Diese Nachricht ist nicht mehr verfügbar oder du hast keinen Zugriff mehr.",
          { exact: true },
        )
        .waitFor();
      await contextRegion()
        .getByRole("button", { name: "Zurück zu den Treffern" })
        .click();
      await member.page
        .getByText("Keine Nachrichten gefunden.", { exact: true })
        .waitFor();
      // Every read the chat sends from here on, also one still under way
      // when the unread count is asked for below.
      const reads = [];
      const onRequest = (request) => {
        if (
          request.method() === "PUT" &&
          request.url().endsWith(`/channels/${channel}/read`)
        )
          reads.push(request.postData());
      };
      member.page.on("request", onRequest);
      try {
        await member.page
          .getByRole("button", { name: "Zurück zum Chat", exact: true })
          .click();
        await member.page.setViewportSize({ width: 1280, height: 720 });
        assert.equal(await composer.inputValue(), "unsent preserved draft");
        await member.page
          .getByText("context-draft.txt", { exact: true })
          .waitFor();
        // Where the list stands once it holds still back in the chat: away
        // from its end, or a read is what was decided (GEL-464) and this
        // check tests nothing.
        const back = await log.evaluate(async (el) => {
          const state = () => [el.scrollHeight, el.clientHeight, el.scrollTop];
          let still = 0;
          let last = state();
          // At most 2 s of frames: a list that never holds says so.
          for (let frame = 0; still < 5 && frame < 120; frame++) {
            await new Promise(requestAnimationFrame);
            const now = state();
            still = now.every((v, i) => v === last[i]) ? still + 1 : 0;
            last = now;
          }
          const [height, visible, top] = last;
          return {
            held: still >= 5,
            height,
            visible,
            top,
            gap: height - top - visible,
          };
        });
        assert.ok(
          back.held && back.gap > 16,
          `history-place-after-return: ${JSON.stringify(back)}`,
        );
        // "Jump to latest" shows that the chat, back from the search, counts
        // the list as away from its end. A read goes out only after the list
        // has been at its end for 600 ms (useMarkRead), so none is due.
        await member.page
          .getByRole("button", {
            name: "Zu den neuesten Nachrichten",
            exact: true,
          })
          .waitFor();
        assert.equal(
          (await channelState(member, channel)).unread_count,
          beforeUnread - 1,
        );
        assert.deepEqual(reads, []);
      } finally {
        member.page.off("request", onRequest);
      }
    },
  );
  // A reader in the history opens a search result's context and comes back:
  // the chat shows the same rows, the top one at the same height. At one
  // window size: a change of size moves the rows by design.
  await check("returning to the chat keeps the reader's place", async () => {
    const marker = `${needle} place`;
    await send(owner, channel, marker);
    // At the end, where the marker comes in: the check before left the
    // reader in the history, where its row is not drawn.
    await until(
      () => settleList(0),
      (state) => state.held && state.gap <= 1,
      "place-end-before-marker",
    );
    await member.page.getByText(marker, { exact: true }).waitFor();
    // Up from the end, as a reader leaves it, and really in the history:
    // a list pulled back to its end would make the check below pass on
    // nothing (GEL-461).
    const away = await leaveEnd(200);
    assert.ok(
      away.held && away.gap > 150,
      `place-reader-not-in-history: ${JSON.stringify(away)}`,
    );
    const before = await place(member.page);
    await search(marker);
    await member.page
      .getByRole("button", {
        name: `Zur Nachricht von Chat owner in #${channelName}: ${marker}`,
        exact: true,
      })
      .click();
    await contextRegion().locator("[data-message-id]").first().waitFor();
    await contextRegion()
      .getByRole("button", { name: "Zurück zu den Treffern" })
      .click();
    await member.page
      .getByRole("button", { name: "Zurück zum Chat", exact: true })
      .click();
    await log.waitFor();
    const kept = (now, when) =>
      assert.ok(
        before?.held &&
          now?.held &&
          now.first === before.first &&
          Math.abs(now.offset - before.offset) <= 2,
        `the top row was ${before?.first} at ${before?.offset} px, is ${now?.first} at ${now?.offset} px ${when}${before?.held && now?.held ? "" : " (the list never held still)"}`,
      );
    kept(await place(member.page), "on return");
    // A jump after a refetch or a debounce comes later than the list's
    // first rest: the same window the read checks above wait for.
    await new Promise((r) => setTimeout(r, 900));
    kept(await place(member.page), "900 ms later");
  });
  const cancelTarget = await send(
    owner,
    channel,
    "cancelneedle private source",
  );
  const blockedUrl = `**/api/channels/${channel}/messages/${cancelTarget.id}/context`;
  const beginBlocked = async () => {
    let release;
    const gate = new Promise((r) => {
      release = r;
    });
    let started;
    const requestStarted = new Promise((r) => {
      started = r;
    });
    let routeFinished;
    const finished = new Promise((r) => {
      routeFinished = r;
    });
    const handler = async (route) => {
      started();
      await gate;
      try {
        await route.continue();
      } catch {
        /* Account/chat cancellation may abort the owned request. */
      }
      routeFinished();
    };
    await member.page.route(blockedUrl, handler);
    await search("cancelneedle");
    await member.page
      .getByRole("button", {
        name: /Zur Nachricht von Chat owner in .*: cancelneedle/,
      })
      .click();
    await requestStarted;
    return async () => {
      release();
      await finished;
      await member.page.unroute(blockedUrl, handler);
    };
  };
  await check(
    "changing chat cancels private context and keeps drafts",
    async () => {
      const release = await beginBlocked();
      // The waiter and its action together, so a failed action leaves no
      // waiter to reject unheard (as responseTo in harness.mjs).
      await Promise.all([
        member.page.waitForEvent("requestfailed", {
          predicate: (r) => r.url().endsWith(`/${cancelTarget.id}/context`),
        }),
        member.page
          .locator(`.channel-sidebar a[href="${other}"]`)
          .first()
          .click(),
      ]);
      await release();
      assert.equal(await contextRegion().count(), 0);
      assert.equal(
        await member.page
          .getByText("cancelneedle private source", { exact: true })
          .count(),
        0,
      );
      await member.page
        .locator(`.channel-sidebar a[href="${path}"]`)
        .first()
        .click();
      assert.equal(await composer.inputValue(), "unsent preserved draft");
      await member.page
        .getByText("context-draft.txt", { exact: true })
        .waitFor();
    },
  );
  await check(
    "account replacement cancels the private request and releases drafts",
    async () => {
      const release = await beginBlocked();
      await Promise.all([
        member.page.waitForEvent("requestfailed", {
          predicate: (r) => r.url().endsWith(`/${cancelTarget.id}/context`),
        }),
        (async () => {
          await member.page.locator(".user-panel-profile").first().click();
          await member.page
            .getByRole("menuitem", { name: "Abmelden", exact: true })
            .click();
          await member.page
            .getByRole("alertdialog", { name: "Von Gelabber abmelden?" })
            .getByRole("button", { name: "Abmelden", exact: true })
            .click();
          await member.page.waitForURL((url) => url.pathname === "/login");
        })(),
      ]);
      await member.page.getByLabel("E-Mail-Adresse").fill(replacement.email);
      await member.page.getByLabel("Passwort", { exact: true }).fill(password);
      await member.page
        .getByRole("button", { name: "Anmelden", exact: true })
        .click();
      await member.page.waitForURL((url) => url.pathname !== "/login");
      await release();
      assert.equal(
        (await api(member, "/auth/session")).body.user.id,
        replacement.id,
      );
      assert.equal(await contextRegion().count(), 0);
      assert.equal(
        await member.page
          .getByText("cancelneedle private source", { exact: true })
          .count(),
        0,
      );
      const storage = await member.page.evaluate(() =>
        Object.keys(sessionStorage).filter((key) => key.includes("draft")),
      );
      assert.equal(storage.length, 0);
    },
  );
} finally {
  if (server && owner)
    await api(owner, `/servers/${server}`, "DELETE").catch(() => {});
  for (const context of contexts) await context.close();
  await browser.close();
  await writeFile(
    `${output}/report.json`,
    JSON.stringify(
      {
        checks,
        failures,
        browser: "Chromium",
        mobileViewport: "390x844",
        physicalDeviceAcceptance: false,
        visibilityLifecycle: "deterministic browser seam; not OS lifecycle",
      },
      null,
      2,
    ),
  );
}
assert.deepEqual(
  settle(EXPECTED_FAILURES, { passed: checks, failed: failures }),
  [],
);
