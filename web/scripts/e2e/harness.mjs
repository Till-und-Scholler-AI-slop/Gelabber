/* global process, console, window, document, fetch, URL, location */
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { mkdir, readFile, readdir, writeFile } from "node:fs/promises";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";
const repoRoot = fileURLToPath(new URL("../../../", import.meta.url));
import { setTimeout as pause } from "node:timers/promises";
import { chromium, firefox } from "playwright";
import {
  NativeInterfaceFailure,
  nativeEvaluate,
  deadlineProbe,
} from "./native-evaluate.mjs";
import { instrument, sample } from "./probe.mjs";
import { selection, wanted, requiredCase, gate } from "./selection.mjs";
import { browserLaunchOptions, iceAdapterOptions } from "./browser-options.mjs";

export class CheckFailure extends Error {
  constructor(code, metrics = {}) {
    super(code);
    this.metrics = metrics;
  }
}
export function check(condition, code, metrics = {}) {
  if (!condition) throw new CheckFailure(code, metrics);
}
export async function pollPause(deadline) {
  // Preserve the 200ms polling cadence. A short final wait completes the
  // observation window; it must not launch another native probe at its edge.
  // A probe gets the rest of the window as its budget, and one started a
  // few ms before the end runs out of it and counts as a broken native
  // interface (GEL-36), so the next one needs a quarter second left.
  const probeBudgetMin = 250;
  const nextProbeAt = Date.now() + 200;
  const another = nextProbeAt + probeBudgetMin <= deadline;
  const wakeAt = another ? nextProbeAt : deadline;
  while (Date.now() < wakeAt) await pause(Math.max(1, wakeAt - Date.now()));
  return another && Date.now() + probeBudgetMin <= deadline;
}
/** Runs `action` and returns the response `match` picks on `page`. A
 * waiter started before an action that then throws rejects later with
 * nobody listening, and that ends the whole runner before its teardown
 * (GEL-453); waiting on both at once keeps its rejection handled. */
