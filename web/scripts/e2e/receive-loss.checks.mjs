// How the receive-loss scenario (GEL-412) judges its samples, without a
// browser: what the lossy viewer may do after the loss, and how its polling
// window ends.
import { test } from "node:test";
import assert from "node:assert/strict";
import { setTimeout as pause } from "node:timers/promises";
import {
  STALL_MS,
  lossyWatch,
  pollWindow,
  steadyWatch,
} from "./receive-loss.mjs";

const TOP = { spatial: 2, width: 1280 };
const LAYER_1 = { spatial: 1, width: 640 };

/** A viewer's samples every 200 ms, its frames advancing by 2 each unless
 * `frozen` says so for that sample's time. */
function samples(count, layer, extra = () => ({})) {
  let frames = 100;
  return Array.from({ length: count }, (_, i) => {
    const at = 1_000 + i * 200;
    const more = extra(at - 1_000);
    if (!more.frozen) frames += 2;
    return {
      present: true,
      connection: "connected",
      at,
      ...layer,
      frames,
      ...more,
    };
  });
}

function codeOf(watch, list) {
  try {
    for (const s of list) watch.observe(s);
  } catch (error) {
    return error.message;
  }
  return null;
}

test("a lossy viewer that keeps decoding below the top layer passes the watch (only the window's end fails it, GEL-489)", () => {
  // 60 s on layer 1, as recorded before the SFU's layer probe (GEL-489).
  assert.equal(codeOf(lossyWatch("recovery"), samples(300, LAYER_1)), null);
});

test("a lossy viewer that loses its Live after the loss fails with a code of its own", () => {
  const lost = samples(10, LAYER_1, (ms) =>
    ms >= 1_000 ? { present: false } : {},
  );
  assert.equal(
    codeOf(lossyWatch("recovery"), lost),
    "lossy-viewer-lost-live-after-loss",
  );
});

test("a lossy viewer whose connection fails after the loss fails with a code of its own", () => {
  const failed = samples(10, LAYER_1, (ms) =>
    ms >= 1_000 ? { connection: "failed" } : {},
  );
  assert.equal(
    codeOf(lossyWatch("recovery"), failed),
    "lossy-viewer-lost-live-after-loss",
  );
});

test("a lossy viewer without a forwarded layer fails with a code of its own", () => {
  const none = samples(10, LAYER_1, (ms) =>
    ms >= 1_000 ? { spatial: null } : {},
  );
  assert.equal(
    codeOf(lossyWatch("recovery"), none),
    "lossy-viewer-lost-live-after-loss",
  );
});

for (const [name, layer] of [
  ["layer 1", LAYER_1],
  ["the top layer", TOP],
]) {
  test(`a lossy viewer whose frames stand still on ${name} after the loss fails as stopped`, () => {
    const frozen = samples(30, layer, (ms) => ({
      frozen: ms >= 1_000 && ms <= 1_000 + STALL_MS + 200,
    }));
    assert.equal(
      codeOf(lossyWatch("recovery"), frozen),
      "lossy-viewer-stopped-after-loss",
    );
  });
}

test("a lossy viewer that stands still for no longer than the stall bound passes", () => {
  const paused = samples(30, LAYER_1, (ms) => ({
    frozen: ms > 1_000 && ms <= 1_000 + STALL_MS,
  }));
  assert.equal(codeOf(lossyWatch("recovery"), paused), null);
});

test("the other viewer still fails when it leaves the top layer", () => {
  const left = samples(10, TOP, (ms) => (ms >= 1_000 ? LAYER_1 : {}));
  assert.equal(
    codeOf(steadyWatch(TOP, "loss"), left),
    "other-viewer-left-top-layer",
  );
});

test("a poll that runs past the window's end finishes, and none starts after it", async () => {
  const windowMs = 1_000;
  const start = Date.now();
  let calls = 0;
  const result = await pollWindow(
    windowMs,
    async () => {
      calls++;
      // The second poll is still busy when the window ends, as a slow
      // native read on a busy runner.
      if (calls === 2)
        while (Date.now() <= start + windowMs + 50) await pause(10);
      return { n: calls };
    },
    () => false,
  );
  assert.deepEqual(result, { accepted: null, last: { n: 2 } });
  assert.equal(calls, 2);
});

test("a poll window returns the first sample it accepts", async () => {
  let calls = 0;
  const result = await pollWindow(
    60_000,
    async () => ({ n: ++calls }),
    (s) => s.n === 3,
  );
  assert.deepEqual(result.accepted, { n: 3 });
  assert.equal(calls, 3);
});
