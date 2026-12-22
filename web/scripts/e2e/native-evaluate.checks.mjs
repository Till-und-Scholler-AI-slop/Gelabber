/* global setTimeout, clearTimeout */
import { test } from "node:test";
import assert from "node:assert/strict";
import { setImmediate as settle } from "node:timers/promises";
import { nativeEvaluate, NativeInterfaceFailure } from "./native-evaluate.mjs";
test("pending native evaluation is bounded, fails visibly, and never yields fabricated media data", async (t) => {
  // The mocked clock moves only on tick(): the evaluation stays pending for
  // its whole budget and fails the moment the budget is spent, however
  // slowly the machine runs.
  t.mock.timers.enable({ apis: ["Date", "setTimeout"] });
  const actor = { page: { evaluate: () => new Promise(() => {}) } };
  let outcome = "pending";
  const evaluation = nativeEvaluate(actor, function sample() {}, undefined, 50);
  evaluation.then(
    () => (outcome = "resolved"),
    () => (outcome = "rejected"),
  );
  await settle();
  t.mock.timers.tick(49);
  await settle();
  assert.equal(outcome, "pending", "the evaluation ended before its budget");
  t.mock.timers.tick(1);
  await settle();
  assert.equal(outcome, "rejected", "the evaluation outlived its budget");
  await assert.rejects(
    evaluation,
    (e) =>
      e instanceof NativeInterfaceFailure &&
      e.metrics.testError &&
      e.metrics.nativeDataAvailable === false &&
      e.metrics.stage === "outer-page-evaluate",
  );
});
test("native success and rejection propagate unchanged and cannot be replaced with a timeout pass", async () => {
  const data = { decoded: 12, rendered: 7 };
  assert.equal(
    await nativeEvaluate({ page: { evaluate: async () => data } }, () => {}),
    data,
  );
  const error = new TypeError("native control");
  await assert.rejects(
    nativeEvaluate(
      {
        page: {
          evaluate: async () => {
            throw error;
          },
        },
      },
      () => {},
    ),
    (e) => e === error,
  );
});
import { until, observe, CheckFailure } from "./harness.mjs";
import { deadlineProbe } from "./native-evaluate.mjs";
test("actual until/observe bound never-resolving probe, quarantine it and reject late success", async (t) => {
  // A mocked clock: the 3 ms budgets expire once the probe is pending, not
  // before a slow machine starts it.
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now: Date.now() });
  const pending = () => new Promise(() => {});
  const stuck = until(pending, () => true, "strict-progress", 3);
  stuck.catch(() => {});
  await settle();
  t.mock.timers.tick(3);
  await assert.rejects(stuck, NativeInterfaceFailure);
  await assert.rejects(
    observe(3, pending),
    (e) => e.metrics.stage === "probe-quarantined",
  );
  let accepted = 0;
  const late = () =>
    new Promise((resolve) => setTimeout(() => resolve({ frames: 99 }), 20));
  const overdue = until(
    late,
    () => {
      accepted++;
      return true;
    },
    "strict-progress",
    3,
  );
  overdue.catch(() => {});
  await settle();
  t.mock.timers.tick(3);
  await assert.rejects(overdue, NativeInterfaceFailure);
  t.mock.timers.tick(17);
  await settle();
  assert.equal(accepted, 0, "the late answer was accepted");
  assert.equal(
    await until(
      async () => 7,
      (n) => n === 7,
      "strict-progress",
      100,
    ),
    7,
  );
});
test("remaining parent budget reaches snapshot and timed-out page is closed once and never sampled again", async (t) => {
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now: Date.now() });
  let calls = 0,
    closes = 0;
  const actor = {
    page: {
      evaluate: () => {
        calls++;
        return new Promise(() => {});
      },
      close: async () => {
        closes++;
      },
    },
  };
  const probe = deadlineProbe(
    () => nativeEvaluate(actor, function sample() {}),
    Date.now() + 4,
  );
  probe.catch(() => {});
  await settle();
  assert.equal(calls, 1, "the page was not asked");
  t.mock.timers.tick(4);
  await assert.rejects(probe, NativeInterfaceFailure);
  // The real clock again: a page that escaped quarantine is asked again and
  // fails on its own deadline instead of hanging the test.
  t.mock.timers.reset();
  await assert.rejects(
    nativeEvaluate(actor, function sample() {}),
    NativeInterfaceFailure,
  );
  assert.equal(calls, 1);
  assert.equal(closes, 1);
  assert.equal(actor.nativeEvaluationUnusable, true);
});
import vm from "node:vm";
import { sample } from "./probe.mjs";
test("actual sample native getStats deadline stays distinct from outer evaluate and does not substitute empty frames", async (t) => {
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now: Date.now() });
  const context = vm.createContext({
    window: {
      __e2e: {
        peers: [
          {
            connectionState: "connected",
            iceConnectionState: "connected",
            getStats: () => new Promise(() => {}),
          },
        ],
      },
    },
    setTimeout,
    clearTimeout,
    Date,
  });
  const collect = vm.runInContext(`(${sample.toString()})`, context);
  let nativeError;
  const collected = collect({ deadlineEpochMs: Date.now() + 5 });
  collected.catch(() => {});
  t.mock.timers.tick(5);
  await assert.rejects(collected, (e) => {
    nativeError = e;
    return e.message.startsWith("E2E_NATIVE_STATS_DEADLINE");
  });
  const actor = {
    page: {
      evaluate: async () => {
        throw nativeError;
      },
      close: async () => {},
    },
  };
  await assert.rejects(
    nativeEvaluate(actor, function sample() {}),
    (e) =>
      e.metrics.stage === "native-getStats" &&
      e.metrics.nativeDataAvailable === false &&
      e.metrics.nativePCordinal === 0 &&
      e.metrics.connection === "connected" &&
      e.metrics.ice === "connected",
  );
});