export async function responseTo(page, match, action) {
  const [response] = await Promise.all([page.waitForResponse(match), action()]);
  return response;
}
export async function until(probe, accept, code, timeout = 10_000) {
  const deadline = Date.now() + timeout;
  let last;
  while (Date.now() < deadline) {
    last = await deadlineProbe(probe, deadline);
    if (Date.now() <= deadline && accept(last)) return last;
    if (!(await pollPause(deadline))) break;
  }
  throw new CheckFailure(code, { last });
}
// Every sample shares this observation deadline; native interface failure is
// distinct from absence/presence of product progress.
export async function observe(duration, probe) {
  const deadline = Date.now() + duration;
  let last;
  while (Date.now() < deadline) {
    last = await deadlineProbe(probe, deadline);
    if (!(await pollPause(deadline))) break;
  }
  return last;
}
export function safeTarget(value) {
  const url = new URL(value);
  assert.ok(["http:", "https:"].includes(url.protocol));
  assert.ok(!url.username && !url.password && !url.search && !url.hash);
  // This runner creates accounts/content. Remote deployment is deliberately outside 11a.
  assert.ok(
    ["localhost", "127.0.0.1", "[::1]"].includes(url.hostname),
    "11a requires a loopback test stack",
  );
  return url.origin;
}
export function revision(value) {
  return /^[a-f0-9]{7,64}$/.test(value ?? "") ? value : "unknown";
}
export function failureSite(stack = "") {
  const sites = [...stack.matchAll(/scripts\/e2e\/([a-z.-]+:\d+:\d+)/g)].map(
    (match) => match[1],
  );
  return (
    sites.find((site) => !site.startsWith("harness.mjs:")) ?? sites[0] ?? null
  );
}
// The harness line too: the same scenario line can call several of its steps.
// Helpers that only pass a call through name no step; their caller does.
const passThrough = /^\s+at (?:async )?(?:step|responseTo) /;
export function harnessSite(stack = "") {
  for (const line of stack.split("\n")) {
    if (passThrough.test(line)) continue;
    const site = /scripts\/e2e\/(harness\.mjs:\d+:\d+)/.exec(line)?.[1];
    if (site) return site;
  }
  return null;
}
// Only Playwright's method name ("page.goto"), never the rest of its message.
export function timedOutAction(error) {
  return error?.name === "TimeoutError"
    ? (/^([a-z][a-zA-Z]*\.[a-zA-Z]+): Timeout \d+ms exceeded/.exec(
        error.message,
      )?.[1] ?? null)
    : null;
}
// Each step's name and time in order, a failed step included.
export function stepLog() {
  const steps = [];
  async function step(name, action) {
    const start = Date.now();
    try {
      return await action();
    } finally {
      steps.push({ step: name, ms: Date.now() - start });
    }
  }
  return { steps, step };
}
// Where a failure happened, for its report row: the scenario's own line, not
// the harness helper that threw; for a Playwright timeout also the call that
// ran out and the harness line.
export function failureEvidence(error) {
  const action = timedOutAction(error);
  return {
    site: failureSite(error?.stack),
    ...(action ? { action, harnessSite: harnessSite(error.stack) } : {}),
  };
}
export function safeError(error) {
  // Playwright errors contain URLs, form values and call logs: never persist them.
  return error instanceof CheckFailure ||
    error instanceof NativeInterfaceFailure
    ? error.message
    : error?.name === "TimeoutError"
      ? "browser-deadline"
      : "harness-or-interface-error";
}
export async function api(actor, path, method = "GET", body, nativeBudget) {
  const request = async ({ path, method, body }) => {
    const session = await fetch("/api/auth/session").then((r) => r.json());
    const response = await fetch(`/api${path}`, {
      method,
      headers: {
        "Content-Type": "application/json",
        "X-CSRF-Token": session.csrf_token,
      },
      ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    });
    return {
      status: response.status,
      body: response.status === 204 ? null : await response.json(),
    };
  };
  const args = { path, method, body };
  return nativeBudget === undefined
    ? actor.page.evaluate(request, args)
    : nativeEvaluate(actor, request, args, nativeBudget);
}
// The requests a page sends from now on that `pick` keeps: method, status
// or failure, and when they were sent and answered, in ms from the start,
// with what `pick` adds (an object; null leaves the request out). `stop`
// ends the recording. `answered` sees each answer with its entry; `view`
// turns an entry into what `list` gives.
export function requestLog(
  page,
  pick,
  now = () => Date.now(),
  { answered = () => {}, view = (entry) => ({ ...entry }) } = {},
) {
  const since = now();
  const entries = new Map();
  const listeners = {
    request: (request) => {
      const extra = pick(request);
      if (extra)
        entries.set(request, {
          ...extra,
          method: request.method(),
          sentAt: now() - since,
          status: null,
          failed: false,
          doneAt: null,
        });
    },
    response: (response) => {
      const entry = entries.get(response.request());
      if (!entry) return;
      entry.status = response.status();
      entry.doneAt = now() - since;
      answered(response, entry);
    },
    requestfailed: (request) => {
      const entry = entries.get(request);
      if (!entry) return;
      entry.failed = true;
      entry.doneAt = now() - since;
    },
  };
  for (const [event, listener] of Object.entries(listeners))
    page.on(event, listener);
  return {
    list: () => [...entries.values()].map(view),
    stop: () => {
      for (const [event, listener] of Object.entries(listeners))
        page.off?.(event, listener);
    },
  };
}
// The invite requests a page sends from now on (GEL-423).
export function inviteRequests(page, now = () => Date.now()) {
  return requestLog(
    page,
    (request) =>
      /^\/api\/(servers\/[^/]+\/invites|invites\/[^/]+)$/.test(
        new URL(request.url()).pathname,
      )
        ? {}
        : null,
    now,
  );
}
// A server's and its chat's requests, by path with IDs masked: the server
// and its channels, a channel's messages and uploads, one message
// (GEL-443). Each answered read of the server also says how many channels
// it held and whether it held a channel this page created, never which:
// a read without the created channel that answers after the create is what
// drops it from the sidebar.
export function chatRequests(page, now = () => Date.now()) {
  const created = new Set();
  const reads = new WeakMap();
  const body = (response) =>
    Promise.resolve()
      .then(() => response.json())
      .catch(() => null);
  return requestLog(
    page,
    (request) => {
      const path = new URL(request.url()).pathname;
      return /^\/api\/(servers\/[^/]+(\/channels)?|channels\/[^/]+\/(messages|attachments)|messages\/[^/]+|attachments\/[^/]+\/upload)$/.test(
        path,
      )
        ? { path: path.replace(/[0-9a-f]{8}-[0-9a-f-]{27}/g, ":id") }
        : null;
    },
    now,
    {
      answered: (response, entry) => {
        if (entry.status !== 200 && entry.status !== 201) return;
        if (
          entry.method === "POST" &&
          entry.path === "/api/servers/:id/channels"
        )
          void body(response).then((channel) => {
            if (typeof channel?.id === "string") created.add(channel.id);
          });
        if (entry.method === "GET" && entry.path === "/api/servers/:id")
          void body(response).then((server) => {
            if (Array.isArray(server?.channels))
              reads.set(
                entry,
                new Set(server.channels.map((channel) => channel.id)),
              );
          });
      },
      view: (entry) => {
        const channels = reads.get(entry);
        return channels
          ? {
              ...entry,
              channels: channels.size,
              holdsCreated: [...created].some((id) => channels.has(id)),
            }
          : { ...entry };
      },
    },
  );
}
// What the owner's page shows when its invite link does not come: its path
// (IDs masked), each dialog's name and text, and the link field's state.
export function invitePageState() {
  const field = document.querySelector('input[aria-label="Einladungslink"]');
  return {
    path: location.pathname.replace(/[0-9a-f-]{36}/g, ":id"),
    dialogs: [
      ...document.querySelectorAll(
        'dialog,[role="dialog"],[role="alertdialog"]',
      ),
    ].map((dialog) => ({
      open: dialog.tagName === "DIALOG" ? dialog.open : null,
      name:
        dialog.getAttribute("aria-label") ??
        dialog.querySelector("h1,h2")?.textContent?.trim().slice(0, 80) ??
        null,
      text: dialog.textContent.trim().replace(/\s+/g, " ").slice(0, 300),
    })),
    field: !field
      ? "missing"
      : !field.value
        ? "empty"
        : field.value.includes("/invite/")
          ? "link"
          : "other",
  };
}
// What a chat page shows when a chat fault scenario runs out of time
// (GEL-443): its path (IDs masked), its open dialogs, the channels in the
// sidebar (a pending one has no link yet) and the message rows, each with
// its text (shortened) and whether it is sending, failed or offers a retry.
export function chatPageState() {
  const text = (element, length) =>
    (element?.textContent ?? "").trim().replace(/\s+/g, " ").slice(0, length);
  return {
    path: location.pathname.replace(/[0-9a-f]{8}-[0-9a-f-]{27}/g, ":id"),
    dialogs: [
      ...document.querySelectorAll(
        'dialog[open],[role="dialog"],[role="alertdialog"]',
      ),
    ].map((dialog) => text(dialog, 80)),
    channels: [
      ...document.querySelectorAll(".channel-sidebar .channel-row-link"),
    ].map((row) => ({ name: text(row, 60), link: row.tagName === "A" })),
    messages: [...document.querySelectorAll(".lr-message-row")].map((row) => ({
      text: text(row.querySelector(".lr-message-text"), 80),
      sending: row.classList.contains("is-sending"),
      failed: row.classList.contains("is-failed"),
      retry: [...row.querySelectorAll("button")].some(
        (button) => button.textContent.trim() === "Erneut senden",
      ),
    })),
  };
}
export async function startHarness() {
  const base = safeTarget(
    process.env.GELABBER_SMOKE_URL ?? "http://127.0.0.1:5174",
  );
  const { engine, relay, firefoxLoopbackIce, sfuLoopbackIce } =
    iceAdapterOptions(process.env);
  const browser = await (engine === "chromium" ? chromium : firefox).launch(
    browserLaunchOptions(engine, { relay, firefoxLoopbackIce, sfuLoopbackIce }),
  );
  const suffix = `${Date.now().toString(36)}-${randomBytes(4).toString("hex")}`;
  const password = randomBytes(24).toString("base64url");
  const selected = selection(process.env.GELABBER_E2E_CASES);
  const actors = [];
  const servers = [];
  const completedActorContextCloses = new WeakSet();
  const testSourceHashes = {};
  for (const filename of (await readdir(new URL("./", import.meta.url)))
    .filter((name) => name.endsWith(".mjs") || name.endsWith(".py"))
    .sort())
    testSourceHashes[filename] = createHash("sha256")
      .update(await readFile(new URL(filename, import.meta.url)))
      .digest("hex");
  const report = {
    testSourceHashes,
    schema: 2,
    selectedCases: selected,
    phase: "11b/c-automation",
    requestedSuite: process.env.GELABBER_E2E_SUITE ?? "all",
    at: new Date().toISOString(),
    source: execFileSync("git", ["rev-parse", "HEAD"], {
      encoding: "utf8",
    }).trim(),
    testFilesDirty:
      execFileSync(
        "git",
        ["status", "--porcelain", "--", "web/scripts/e2e", "web/package.json"],
        { encoding: "utf8", cwd: repoRoot },
      ).trim().length > 0,
    runtime: {
      attribution: "operator-supplied; not runtime digest verification",
      web: revision(process.env.GELABBER_E2E_WEB_SHA),
      api: revision(process.env.GELABBER_E2E_API_SHA),
      media: revision(process.env.GELABBER_E2E_MEDIA_SHA),
    },
    browser: {
      engine,
      version: browser.version(),
      platform: process.platform,
      node: process.version,
    },
    environment: {
      url: base,
      requestedNetwork: relay ? "relay" : "direct",
      https: base.startsWith("https:"),
      capture: "synthetic changing canvas; fake microphone",
      autoplay: "browser default; no policy override",
      sfuLoopbackIceAdapter: {
        enabled: sfuLoopbackIce,
        name: "explicit-own-SFU-loopback-ICE-topology-control",
        scope:
          "local Firefox forced-relay adapter only; no default/WAN acceptance",
        nativeMidIndexOverride: false,
      },
      firefoxLoopbackIceAdapter: {
        enabled: firefoxLoopbackIce,
        pref: "media.peerconnection.ice.loopback",
        value: firefoxLoopbackIce ? true : "browser default",
        scope: "explicit local Firefox forced-relay test profile only",
      },
    },
    limitations: [
      "Automated local/CI subset; not complete 11b/c/d acceptance",
      "No native display picker, audible two-device speech, WAN or production test",
      "No SFU publication/task telemetry; client bounds only",
      "Accounts remain as isolated example.test fixtures; owned servers are deleted",
    ],
    results: [],
    cleanup: [],
  };
  // How long each fixture step took, in the fixture's row (GEL-423).
  const { steps: fixtureSteps, step } = stepLog();
  // The running case's steps, for its row: which step ran out, and how long
  // each before it took (GEL-443). Outside a case a step only runs.
  let caseSteps = null;
  const caseStep = (name, action) =>
    caseSteps ? caseSteps.step(name, action) : action();
  const reportPath =
    process.env.GELABBER_E2E_REPORT ?? "/tmp/gelabber-e2e/report.json";
  let lastFinished = null;
  const lateStrays = [];
  // A promise a scenario left behind can reject after its row is written.
  // Node would end the run on it, before the report and the runner's
  // teardown, and every later profile would find the ports taken (GEL-453).
  // It fails by name instead, and the run goes on.
  process.on("unhandledRejection", (error) => {
    const reason = safeError(error);
    process.exitCode = 1;
    const row = {
      id: "stray-rejection",
      status: "FAIL",
      reason,
      classification: "test-error",
      // Where it came from; `during` and `after` only say when it arrived.
      site: failureSite(error?.stack),
      harnessSite: harnessSite(error?.stack),
      during: report.checkpoint?.case ?? null,
      after: lastFinished,
      at: new Date().toISOString(),
    };
    console.log(`FAIL stray-rejection (${reason})`);
    if (!report.finishedAt) {
      report.results.push(row);
      return;
    }
    // The report is written: such a row goes beside it, as .startup.json
    // and .teardown.json do.
    lateStrays.push(row);
    writeFile(
      `${reportPath}.stray.json`,
      `${JSON.stringify({ status: "FAIL", results: lateStrays }, null, 2)}\n`,
      { mode: 0o600 },
    ).catch(() => console.log("FAIL stray-rejection-report-write-error"));
  });
  async function actor(label) {
    // The scenarios find controls by their German names, and the
    // app follows the browser's language (src/i18n/locale.ts), English on CI.
    const context = await browser.newContext({
      locale: "de-DE",
      permissions:
        engine === "chromium" && !label.includes("Watch")
          ? ["camera", "microphone"]
          : [],
    });
    await context.addInitScript(instrument, { relay });
    const page = await context.newPage();
    page.setDefaultTimeout(12_000);
    const email = `e2e-${suffix}-${actors.length}@example.test`;
    const result = { page, context, label, email, password };
    const closeContext = context.close.bind(context);
    context.close = async (...args) => {
      await closeContext(...args);
      completedActorContextCloses.add(context);
    };
    actors.push(result);
    await step(`${label}-register-page`, async () => {
      await page.goto(`${base}/register`);
      await page.getByLabel("Name", { exact: true }).fill(`E2E ${label}`);
      await page
        .getByLabel("Benutzername")
        .fill(`e2e.${randomBytes(6).toString("hex")}`);
    });
    await step(`${label}-register-submit`, async () => {
      await page.getByLabel("E-Mail-Adresse").fill(email);
      await page.getByLabel("Passwort", { exact: true }).fill(password);
      await page
        .getByRole("button", { name: "Registrieren", exact: true })
        .click();
      await page.waitForURL((url) => !url.pathname.includes("register"));
    });
    const session = await api(result, "/auth/session");
    check(session.body?.user?.id, "registration-session-missing");
    result.id = session.body.user.id;
    return result;
  }
  // Only this fixture's steps: scenarios register more actors, and build
  // more fixtures, through the same log.
  async function fixture() {
    const from = fixtureSteps.length;
    try {
      return { ...(await buildFixture()), steps: fixtureSteps.slice(from) };
    } catch (error) {
      if (error && typeof error === "object")
        error.fixtureSteps = fixtureSteps.slice(from);
      throw error;
    }
  }
  async function buildFixture() {
    const owner = await actor("Publisher");
    let dialog;
    // The owner's invite requests from here on, for a failed invite step
    // (GEL-423).
    const invites = inviteRequests(owner.page);
    await step("server-create", async () => {
      await owner.page
        .getByRole("button", { name: "Server erstellen", exact: true })
        .first()
        .click();
      dialog = owner.page.getByRole("dialog", { name: "Server erstellen" });
      await dialog.getByLabel("Name", { exact: true }).fill(`E2E ${suffix}`);
      await dialog
        .getByRole("button", { name: "Erstellen", exact: true })
        .click();
      // Creating a community opens its overview with an invite link already
      // made. Keep the link, then select the actual text channel through the
      // UI before continuing the message scenarios.
      await owner.page.waitForURL(/\/s\/[^/]+(?:\/c\/[^/]+)?$/);
    });
    const serverId = new URL(owner.page.url()).pathname.split("/")[2];
    const invite = await step("invite-link", async () => {
      dialog = owner.page.getByRole("dialog", { name: /einladen$/ });
      try {
        await owner.page.waitForFunction(() =>
          document
            .querySelector('input[aria-label="Einladungslink"]')
            ?.value.includes("/invite/"),
        );
      } catch (error) {
        if (error && typeof error === "object")
          error.evidence = {
            inviteRequests: invites.list(),
            page: await deadlineProbe(
              () => owner.page.evaluate(invitePageState),
              Date.now() + 2_000,
            ).catch(() => null),
          };
        throw error;
      }
      const link = await dialog
        .getByRole("textbox", { name: "Einladungslink" })
        .inputValue();
      // Closing the dialog revokes a link nobody copied or shared
      // (inviteSession.ts), so take it the way a user would first.
      await dialog
        .getByRole("button", { name: "Link kopieren", exact: true })
        .click();
      await dialog
        .getByRole("button", { name: "Schließen", exact: true })
        .click();
      return link;
    });
    servers.push({ owner, id: serverId });
    const detail = await api(owner, `/servers/${serverId}`);
    check(detail.status === 200, "fixture-server-detail-missing");
    const textChannel = detail.body.channels.find(
      (item) => item.kind === "text",
    );
    check(textChannel?.id, "fixture-text-channel-missing");
    const textPath = `/s/${serverId}/c/${textChannel.id}`;
    await step("text-channel-open", async () => {
      await owner.page
        .locator(`a.channel-row-link[href="${textPath}"]`)
        .click();
      await owner.page.waitForURL((url) => url.pathname === textPath);
    });
    // In a case, its row lists these steps.
    async function channel(name, kind = "Sprache") {
      await caseStep("channel-menu", async () => {
        await owner.page.locator("summary.server-sidebar-menu-button").click();
        await owner.page
          .getByRole("button", { name: "Kanal erstellen", exact: true })
          .click();
      });
      dialog = owner.page.getByRole("dialog", { name: "Kanal erstellen" });
      await caseStep("channel-form", async () => {
        await dialog.getByText(kind, { exact: true }).click();
        await dialog.getByLabel("Name", { exact: true }).fill(name);
      });
      const response = await caseStep("channel-create", () =>
        responseTo(
          owner.page,
          (r) =>
            new URL(r.url()).pathname === `/api/servers/${serverId}/channels` &&
            r.request().method() === "POST",
          () =>
            dialog
              .getByRole("button", { name: "Erstellen", exact: true })
              .click(),
        ),
      );
      check(
        [200, 201].includes(response.status()),
        "channel-fixture-create-rejected",
        { status: response.status() },
      );
      const created = await response.json();
      const path = `/s/${serverId}/c/${created.id}`;
      await caseStep("channel-open", () =>
        owner.page.locator(`.channel-sidebar a[href="${path}"]`).click(),
      );
      return path;
    }
    const voicePath = await step("voice-channel-a", () =>
      channel("E2E Voice A"),
    );
    // Other scenarios open it by its name.
    await step("voice-channel-b", () => channel("E2E Voice B"));
    async function join(who) {
      await who.page.goto(invite);
      await who.page
        .getByRole("button", { name: "Beitreten", exact: true })
        .click();
      await who.page.waitForURL(/\/s\//);
      await who.page.goto(`${base}${voicePath}`);
    }
    const member = await actor("Member");
    const watcher = await actor("Watch");
    await step("Member-join", () => join(member));
    await step("Watch-join", () => join(watcher));
    await step("Publisher-voice-open", () =>
      owner.page.goto(`${base}${voicePath}`),
    );
    return {
      owner,
      member,
      watcher,
      join,
      channel,
      serverId,
      textPath,
      voicePath,
      base,
    };
  }
  let isolation = null,
    isolationBlocked = false,
    nativeInterfaceBlocked = false;
  function setIsolation(restore) {
    isolation = restore;
  }
  async function run(id, predecessors, task, { setup = false } = {}) {
    if (!requiredCase(selected, id, setup)) return notRun(id, predecessors);
    if (isolationBlocked || nativeInterfaceBlocked) {
      blocked(
        id,
        nativeInterfaceBlocked
          ? "native-browser-interface-unavailable"
          : "fixture-recovery-failed",
        predecessors,
        { setup },
      );
      return { id, status: "BLOCKED" };
    }
    const at = new Date().toISOString();
    report.checkpoint = {
      case: id,
      stage: "started",
      at,
      completeAcceptance: false,
    };
    const checkpointPath =
      (process.env.GELABBER_E2E_REPORT ?? "/tmp/gelabber-e2e/report.json") +
      ".checkpoint.json";
    await mkdir(dirname(checkpointPath), { recursive: true });
    await writeFile(checkpointPath, JSON.stringify(report) + "\n", {
      mode: 0o600,
    });
    const start = Date.now();
    let row;
    const steps = stepLog();
    caseSteps = steps;
    try {
      if (isolation) await isolation();
      row = {
        id,
        status: "PASS",
        classification: "observed-pass",
        metrics: await task(),
      };
    } catch (error) {
      if (error instanceof NativeInterfaceFailure)
        nativeInterfaceBlocked = true;
      row = {
        id,
        status: "FAIL",
        reason: safeError(error),
        classification:
          error instanceof NativeInterfaceFailure
            ? "test-error"
            : error instanceof CheckFailure && error.metrics?.controlConfirmed
              ? "confirmed-product-failure"
              : error instanceof CheckFailure && /fixture/.test(error.message)
                ? "test-error"
                : "unconfirmed-failure",
        ...failureEvidence(error),
        ...(error instanceof CheckFailure ||
        error instanceof NativeInterfaceFailure
          ? { metrics: error.metrics }
          : {}),
      };
      // A failed fixture's step times sit where its PASS row has them.
      if (Array.isArray(error?.fixtureSteps))
        row.metrics = { ...row.metrics, steps: error.fixtureSteps };
      // What a fixture or a scenario found out about its failure.
      // Never over a metric of the scenario's own.
      if (error?.evidence) row.metrics = { ...error.evidence, ...row.metrics };
    } finally {
      caseSteps = null;
    }
    // A case's own steps, where a fixture's row has its own.
    if (steps.steps.length > 0 && !Array.isArray(row.metrics?.steps))
      row.metrics = { ...row.metrics, steps: steps.steps };
    if (isolation && !nativeInterfaceBlocked) {
      try {
        await isolation();
      } catch {
        isolationBlocked = true;
        row.fixtureRecovery = "BLOCKED";
      }
    }
    row.at = at;
    row.durationMs = Date.now() - start;
    row.predecessors = predecessors;
    report.results.push(row);
    lastFinished = id;
    console.log(`${row.status} ${id}${row.reason ? ` (${row.reason})` : ""}`);
    return row;
  }
  function notRun(id, predecessors = []) {
    const row = {
      id,
      status: "NOT_RUN",
      classification: "not-executed",
      reason: "not-selected-in-this-run",
      predecessors,
      at: new Date().toISOString(),
    };
    report.results.push(row);
    console.log(`NOT_RUN ${id} (${row.reason})`);
    return row;
  }
  function blocked(id, reason, predecessors = [], { setup = false } = {}) {
    if (!requiredCase(selected, id, setup)) return notRun(id, predecessors);
    report.results.push({
      id,
      status: "BLOCKED",
      classification: "blocked",
      reason,
      predecessors,
      at: new Date().toISOString(),
    });
    console.log(`BLOCKED ${id} (${reason})`);
  }
  async function finish() {
    // Stop browser traffic before deleting only the servers created by this run.
    for (const who of actors) {
      // Scenario finally already closed these owned contexts successfully.
      // An unexpected page closure or rejected context close remains an error.
      if (completedActorContextCloses.has(who.context) && who.page.isClosed())
        continue;
      if (who.nativeEvaluationUnusable) {
        const closed = await deadlineProbe(
          () => who.nativeAbortClose,
          Date.now() + 5_000,
        ).catch(() => false);
        if (closed === false) {
          report.nativeAbortCloseFailed = true;
          process.exitCode = 1;
          report.results.push({
            id: "native-abort-close",
            setup: true,
            status: "FAIL",
            classification: "test-error",
            reason: "native-abort-close-failed",
          });
        }
        continue;
      }
      try {
        await nativeEvaluate(who, () => {
          for (const pc of window.__e2e.peers) pc.close();
          for (const { ws } of window.__e2e.sockets) ws.close();
        });
      } catch (error) {
        report.nativeCloseInterfaceFailed = true;
        report.results.push({
          id: "native-stop-evaluate",
          setup: true,
          status: "FAIL",
          classification: "test-error",
          reason:
            error instanceof NativeInterfaceFailure
              ? "native-stop-interface-failed"
              : "native-stop-evaluate-rejected",
        });
        process.exitCode = 1;
      }
    }
    for (const { owner, id, deleted } of servers) {
      if (deleted) {
        report.cleanup.push({
          target: "owned-test-server",
          status: 204,
          source: "scenario-confirmed-delete",
        });
        continue;
      }
      let stage = "create-cleanup-context",
        context;
      const statuses = {};
      try {
        // A separate login lets logout/revocation scenarios leave the original socket untouched.
        context = await deadlineProbe(
          () => browser.newContext({ locale: "de-DE" }),
          Date.now() + 12_000,
        );
        const page = await deadlineProbe(
          () => context.newPage(),
          Date.now() + 5_000,
        );
        stage = "load-login";
        await page.goto(`${base}/login`);
        await page.getByLabel("E-Mail-Adresse").fill(owner.email);
        await page.getByLabel("Passwort", { exact: true }).fill(password);
        stage = "submit-login";
        const login = await responseTo(
          page,
          (r) =>
            new URL(r.url()).pathname === "/api/auth/login" &&
            r.request().method() === "POST",
          () =>
            page.getByRole("button", { name: "Anmelden", exact: true }).click(),
        );
        statuses.login = login.status();
        stage = "wait-login-redirect";
        await page.waitForURL((url) => !url.pathname.includes("login"));
        stage = "delete-owned-server";
        const response = await api(
          { page },
          `/servers/${id}`,
          "DELETE",
          undefined,
          10_000,
        );
        statuses.delete = response.status;
        stage = "logout-cleanup-session";
        statuses.logout = (
          await api({ page }, "/auth/logout", "POST", undefined, 10_000)
        ).status;
        check(statuses.logout === 200, "fixture-cleanup-logout-failed");
        report.cleanup.push({
          target: "owned-test-server",
          status: response.status,
          stage: "complete",
          statuses,
        });
      } catch {
        report.cleanup.push({
          target: "owned-test-server",
          status: "FAILED",
          reason: "cleanup-interface-or-deadline",
          stage,
          statuses,
        });
      } finally {
        if (context)
          await deadlineProbe(() => context.close(), Date.now() + 5_000).catch(
            () => {
              process.exitCode = 1;
              report.cleanupContextCloseFailed = true;
              report.results.push({
                id: "cleanup-context-close",
                setup: true,
                status: "FAIL",
                classification: "test-error",
                reason: "cleanup-context-close-failed",
              });
            },
          );
      }
    }
    await deadlineProbe(() => browser.close(), Date.now() + 5_000).catch(() => {
      process.exitCode = 1;
      report.browserCloseFailed = true;
      report.results.push({
        id: "cleanup-browser-close",
        setup: true,
        status: "FAIL",
        classification: "test-error",
        reason: "cleanup-browser-close-failed",
      });
    });
    // No await between finishedAt, the gate and serialising the report: a
    // stray rejection lands either in both or in .stray.json.
    await mkdir(dirname(reportPath), { recursive: true });
    report.finishedAt = new Date().toISOString();
    for (const id of gate(report.results, selected, report.cleanup).absent)
      blocked(id, "selected-case-unknown-or-not-reached");
    const expected = JSON.parse(
      process.env.GELABBER_E2E_EXPECTED_FAILURES || "{}",
    );
    report.gate = gate(report.results, selected, report.cleanup, expected);
    for (const { id, issue, reason } of report.gate.expectedFailures)
      console.log(`EXPECTED FAIL ${id} (${issue}): ${reason}`);
    for (const { id, issue, reason, site } of report.gate.otherFailures)
      console.log(
        `FAIL of an expected failure for another reason: ${id} ${reason} at ${site} (listed under ${issue})`,
      );
    for (const { id, issue } of report.gate.nowPassing)
      console.log(
        `PASS of an expected failure: remove ${id} from its profile's list (${issue})`,
      );
    await writeFile(reportPath, `${JSON.stringify(report, null, 2)}\n`, {
      mode: 0o600,
    });
    if (!report.gate.passed) process.exitCode = 1;
    console.log(
      `Automated gate ${report.gate.passed ? "PASS" : "FAIL"}; redacted report written; complete acceptance remains open.`,
    );
  }
  return {
    actor,
    wants: (id) => wanted(selected, id),
    setup: (id, predecessors, task) =>
      run(id, predecessors, task, { setup: true }),
    fixture,
    markServerDeleted(id) {
      const owned = servers.find((s) => s.id === id);
      check(owned, "fixture-delete-not-owned");
      owned.deleted = true;
    },
    setIsolation,
    run,
    step: caseStep,
    blocked,
    finish,
    report,
    base,
    relay,
    browser,
    actors,
  };
}
export async function snapshot(actor) {
  return nativeEvaluate(actor, sample);
}
/** Answers the app's own confirm dialog (not a native `window.confirm`). */
export async function confirmDialog(actor, label) {
  await actor.page
    .getByRole("alertdialog")
    .getByRole("button", { name: label, exact: true })
    .click();
}
// "Live gehen" is the call bar's Live control: a menu where a Live can carry
// sound, a single toggle elsewhere. While live it opens the list of who
// watches, which holds the button "Live beenden".
const LIVE_ENTRIES = new Set(["Live gehen", "Live beenden"]);
/** A Live's tile on the channel page's stage, where Lives are watched: its
 * caption has the LIVE badge. */
export function liveTiles(page) {
  return page
    .locator("figure")
    .filter({ has: page.locator("figcaption.voice-live-caption") });
}
// Scenarios say "Beitreten" for the voice room's join control, which reads
// so, or "Hierher wechseln" from another call. Only the room's: the Live
// hint and the live toast offer their own "Zuschauen" from elsewhere.
const VOICE_JOIN = /^(Beitreten|Hierher wechseln)$/;
/** Opens the microphone and headset beside the room's join control. A join
 * starts as the last call left them (GEL-114), so a scenario that muted an
 * actor would otherwise hand the next one a muted microphone. */
export async function openJoinAudio(actor) {
  const room = actor.page.locator(".voice-room");
  await room.getByRole("button", { name: VOICE_JOIN }).first().waitFor();
  const closed = (name) =>
    room.getByRole("button", { name, exact: true, pressed: true });
  // The headset first: turning it on brings back the microphone choice.
  for (const name of ["Taubschalten", "Stummschalten"])
    if (await closed(name).count()) await closed(name).first().click();
  for (const name of ["Taubschalten", "Stummschalten"])
    await closed(name).first().waitFor({ state: "hidden" });
}
async function joinVoiceRoom(actor) {
  await actor.page
    .locator(".voice-room")
    .getByRole("button", { name: VOICE_JOIN })
    .first()
    .click();
}
export async function click(actor, name) {
  if (name === "Beitreten") {
    await joinVoiceRoom(actor);
    return;
  }
  if (name === "Kamera") {
    // On air only once the preview is confirmed; off needs no question.
    const control = actor.page
      .getByRole("button", { name, exact: true })
      .first();
    const on = (await control.getAttribute("aria-pressed")) === "true";
    await control.click();
    if (!on)
      await actor.page
        .getByRole("dialog")
        .getByRole("button", { name: "Kamera einschalten", exact: true })
        .click();
    return;
  }
  if (LIVE_ENTRIES.has(name)) {
    const control = actor.page
      .getByRole("button", { name: "Live gehen", exact: true })
      .first();
    const popup = await control.getAttribute("aria-haspopup");
    const live = (await control.getAttribute("aria-pressed")) === "true";
    await control.click();
    if (popup === null) return;
    if (live) {
      // Live: the press lists who watches; "Live gehen" only opens it.
      if (name === "Live beenden")
        await actor.page
          .locator(".voice-watchers")
          .getByRole("button", { name, exact: true })
          .click();
      return;
    }
    await actor.page.getByRole("menuitem", { name, exact: true }).click();
    return;
  }
  if (name === "Zuschauen") {
    // A Live is watched in its voice channel: join the call first, then
    // the tile's button, not the hint's or a toast's.
    const room = actor.page.locator(".voice-room");
    const join = room.getByRole("button", { name: VOICE_JOIN });
    const watch = room.getByRole("button", { name, exact: true });
    // Right after a navigation the room is not drawn yet: decide only once
    // it shows the join control or a Live to watch.
    await join.or(watch).first().waitFor();
    if (await join.count()) await joinVoiceRoom(actor);
    await watch.first().click();
    return;
  }
  if (
    name === "Abmelden" &&
    !(await actor.page
      .getByRole("button", { name, exact: true })
      .first()
      .isVisible())
  ) {
    // The account popover under the avatar holds it, as a menu entry, and
    // it asks first (GEL-277).
    await actor.page.locator(".user-panel-profile").first().click();
    await actor.page.getByRole("menuitem", { name, exact: true }).click();
    await actor.page
      .getByRole("alertdialog", { name: "Von Gelabber abmelden?" })
      .getByRole("button", { name, exact: true })
      .click();
    return;
  }
  const target = actor.page.getByRole("button", { name, exact: true }).first();
  // Message actions live in a toolbar that takes pointer events only while
  // its row is hovered or focused.
  const row = target.locator(
    "xpath=ancestor::*[contains(concat(' ', normalize-space(@class), ' '), ' lr-message-row ')][1]",
  );
  if ((await row.count()) > 0) await row.hover();
  await target.click();
}
/** Loads `path` as a new page, outside any call. A reload no longer ends
 * the call the page is in: the tab joins it again (GEL-290). So the actor
 * leaves first, as a person would, and every scenario still starts its
 * own call with its own join. */
export async function navigate(actor, path, base) {
  // The open call bar's: a closing one plays its exit inert.
  const leave = actor.page
    .locator('.voice-session-dock[data-state="open"] .voice-control-leave')
    .first();
  if (await leave.count()) {
    await leave.click();
    await leave.waitFor({ state: "detached" });
  }
  await actor.page.goto(`${base}${path}`);
}
