/* global window */
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { watchPage } from "./page-evidence.mjs";

let browser;
before(async () => {
  browser = await chromium.launch();
});
after(async () => {
  await browser?.close();
});
async function page() {
  const p = await browser.newPage();
  await p.setContent('<div role="log"></div><div role="log"></div>');
  return p;
}

test("an answering page reports its long tasks and the elements it draws", async () => {
  const p = await page();
  const watch = await watchPage(p, { selector: '[role="log"]' });
  // A 300 ms task of the page's own; Chromium does not count the evaluate's.
  await p.evaluate(() =>
    window.setTimeout(() => {
      const end = Date.now() + 300;
      while (Date.now() < end);
    }),
  );
  await p.waitForFunction(() => window.__e2eLongTasks.count > 0);
  const evidence = await watch.evidence();
  watch.stop();
  assert.equal(evidence.crashedAt, null);
  assert.equal(evidence.closed, false);
  assert.equal(evidence.longTasksObserved, true);
  assert.equal(evidence.bareEvaluateAnswered, true);
  assert.equal(evidence.selectorMatches, 2);
  assert.ok(evidence.elements >= 2);
  assert.ok(evidence.longTasks.count >= 1);
  assert.ok(evidence.longTasks.maxMs >= 250, JSON.stringify(evidence));
  assert.ok(evidence.longTasks.totalMs >= evidence.longTasks.maxMs);
  assert.equal(typeof evidence.longTasks.sinceLastEndMs, "number");
  await p.close();
});

test("a page whose main thread never yields reports that the bare evaluate got no answer", async () => {
  const p = await page();
  const watch = await watchPage(p, { deadlineMs: 500 });
  // Never settles: the renderer stays busy until the browser closes.
  p.evaluate(() => {
    for (;;);
  }).catch(() => {});
  const evidence = await watch.evidence();
  watch.stop();
  assert.equal(evidence.crashedAt, null);
  assert.equal(evidence.bareEvaluateAnswered, false);
  assert.equal(typeof evidence.bareEvaluateMs, "number");
  assert.equal(evidence.longTasks, undefined);
});

test("a crashed renderer is reported as crashed", async () => {
  const p = await page();
  const watch = await watchPage(p);
  const crashed = p.waitForEvent("crash");
  const cdp = await p.context().newCDPSession(p);
  cdp.send("Page.crash").catch(() => {});
  await crashed;
  const evidence = await watch.evidence();
  watch.stop();
  assert.match(evidence.crashedAt, /^\d{4}-\d\d-\d\dT/);
  assert.equal(evidence.bareEvaluateAnswered, false);
});