function peerSnapshotFixture(peers) {
  const context = vm.createContext({
    window: {
      __e2e: {
        peers,
        voiceRoster: [],
        incomingTracks: [],
        heldTracks: [],
        mediaElements: new Set(),
        captures: [],
        sockets: [],
      },
    },
    document: { querySelectorAll: () => [] },
    setTimeout,
    clearTimeout,
    // The sample reads the test's clock, mocked or not.
    Date,
  });
  return vm.runInContext(`(${sample.toString()})`, context);
}

function assertUnavailableClosedPeer(peer) {
  assert.equal(peer.connection, "closed");
  assert.equal(peer.ice, "closed");
  assert.equal(peer.nativeSnapshotAvailable, false);
  for (const field of ["transceivers", "senders", "receivers", "localSdpBytes"])
    assert.equal(peer[field], null);
  for (const field of ["selected", "inbound", "outbound"])
    assert.equal(peer[field].length, 0);
}

test("actual sample skips native getters for an already closed peer", async () => {
  let calls = 0;
  const peer = { connectionState: "closed" };
  for (const method of [
    "getStats",
    "getTransceivers",
    "getSenders",
    "getReceivers",
  ])
    peer[method] = () => {
      calls++;
      throw new Error("closed native getter must not run");
    };
  const snapshot = await peerSnapshotFixture([peer])();
  assertUnavailableClosedPeer(snapshot.peers[0]);
  assert.equal(calls, 0);
});

test("actual sample reports a close-racing pending getStats as unavailable and still samples the next live peer", async (t) => {
  // A mocked clock: the closing peer's stats wait runs out at exactly 45 of
  // the 50 ms, and the live peer is sampled with 5 ms left, however slowly
  // the machine runs.
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now: Date.now() });
  const retired = {
    connectionState: "connected",
    getStats: () => {
      retired.connectionState = "closed";
      return new Promise(() => {});
    },
  };
  let liveCalls = 0;
  const live = {
    connectionState: "connected",
    iceConnectionState: "connected",
    getStats: async () => {
      liveCalls++;
      return new Map();
    },
    getTransceivers: () => [],
    getSenders: () => [],
    getReceivers: () => [],
  };
  const pending = peerSnapshotFixture([retired, live])({
    deadlineEpochMs: Date.now() + 50,
  });
  await settle();
  t.mock.timers.tick(45);
  const snapshot = await pending;
  assertUnavailableClosedPeer(snapshot.peers[0]);
  assert.equal(snapshot.peers[1].connection, "connected");
  assert.equal(liveCalls, 1);
});

test("actual sample reports a close-racing getStats rejection without invented native measurements", async (t) => {
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now: Date.now() });
  const peer = {
    connectionState: "connected",
    getStats: async () => {
      peer.connectionState = "closed";
      throw new Error("closed native stats rejection");
    },
  };
  const snapshot = await peerSnapshotFixture([peer])({
    deadlineEpochMs: Date.now() + 50,
  });
  assertUnavailableClosedPeer(snapshot.peers[0]);
});

