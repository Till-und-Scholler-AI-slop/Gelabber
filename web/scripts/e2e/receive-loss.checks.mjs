// How the receive-loss scenario (GEL-412) judges its samples, without a
// browser: what the lossy viewer may do after the loss, and how its polling
// window ends.
import { test } from "node:test";
import assert from "node:assert/strict";
import { setTimeout as pause } from "node:timers/promises";
import {
  SETTLED_MS,
  STALL_MS,
  lossyWatch,
  pollWindow,
  rampedUp,
  rampUpMs,
  steadyWatch,
  viewerRecord,
} from "./receive-loss.mjs";

const TOP = { spatial: 2, temporal: 2, width: 1280 };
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

/** A viewer on `layer` since `heldMs` ago. */
function viewer(layer, heldMs) {
  const [s] = samples(1, layer);
  return {
    ...s,
    layerHistory: [
      [0, 2, s.at - heldMs - 5_000],
      [layer.spatial, layer.temporal, s.at - heldMs],
    ],
  };
}

test("the loss waits for a viewer that is on the top spatial layer but not yet on the top temporal one", () => {
  // Extended E2E run 50359556381, attempt 1: the other viewer sat at (2,0),
  // then settled at (1,2) without any loss of its own (GEL-652).
  const ramping = viewer({ ...TOP, temporal: 0 }, 2 * SETTLED_MS);
  assert.equal(rampedUp(ramping, TOP), false);
});

test("the loss waits until the other viewer has held the top layer, which it can leave 3.6 s after it got there", () => {
  // Run 50413977185, sample 5 (GEL-652).
  assert.equal(rampedUp(viewer(TOP, 3_598), TOP, SETTLED_MS), false);
  assert.equal(rampedUp(viewer(TOP, SETTLED_MS), TOP, SETTLED_MS), true);
});

test("the loss starts as soon as the lossy viewer is on the top layer", () => {
  assert.equal(rampedUp(viewer(TOP, 0), TOP), true);
});

test("the ramp-up runs from the first layer report to the first on the top spatial and temporal layer", () => {
  const history = [
    [0, 2, 1_000],
    [1, 2, 3_300],
    [2, 0, 4_400],
    [2, 2, 5_900],
  ];
  assert.equal(rampUpMs(history, TOP), 4_900);
  assert.equal(rampUpMs([[2, 2, 1_000]], TOP), 0);
  assert.equal(rampUpMs(history.slice(0, 3), TOP), null);
});

test("the server's record of a viewer is that viewer's alone, from the asked time on", () => {
  const line = (ms, message, fields) =>
    JSON.stringify({
      timestamp: new Date(10_000 + ms).toISOString(),
      level: "DEBUG",
      message: `viewer ${message}`,
      ...fields,
      target: "gelabber_media::sfu::estimate",
    });
  const bps = { estimate: 6_402_100, desired: 3_014_000 };
  const log = [
    "not a JSON line",
    line(-9_000, "estimate", { transport: "t1", ...bps }),
    line(-8_000, "layer", { consumer: "c1", transport: "t1", spatial: 2 }),
    line(100, "estimate", { transport: "t1", ...bps }),
    line(100, "estimate", { transport: "t2", ...bps }),
    line(200, "score", { consumer: "c1", transport: "t1", score: 10 }),
    line(200, "score", { consumer: "c2", transport: "t2", score: 4 }),
    line(300, "layer", {
      consumer: "c1",
      transport: "t1",
      spatial: 1,
      temporal: 2,
    }),
    line(400, "layer", { consumer: "c1", transport: "t1" }),
    "",
  ].join("\n");
  assert.deepEqual(viewerRecord(log, "c1", 10_000, 5_000), {
    estimates: [[100, 6_402, 3_014]],
    scores: [[200, 10]],
    layers: [
      [300, 1, 2],
      [400, null, null],
    ],
  });
  assert.equal(viewerRecord(log, "c3", 10_000, 5_000), null);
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