test("actual sample never hides a non-timeout getStats failure on a live peer", async (t) => {
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now: Date.now() });
  const error = new TypeError("live native stats rejection");
  const peer = {
    connectionState: "connected",
    getStats: async () => {
      throw error;
    },
  };
  await assert.rejects(
    peerSnapshotFixture([peer])({ deadlineEpochMs: Date.now() + 50 }),
    (e) => e === error,
  );
});
test("already expired absolute budget never starts probe or evaluation work", async () => {
  let called = 0;
  await assert.rejects(
    deadlineProbe(() => {
      called++;
    }, Date.now() - 1),
    NativeInterfaceFailure,
  );
  const actor = {
    page: {
      evaluate: () => {
        called++;
      },
      close: async () => {},
    },
  };
  await assert.rejects(
    nativeEvaluate(actor, () => {}, undefined, -1),
    NativeInterfaceFailure,
  );
  assert.equal(called, 0);
});
import { pollPause } from "./harness.mjs";
test("actual polling source waits out an early-waking final timer without launching a tail probe or accepting after deadline", async () => {
  let now = 0,
    calls = 0,
    accepts = 0;
  const context = vm.createContext({
    Date: { now: () => now },
    pause: async (ms) => {
      now += Math.max(1, ms - 1);
    },
    deadlineProbe: async (probe, end) => {
      assert.ok(now < end);
      return probe();
    },
    CheckFailure,
  });
  vm.runInContext(
    `const pollPause=${pollPause.toString()};const until=${until.toString()};const observe=${observe.toString()};`,
    context,
  );
  const observation = await vm.runInContext("observe", context)(
    50,
    async () => {
      calls++;
      return { frames: 7 };
    },
  );
  assert.equal(calls, 1);
  assert.equal(observation.frames, 7);
  assert.equal(now, 50);
  now = 0;
  calls = 0;
  await assert.rejects(
    vm.runInContext("until", context)(
      async () => {
        calls++;
        return { frames: 0 };
      },
      () => {
        accepts++;
        return false;
      },
      "strict-progress",
      50,
    ),
    CheckFailure,
  );
  assert.equal(calls, 1);
  assert.equal(accepts, 1);
  assert.equal(now, 50);
  now = 0;
  const pollTimes = [];
  const cadenceProbe = async () => {
    pollTimes.push(now);
    return { frames: now };
  };
  const final = await vm.runInContext("observe", context)(450, cadenceProbe);
  assert.deepEqual(pollTimes, [0, 200]);
  assert.equal(final.frames, 200);
  assert.equal(now, 450);
  now = 0;
  pollTimes.length = 0;
  await assert.rejects(
    vm.runInContext("until", context)(
      cadenceProbe,
      () => false,
      "strict-progress",
      450,
    ),
    (e) => e instanceof CheckFailure && e.metrics.last.frames === 200,
  );
  assert.deepEqual(pollTimes, [0, 200]);
  assert.equal(now, 450);
  // GEL-36: a probe 2 ms before the end ran out of its budget and failed
  // the run as a broken native interface. Less than a quarter second
  // left: no further probe, the window is waited out.
  for (const window of [202, 449]) {
    now = 0;
    pollTimes.length = 0;
    const edge = await vm.runInContext("observe", context)(
      window,
      cadenceProbe,
    );
    assert.deepEqual(pollTimes, [0]);
    assert.equal(edge.frames, 0);
    assert.equal(now, window);
    now = 0;
    pollTimes.length = 0;
    await assert.rejects(
      vm.runInContext("until", context)(
        cadenceProbe,
        () => false,
        "strict-progress",
        window,
      ),
      (e) => e instanceof CheckFailure && e.metrics.last.frames === 0,
    );
    assert.deepEqual(pollTimes, [0]);
    assert.equal(now, window);
  }
  now = 0;
  accepts = 0;
  await assert.rejects(
    vm.runInContext("until", context)(
      async () => {
        now = 51;
        return { frames: 99 };
      },
      () => {
        accepts++;
        return true;
      },
      "strict-progress",
      50,
    ),
    CheckFailure,
  );
  assert.equal(accepts, 0);
});
test("actual queued native continuation and already-expired native stats never start work", async () => {
  const realNow = Date.now;
  let now = 0,
    calls = 0;
  const actor = {
    page: {
      evaluate: async () => {
        calls++;
      },
      close: async () => {},
    },
  };
  try {
    Date.now = () => now;
    const pending = nativeEvaluate(actor, () => {}, undefined, 10);
    now = 20;
    await assert.rejects(
      pending,
      (e) =>
        e instanceof NativeInterfaceFailure &&
        e.metrics.stage === "outer-page-evaluate-already-expired",
    );
    assert.equal(calls, 0);
    await actor.nativeAbortClose;
  } finally {
    Date.now = realNow;
  }
  const context = vm.createContext({
    window: {
      __e2e: {
        peers: [
          {
            connectionState: "connected",
            getStats: () => {
              calls++;
            },
          },
        ],
      },
    },
    setTimeout,
    clearTimeout,
  });
  const collect = vm.runInContext(`(${sample.toString()})`, context);
  await assert.rejects(collect({ deadlineEpochMs: Date.now() - 1 }), (e) =>
    e.message.startsWith("E2E_NATIVE_STATS_DEADLINE"),
  );
  assert.equal(calls, 0);
});
