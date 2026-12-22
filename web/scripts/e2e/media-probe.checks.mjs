/* global URL, setTimeout, clearTimeout, setImmediate */
import { test } from "node:test";
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { setImmediate as settle } from "node:timers/promises";
import { createContext, runInContext } from "node:vm";
import {
  instrument,
  sample,
  sampleVideoConsumers,
  samplePublicationFlow,
  sendTimeline,
  startSendTimeline,
} from "./probe.mjs";
import {
  armPlaybackRetry,
  changingFrames,
  measuredVideo,
  watchSource,
} from "./media.mjs";
import { CheckFailure } from "./harness.mjs";

function watchControlFixture(appears, nativeConsumer = false) {
  let reads = 0,
    clicks = 0;
  const start = {
    count: async () => (++reads >= appears ? 1 : 0),
    first() {
      return this;
    },
    click: async ({ timeout }) => {
      assert.ok(timeout > 0);
      clicks++;
    },
  };
  const tiles = {
    filter() {
      return this;
    },
    getByRole: (_role, { name }) =>
      name === "Zuschauen" ? start : { count: async () => 0 },
  };
  return {
    actor: {
      page: { locator: () => tiles, evaluate: async () => nativeConsumer },
    },
    clicks: () => clicks,
    reads: () => reads,
  };
}

test("Watch action waits for the real source control instead of skipping an asynchronous publication", async () => {
  const f = watchControlFixture(2);
  await watchSource(f.actor, "live", { deadlineEpochMs: Date.now() + 1_000 });
  assert.equal(f.clicks(), 1);
  assert.equal(f.reads(), 2);
});

test("Watch action rejects a missing source within its existing deadline and never clicks a foreign fallback", async (t) => {
  // A mocked clock: the deadline passes only after the control was looked for.
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now: Date.now() });
  const f = watchControlFixture(Infinity);
  const watch = watchSource(f.actor, "live", {
    deadlineEpochMs: Date.now() + 20,
  });
  watch.catch(() => {});
  await settle();
  assert.equal(f.reads(), 1, "the control was not looked for");
  t.mock.timers.tick(20);
  await assert.rejects(
    watch,
    (error) =>
      error instanceof CheckFailure &&
      error.message === "source-watch-control-not-ready",
  );
  assert.equal(f.clicks(), 0);
});

test("autoplay rejection remains armed until a trusted retry button click", () => {
  let listener;
  const state = { rejectPlayback: true };
  const window = {
    __e2e: state,
    addEventListener: (_event, fn, capture) => {
      assert.equal(capture, true);
      listener = fn;
    },
    removeEventListener: (_event, fn, capture) => {
      assert.equal(fn, listener);
      assert.equal(capture, true);
      listener = null;
    },
  };
  runInContext(`(${armPlaybackRetry.toString()})()`, createContext({ window }));
  assert.equal(state.rejectPlayback, true);
  const event = (isTrusted, textContent) => ({
    isTrusted,
    target: { closest: () => ({ textContent }) },
  });
  listener(event(false, "Wiedergabe starten"));
  listener(event(true, "Zuschauen"));
  assert.equal(state.rejectPlayback, true);
  listener(event(true, "Wiedergabe starten"));
  assert.equal(state.rejectPlayback, false);
  assert.equal(listener, null);
});

test("the probe passes signaling through and SDP rejection still delegates to the browser", async () => {
  const sent = [],
    answers = [];
  const nativeError = Object.assign(new Error("PRIVATE native SDP body"), {
    name: "RTCError",
    errorDetail: "sdp-syntax-error",
  });
  class Peer {
    getSenders() {
      return [{ track: { kind: "video", readyState: "live" } }];
    }
    setRemoteDescription(description) {
      answers.push(description);
      return description.sdp === "valid"
        ? Promise.resolve()
        : Promise.reject(nativeError);
    }
  }
  class Socket {
    constructor(url) {
      this.url = String(url);
    }
    addEventListener() {}
    send(data) {
      sent.push(JSON.parse(data));
    }
  }
  const window = {
    RTCPeerConnection: Peer,
    WebSocket: Socket,
    location: { href: "http://127.0.0.1/" },
    HTMLMediaElement: class {
      play() {
        return Promise.resolve();
      }
    },
  };
  const context = createContext({
    window,
    URL,
    navigator: { mediaDevices: { getUserMedia: async () => {} } },
  });
  runInContext(`(${instrument.toString()})({relay:false})`, context);
  const gateway = new window.WebSocket("ws://127.0.0.1/ws");
  const media = new window.WebSocket("ws://127.0.0.1/media/ws");
  const publish = { op: "sig", t: "p", k: "s" };
  gateway.send(JSON.stringify(publish));
  media.send(JSON.stringify(publish));
  gateway.send(JSON.stringify({ ...publish, t: "u" }));
  assert.equal(sent.length, 3);
  assert.deepEqual(sent[0], publish);
  const peer = new window.RTCPeerConnection();
  window.__e2e.rejectNextVideoAnswer = true;
  await assert.rejects(
    peer.setRemoteDescription({ type: "answer", sdp: "valid" }),
    (error) => error === nativeError,
  );
  await peer.setRemoteDescription({ type: "answer", sdp: "valid" });
  assert.equal(window.__e2e.rejectedSdp, 1);
  assert.equal(answers.length, 2);
  assert.notEqual(answers[0].sdp, "valid");
  assert.equal(answers[1].sdp, "valid");
  assert.deepEqual(JSON.parse(JSON.stringify(window.__e2e.rejectedSdpErrors)), [
    {
      name: "RTCError",
      errorDetail: "sdp-syntax-error",
      isError: false,
      isDOMException: false,
    },
  ]);
  for (let attempt = 0; attempt < 5; attempt++) {
    window.__e2e.rejectNextVideoAnswer = true;
    await assert.rejects(
      peer.setRemoteDescription({ type: "answer", sdp: "valid" }),
      (error) => error === nativeError,
    );
  }
  assert.equal(window.__e2e.rejectedSdpErrors.length, 4);
  assert.ok(
    !JSON.stringify(window.__e2e.rejectedSdpErrors).includes("PRIVATE"),
  );
});

test("a page with the relay binding reaches the media server's candidates through it", async () => {
  const remote = [];
  class Peer {
    setRemoteDescription(description) {
      remote.push(description);
      return Promise.resolve();
    }
  }
  const window = {
    RTCPeerConnection: Peer,
    WebSocket: class {},
    location: { href: "http://127.0.0.1/" },
    HTMLMediaElement: class {
      play() {
        return Promise.resolve();
      }
    },
  };
  runInContext(
    `(${instrument.toString()})({relay:false})`,
    createContext({
      window,
      URL,
      navigator: { mediaDevices: { getUserMedia: async () => {} } },
    }),
  );
  const sdp = [
    "v=0",
    "a=ice-lite",
    "a=candidate:udpcandidate 1 udp 1076302079 10.1.2.3 20123 typ host",
    "a=candidate:udpcandidate 1 udp 1076302079 10.1.2.3 20456 typ host",
    "a=end-of-candidates",
    "",
  ].join("\r\n");
  const peer = new window.RTCPeerConnection();
  // Without the binding the description goes through unchanged.
  await peer.setRemoteDescription({ type: "offer", sdp });
  assert.equal(remote[0].sdp, sdp);
  const asked = [];
  window.__gelabberIceRelay = async (target) => {
    asked.push(target);
    return 40000 + asked.length;
  };
  await peer.setRemoteDescription({ type: "offer", sdp });
  assert.deepEqual(JSON.parse(JSON.stringify(asked)), [
    { address: "10.1.2.3", port: 20123 },
    { address: "10.1.2.3", port: 20456 },
  ]);
  assert.equal(remote[1].type, "offer");
  assert.equal(
    remote[1].sdp,
    sdp.replace(" 20123 ", " 40001 ").replace(" 20456 ", " 40002 "),
  );
  assert.equal(window.__e2e.relayedCandidates, 2);
  // A TCP candidate would go around the relay: refuse it.
  await assert.rejects(
    peer.setRemoteDescription({
      type: "offer",
      sdp: "a=candidate:tcp 1 tcp 1076302079 10.1.2.3 20123 typ host passive",
    }),
    /E2E_ICE_RELAY_UDP_ONLY/,
  );
  assert.equal(remote.length, 2);
});

test("room source observations require positive native RTP, deduplicate callbacks, and retain foreign-source failures", async () => {
  const tracks = ["a", "b", "foreign", "placeholder", "video"].map((id) => ({
    id,
    kind: id === "video" ? "video" : "audio",
    readyState: "live",
  }));
  const report = new Map(
    tracks.map((track, i) => [
      String(i),
      {
        type: "inbound-rtp",
        kind: track.kind,
        trackIdentifier: track.id,
        packetsReceived: track.id === "placeholder" ? 0 : 7,
      },
    ]),
  );
  const peer = {
    connectionState: "connected",
    iceConnectionState: "connected",
    getStats: async () => report,
    getTransceivers: () => [],
    getSenders: () => [],
    getReceivers: () => [],
    localDescription: null,
  };
  const incoming = tracks.map((track) => ({
    pc: peer,
    track,
    publisher: track.id === "video" ? "a" : track.id,
    sourceKind: track.kind === "video" ? "s" : "a",
  }));
  const state = {
    peers: [peer],
    incomingTracks: [...incoming, incoming[0]],
    expectedAudioPublishers: ["a", "b"],
    expectedLivePublisher: "a",
    mediaElements: new Set(),
    heldTracks: [],
    voiceRoster: [],
    sockets: [],
    captures: [],
    renderedVideos: new WeakMap(),
  };
  const context = createContext({
    window: { __e2e: state },
    document: { querySelectorAll: () => [] },
  });
  const read = () => runInContext(`(${sample.toString()})()`, context);
  const first = await read();
  assert.deepEqual([...first.roomAudio.perSource], [1, 1]);
  assert.equal(first.roomAudio.foreign, 1);
  assert.equal(first.watchVideoSources.selectedLive, 1);
  assert.equal(first.watchVideoSources.foreign, 0);
  incoming.at(-1).publisher = "foreign-video";
  const last = await read();
  assert.equal(last.watchVideoSources.selectedLive, 0);
  assert.equal(last.watchVideoSources.foreign, 1);
});

test("room audio counts the receiving connection when the send connection comes first, and every live path of a source", async () => {
  // As on a voice member's page: the send connection carries the microphone
  // and receives nothing; the member's voice comes on another connection.
  const connection = (state, entries) => ({
    connectionState: state,
    iceConnectionState: state,
    getStats: async () =>
      new Map(entries.map((entry, i) => [String(i), entry])),
    getTransceivers: () => [],
    getSenders: () => [],
    getReceivers: () => [],
    localDescription: null,
  });
  const received = (trackIdentifier) => ({
    type: "inbound-rtp",
    kind: "audio",
    trackIdentifier,
    packetsReceived: 9,
  });
  const send = connection("connected", [
    { type: "outbound-rtp", kind: "audio", packetsSent: 9 },
  ]);
  const receive = connection("connected", [received("voice")]);
  const old = connection("closed", [received("old-voice")]);
  const track = (id) => ({ id, kind: "audio", readyState: "live" });
  const incomingTracks = [
    {
      pc: old,
      track: track("old-voice"),
      publisher: "member",
      sourceKind: "a",
    },
    {
      pc: receive,
      track: track("voice"),
      publisher: "member",
      sourceKind: "a",
    },
  ];
  const state = {
    peers: [old, send, receive],
    incomingTracks,
    expectedAudioPublishers: ["member"],
    mediaElements: new Set(),
    heldTracks: [],
    voiceRoster: [],
    sockets: [],
    captures: [],
    renderedVideos: new WeakMap(),
  };
  const context = createContext({
    window: { __e2e: state },
    document: { querySelectorAll: () => [] },
  });
  const read = () => runInContext(`(${sample.toString()})()`, context);
  const one = await read();
  assert.deepEqual([...one.roomAudio.perSource], [1]);
  assert.equal(one.roomAudio.foreign, 0);
  // A second path for the same source, on a connection that is still up,
  // is not hidden: the scenario's check judges it.
  const second = connection("connected", [received("voice-again")]);
  state.peers.push(second);
  incomingTracks.push({
    pc: second,
    track: track("voice-again"),
    publisher: "member",
    sourceKind: "a",
  });
  const two = await read();
  assert.deepEqual([...two.roomAudio.perSource], [2]);
  assert.equal(two.roomAudio.foreign, 0);
});

function consumerProbeFixture() {
  const hooks = new Map();
  class Peer {
    receivers = [];
    getReceivers() {
      return this.receivers;
    }
  }
  class Socket {
    listeners = new Map();
    constructor() {}
    addEventListener(type, listener) {
      const listeners = this.listeners.get(type) ?? [];
      listeners.push(listener);
      this.listeners.set(type, listeners);
    }
    send() {}
    message(frame) {
      for (const listener of this.listeners.get("message") ?? [])
        listener({ data: JSON.stringify(frame) });
    }
  }
  const window = {
    RTCPeerConnection: Peer,
    WebSocket: Socket,
    location: { href: "http://127.0.0.1/" },
    addEventListener: (type, listener) => hooks.set(type, listener),
    HTMLMediaElement: class {
      play() {
        return Promise.resolve();
      }
    },
  };
  runInContext(
    `(${instrument.toString()})({relay:false})`,
    createContext({
      window,
      URL,
      navigator: { mediaDevices: { getUserMedia: async () => {} } },
    }),
  );
  return { window, hooks };
}

test("consumer identity binds the exact public SDK receiver and rejects a substituted track or peer", () => {
  const { window, hooks } = consumerProbeFixture();
  const peer = new window.RTCPeerConnection();
  const track = { kind: "audio", readyState: "live" };
  const receiver = { track };
  peer.receivers.push(receiver);
  const detail = {
    track,
    receiver,
    owner: "publisher",
    k: "sa",
    consumerId: "consumer",
    generation: "subscription",
    producerId: "producer",
    epoch: "source-epoch",
    rtpParameters: { encodings: [{ ssrc: 555 }] },
  };
  hooks.get("gelabber:media-consumer")({ detail });
  const recorded = window.__e2e.incomingTracks[0];
  assert.equal(recorded.pc, peer);
  assert.equal(recorded.receiver, receiver);
  assert.equal(recorded.track, track);
  assert.equal(recorded.sourceKind, "sa");
  assert.equal(recorded.rtpParameters, detail.rtpParameters);
  assert.throws(
    () =>
      hooks.get("gelabber:media-consumer")({
        detail: { ...detail, track: { ...track } },
      }),
    /BINDING_UNAVAILABLE/,
  );
  assert.throws(
    () =>
      hooks.get("gelabber:media-consumer")({
        detail: { ...detail, receiver: { track } },
      }),
    /BINDING_UNAVAILABLE/,
  );
});

function nativeVideoInventoryFixture() {
  const video = (ssrc) => ({
    type: "inbound-rtp",
    kind: "video",
    ssrc,
    packetsReceived: 17,
    framesDecoded: ssrc === 1234 ? 0 : 12,
  });
  const track = {
    id: "private-live-track",
    kind: "video",
    readyState: "live",
  };
  const receiver = {
    track,
    getStats: async () => new Map([["live", video(9001)]]),
  };
  const probator = {
    track: { id: randomUUID(), kind: "video", readyState: "live" },
    getStats: async () => new Map([["probator", video(1234)]]),
  };
  const receivers = [receiver, probator];
  const mids = new Map([
    [receiver, "0"],
    [probator, "probator"],
  ]);
  const rows = [video(9001), video(1234)];
  const peer = {
    connectionState: "connected",
    getReceivers: () => receivers,
    getTransceivers: () =>
      receivers.map((receiver) => ({ receiver, mid: mids.get(receiver) })),
    getStats: async () => new Map(rows.map((row, index) => [index, row])),
  };
  const source = {
    pc: peer,
    track,
    receiver,
    publisher: "private-publisher",
    sourceKind: "s",
    consumerId: "private-consumer",
    producerId: "private-producer",
    epoch: "private-epoch",
    generation: "private-generation",
    rtpParameters: { encodings: [{ ssrc: 9001 }] },
  };
  const state = { peers: [peer], incomingTracks: [source] };
  const context = createContext({
    window: { __e2e: state },
    setTimeout,
    clearTimeout,
  });
  return {
    state,
    peer,
    rows,
    receivers,
    mids,
    source,
    receiver,
    probator,
    video,
    read: () =>
      runInContext(
        `(${sampleVideoConsumers.toString()})({publisher:"private-publisher",deadlineEpochMs:Date.now()+1000})`,
        context,
      ),
  };
}

// Chromium named a received track after the SDP's msid up to version 159; from
// 160 on its ID is random (GEL-648).
for (const [browser, id] of [
  ["Chromium 159", "probator"],
  ["Chromium 160", randomUUID()],
])
  test(`late Watch inventory binds the actual Consumer SSRC and excludes only the native SDK probation receiver: ${browser}`, async () => {
    const f = nativeVideoInventoryFixture();
    f.probator.track.id = id;
    const inventory = await f.read();
    assert.deepEqual(JSON.parse(JSON.stringify(inventory)), {
      sources: 1,
      selectedLiveSources: 1,
      foreignSources: 0,
      sourceRtpRows: 1,
      probatorRtpRows: 1,
      unexpectedRtpRows: 0,
      invalidBindings: 0,
      identitiesBound: 1,
    });
    assert.ok(!JSON.stringify(inventory).includes("9001"));
    assert.ok(!JSON.stringify(inventory).includes("private"));
  });

test("late Watch rejects an extra stale source instead of allowing two generic video streams", async () => {
  const f = nativeVideoInventoryFixture();
  const track = {
    id: "private-stale-track",
    kind: "video",
    readyState: "live",
  };
  const receiver = {
    track,
    getStats: async () => new Map([["stale", f.video(9002)]]),
  };
  f.receivers.push(receiver);
  f.rows.push(f.video(9002));
  f.state.incomingTracks.push({
    ...f.source,
    track,
    receiver,
    rtpParameters: { encodings: [{ ssrc: 9002 }] },
  });
  const inventory = await f.read();
  assert.equal(inventory.sources, 2);
  assert.equal(inventory.selectedLiveSources, 2);
  assert.equal(inventory.sourceRtpRows, 2);
});

for (const malformed of [
  "unknown",
  "unbound-probator",
  "wrong-probator-ssrc",
  "wrong-probator-mid",
]) {
  test(`late Watch cannot exempt an unproved extra RTP stream: ${malformed}`, async () => {
    const f = nativeVideoInventoryFixture();
    if (malformed === "unknown") f.rows.push(f.video(9002));
    else if (malformed === "unbound-probator") f.receivers.pop();
    else if (malformed === "wrong-probator-mid") {
      f.mids.set(f.probator, "1");
      f.probator.track.id = "probator";
    } else {
      f.rows[1] = f.video(1235);
      f.probator.getStats = async () => new Map([["probator", f.video(1235)]]);
    }
    const inventory = await f.read();
    assert.equal(inventory.unexpectedRtpRows, 1);
    assert.equal(inventory.probatorRtpRows, malformed === "unknown" ? 1 : 0);
  });
}

for (const malformed of [
  "missing-parameters",
  "missing-source-identity",
  "receiver-substitution",
  "other-ssrc-only",
  "probator-alias",
  "missing-frames",
]) {
  test(`late Watch actual Consumer binding fails closed: ${malformed}`, async () => {
    const f = nativeVideoInventoryFixture();
    if (malformed === "missing-parameters") delete f.source.rtpParameters;
    else if (malformed === "missing-source-identity") delete f.source.epoch;
    else if (malformed === "receiver-substitution")
      f.source.receiver = { ...f.receiver };
    else if (malformed === "probator-alias")
      f.source.rtpParameters.encodings[0].ssrc = 1234;
    else if (malformed === "missing-frames")
      f.receiver.getStats = async () =>
        new Map([["live", { ...f.video(9001), framesDecoded: undefined }]]);
    else f.receiver.getStats = async () => new Map([["other", f.video(9002)]]);
    const inventory = await f.read();
    assert.equal(inventory.invalidBindings, 1);
    assert.equal(inventory.sourceRtpRows, 0);
  });
}

test("delayed Consumer announcements preserve exact frames and allow reversed delivery without holding gateway or cleanup", () => {
  const { window } = consumerProbeFixture();
  const media = new window.WebSocket("ws://127.0.0.1/media/ws");
  const gateway = new window.WebSocket("ws://127.0.0.1/ws");
  const received = [],
    other = [];
  media.addEventListener("message", (event) =>
    received.push(JSON.parse(event.data)),
  );
  gateway.addEventListener("message", (event) =>
    other.push(JSON.parse(event.data)),
  );
  const audio = {
    op: "consumer",
    consumerId: "audio",
    generation: "a",
    kind: "audio",
  };
  const video = {
    op: "consumer",
    consumerId: "video",
    generation: "v",
    kind: "video",
  };
  window.__e2e.holdTracks = true;
  media.message(audio);
  media.message(video);
  media.message({ op: "result", id: 7, data: {} });
  gateway.message(audio);
  assert.equal(received.length, 1);
  assert.equal(other.length, 1);
  assert.deepEqual(
    [...window.__e2e.heldTracks].map((item) => item.kind),
    ["audio", "video"],
  );
  const held = window.__e2e.heldTracks.splice(0).reverse();
  held.forEach((item) => item.deliver());
  assert.deepEqual(received.slice(1), [video, audio]);
  window.__e2e.holdMediaCleanup = true;
  media.message({ op: "consumerClosed", consumerId: "video", generation: "v" });
  media.message({ op: "err", e: "unauthorized" });
  gateway.message({ op: "err", e: "unauthorized" });
  assert.equal(received.length, 3);
  assert.equal(other.length, 2);
  window.__e2e.holdMediaCleanup = false;
  media.message({ op: "consumerClosed", consumerId: "video", generation: "v" });
  assert.equal(received.length, 4);
});

test("publication diagnostics correlate only actual RPC outcomes and retain no protocol bodies or native IDs", async () => {
  const { window } = consumerProbeFixture();
  const media = new window.WebSocket("ws://127.0.0.1/media/ws");
  const before = Date.now();
  media.send(
    JSON.stringify({
      op: "produce",
      id: 1,
      k: "s",
      rtp: "PRIVATE",
    }),
  );
  media.message({ op: "err", id: 1, e: "forbidden" });
  media.send(
    JSON.stringify({ op: "w", id: 2, k: "s", on: true, u: "PRIVATE" }),
  );
  media.message({ op: "result", id: 2, data: { producerId: "PRIVATE" } });
  const flow = await runInContext(
    `(${samplePublicationFlow.toString()})({kind:"s"})`,
    createContext({ window }),
  );
  assert.equal(flow.producer.present, false);
  // Each call says when it was sent and answered (GEL-460).
  const after = Date.now();
  for (const call of flow.rpc)
    assert.ok(
      before <= call.sentAt &&
        call.sentAt <= call.answeredAt &&
        call.answeredAt <= after,
      JSON.stringify(call),
    );
  assert.deepEqual(
    JSON.parse(JSON.stringify(flow.rpc)).map(
      ({ method, kind, on, status, error }) => ({
        method,
        kind,
        on,
        status,
        error,
      }),
    ),
    [
      {
        method: "produce",
        kind: "s",
        on: null,
        status: "FAIL",
        error: "forbidden",
      },
      { method: "w", kind: "s", on: true, status: "PASS", error: null },
    ],
  );
  assert.ok(!JSON.stringify(flow).includes("PRIVATE"));
  for (let id = 3; id < 200; id++)
    media.send(JSON.stringify({ op: "produce", id, k: "s", rtp: "PRIVATE" }));
  assert.equal(window.__e2e.sockets[0].mediaRpc.length, 128);
  assert.equal(window.__e2e.sockets[0].pendingMedia.size, 64);
});

function liveTile(
  name,
  { width = 0, paused = true, floating = false, caption = true } = {},
) {
  const figure = {
    querySelector: (selector) =>
      !caption
        ? null
        : selector === "figcaption"
          ? { classList: { contains: (c) => c === "voice-live-caption" } }
          : selector === ".voice-live-caption-name"
            ? { textContent: ` ${name} ` }
            : null,
  };
  return {
    readyState: width ? 4 : 0,
    videoWidth: width,
    videoHeight: (width * 9) / 16,
    paused,
    closest: (selector) =>
      selector === "figure"
        ? figure
        : selector === ".live-float" && floating
          ? {}
          : null,
  };
}

function probeState() {
  return {
    peers: [],
    mediaElements: new Set(),
    incomingTracks: [],
    heldTracks: [],
    voiceRoster: [],
    sockets: [],
    captures: [],
    renderedVideos: new WeakMap(),
  };
}

function pageWith(state, videos) {
  return createContext({
    window: { __e2e: state },
    document: {
      querySelectorAll: () => videos,
      createElement: () => ({
        getContext: () => ({
          drawImage() {},
          getImageData: () => ({ data: new Array(16).fill(0) }),
        }),
      }),
    },
  });
}

test("a named Live is measured on its own tile, not on an unwatched tile drawn before it", async () => {
  // GEL-36: after the lease outage A's Live came back next to B's; the
  // unwatched tile (paused, no picture) came first in the DOM.
  const state = probeState();
  const context = pageWith(state, [
    liveTile("E2E A"),
    liveTile("E2E B", { width: 320, paused: false }),
  ]);
  const read = () => runInContext(`(${sample.toString()})()`, context);
  const unnamed = await read();
  assert.deepEqual(
    [...unnamed.videos.map((v) => v.expectedPublisher)],
    [null, null],
  );
  // Without a publisher the first Live tile counts, as before.
  assert.equal(measuredVideo(unnamed, "live").width, 0);
  state.expectedLiveName = "E2E B";
  const named = await read();
  assert.deepEqual(
    [...named.videos.map((v) => v.expectedPublisher)],
    [false, true],
  );
  assert.equal(measuredVideo(named, "live", "E2E B").width, 320);
  // The report carries the comparison only, never the caption.
  assert.ok(!JSON.stringify(named.videos).includes("E2E"));
  state.expectedLiveName = "E2E C";
  assert.equal(measuredVideo(await read(), "live", "E2E C"), undefined);
});

test("a Live in the floating view is told apart from the stage's, with or without its caption (GEL-147)", async () => {
  // Off the call's page the watched Live plays in the floating view; a
  // scenario that checks the stage of another channel must see it there,
  // also in the narrow layout, whose docked view has no caption.
  const { videos } = await runInContext(
    `(${sample.toString()})()`,
    pageWith(probeState(), [
      liveTile("E2E A", { width: 320, paused: false }),
      liveTile("E2E A", { width: 320, paused: false, floating: true }),
      liveTile("E2E A", {
        width: 320,
        paused: false,
        floating: true,
        caption: false,
      }),
    ]),
  );
  assert.deepEqual(
    [...videos].map((v) => [v.kind, v.floating]),
    [
      ["live", false],
      ["live", true],
      ["live", true],
    ],
  );
});

test("a Live's pixels count as changing wherever in the fixture's sweep its first frame fell (GEL-500)", () => {
  // A viewer's motion pixel of the 1280×720 Live with grain, read every
  // 200 ms in a local run: the sweep reads only 73 to 213 there, so no frame
  // lies more than 80 from this first frame of 139.
  const recorded = [
    139, 172, 208, 74, 109, 144, 179, 213, 100, 136, 170, 206, 73, 108, 143,
  ];
  const at = (frames, motion, source = [220, 30, 30]) => ({
    peers: [{ connection: "connected", inbound: [{ kind: "video", frames }] }],
    videos: [
      {
        kind: "live",
        expectedPublisher: null,
        renderedFrames: frames,
        pixels: { source, motion: [motion, motion, motion] },
      },
    ],
  });
  const options = { kind: "live", color: [220, 30, 30] };
  const accepts = (series) => {
    const changed = changingFrames(at(1, series[0]), options);
    return series.slice(1).findIndex((m, i) => changed(at(2 * (i + 2), m)));
  };
  // 208 and 74 are the first two frames more than 80 apart.
  assert.equal(accepts(recorded), 2);
  // A picture that stands still does not count, however many frames.
  assert.equal(accepts(Array(15).fill(139)), -1);
  // Nor does a frame of another source: its pixels are not the sweep's.
  const changed = changingFrames(at(1, 139), options);
  assert.equal(changed(at(3, 0, [0, 0, 0])), false);
  assert.equal(changed(at(5, 172)), false);
  assert.equal(changed(at(7, 208)), false);
});
test("the open gateway socket counts the history rereads that landed, for waits on them", () => {
  const { window, hooks } = consumerProbeFixture();
  new window.WebSocket("ws://127.0.0.1/ws").readyState = 3;
  new window.WebSocket("ws://127.0.0.1/ws").readyState = 1;
  new window.WebSocket("ws://127.0.0.1/media/ws").readyState = 1;
  const landed = hooks.get("gelabber:realtime-read");
  landed({ detail: { channel: "channel" } });
  landed({ detail: { round: true } });
  const [closed, open, media] = window.__e2e.sockets;
  assert.equal(open.plane, "gateway");
  assert.equal(open.recoveryRounds, 1);
  assert.deepEqual([...open.firstReads], ["channel"]);
  for (const other of [closed, media]) {
    assert.equal(other.recoveryRounds, 0);
    assert.equal(other.firstReads.size, 0);
  }
});
test("received streams say which source they are, and consumers when they came and on which layer", async () => {
  const stats = (rows) =>
    new Map(rows.map((row, i) => [String(i), { type: "inbound-rtp", ...row }]));
  const live = { id: "live-track", kind: "video", readyState: "live" };
  const receiver = {
    track: live,
    getStats: async () =>
      stats([
        { kind: "video", ssrc: 111, packetsReceived: 4, framesDecoded: 4 },
      ]),
  };
  const peer = {
    connectionState: "connected",
    iceConnectionState: "connected",
    getStats: async () =>
      stats([
        // The SDK's padding-only probation stream: it never decodes.
        {
          kind: "video",
          ssrc: 1234,
          trackIdentifier: randomUUID(),
          packetsReceived: 123,
        },
        { kind: "video", ssrc: 111, packetsReceived: 4, framesDecoded: 4 },
        { kind: "video", ssrc: 999, packetsReceived: 15, framesDecoded: 15 },
      ]),
    getTransceivers: () => [],
    getSenders: () => [],
    getReceivers: () => [receiver],
    localDescription: null,
  };
  const state = {
    peers: [peer],
    incomingTracks: [
      {
        pc: peer,
        track: live,
        receiver,
        publisher: "a",
        sourceKind: "s",
        consumerId: "PRIVATE-consumer",
        producerId: "PRIVATE-producer",
        epoch: "e",
        generation: "g",
        rtpParameters: { encodings: [{ ssrc: 111 }] },
        arrivedAt: 1_000,
      },
    ],
    layers: new Map([
      [
        "PRIVATE-consumer",
        {
          consumerId: "PRIVATE-consumer",
          spatialLayer: 0,
          temporalLayer: 2,
          at: 1_400,
        },
      ],
    ]),
    layerHistory: [
      { consumerId: "PRIVATE-consumer", spatial: 1, temporal: 0, at: 1_300 },
      { consumerId: "PRIVATE-other", spatial: 0, temporal: 0, at: 1_350 },
      { consumerId: "PRIVATE-consumer", spatial: 0, temporal: 2, at: 1_400 },
    ],
    outgoingSources: new Map(),
    mediaElements: new Set(),
    heldTracks: [],
    voiceRoster: [],
    sockets: [],
    captures: [],
    renderedVideos: new WeakMap(),
  };
  const context = createContext({
    window: { __e2e: state },
    document: { querySelectorAll: () => [] },
  });
  const snapshot = await runInContext(`(${sample.toString()})()`, context);
  assert.deepEqual(
    Array.from(snapshot.peers[0].inbound, (row) => row.source),
    ["probator", "s", null],
  );
  const flow = await runInContext(
    `(${samplePublicationFlow.toString()})({kind:"s"})`,
    context,
  );
  assert.equal(flow.consumers[0].arrivedAt, 1_000);
  assert.deepEqual(JSON.parse(JSON.stringify(flow.consumers[0].layers)), {
    spatial: 0,
    temporal: 2,
    at: 1_400,
  });
  assert.deepEqual(JSON.parse(JSON.stringify(flow.consumers[0].layerHistory)), [
    { spatial: 1, temporal: 0, at: 1_300 },
    { spatial: 0, temporal: 2, at: 1_400 },
  ]);
  assert.ok(!JSON.stringify([snapshot, flow]).includes("PRIVATE"));
});
test("every layer report the server sends is kept, without its consumer's ID", () => {
  const { window, hooks } = consumerProbeFixture();
  const report = (consumerId, spatialLayer, temporalLayer) =>
    hooks.get("gelabber:media-layers")({
      detail: { consumerId, spatialLayer, temporalLayer },
    });
  report("PRIVATE-live", 1, 0);
  report("PRIVATE-other", 0, 2);
  report("PRIVATE-live", 1, 2);
  const history = JSON.parse(JSON.stringify(window.__e2e.layerHistory));
  assert.deepEqual(
    history.map(({ consumerId, spatial, temporal }) => [
      consumerId,
      spatial,
      temporal,
    ]),
    [
      ["PRIVATE-live", 1, 0],
      ["PRIVATE-other", 0, 2],
      ["PRIVATE-live", 1, 2],
    ],
  );
  assert.ok(history.every((entry) => typeof entry.at === "number"));
  for (let i = 0; i < 100; i++) report("PRIVATE-live", 0, 0);
  assert.equal(window.__e2e.layerHistory.length, 64);
});
test("the publisher's timeline holds each layer's frames, key frames and requests, and the estimate", async () => {
  const sender = {
    getParameters: () => ({ encodings: [{ active: true }, { active: false }] }),
    getStats: async () =>
      new Map([
        [
          "a",
          {
            type: "outbound-rtp",
            rid: "r0",
            encodingIndex: 0,
            framesEncoded: 8,
            keyFramesEncoded: 1,
            pliCount: 2,
            firCount: 0,
            frameWidth: 160,
            qualityLimitationReason: "none",
          },
        ],
        [
          "b",
          {
            type: "outbound-rtp",
            rid: "r1",
            encodingIndex: 1,
            framesEncoded: 0,
            keyFramesEncoded: 0,
            pliCount: 0,
            firCount: 0,
            qualityLimitationReason: "bandwidth",
          },
        ],
        [
          "c",
          {
            type: "candidate-pair",
            nominated: true,
            availableOutgoingBitrate: 1_163_076,
          },
        ],
      ]),
  };
  const context = createContext({
    window: { __e2e: { outgoingSources: new Map([["s", { sender }]]) } },
    setTimeout,
    clearTimeout,
  });
  // One sample: the timeline ends with its first tick.
  runInContext(
    `(${startSendTimeline.toString()})({ kind: "s", forMs: 0 })`,
    context,
  );
  await new Promise((done) => setImmediate(done));
  const samples = JSON.parse(
    JSON.stringify(runInContext(`(${sendTimeline.toString()})()`, context)),
  );
  assert.equal(samples.length, 1);
  assert.equal(samples[0].bwe, 1_163_076);
  assert.deepEqual(samples[0].layers, [
    {
      rid: "r0",
      frames: 8,
      keyframes: 1,
      sent: null,
      pli: 2,
      fir: 0,
      width: 160,
      limit: "none",
      active: true,
    },
    {
      rid: "r1",
      frames: 0,
      keyframes: 0,
      sent: null,
      pli: 0,
      fir: 0,
      width: null,
      limit: "bandwidth",
      active: false,
    },
  ]);
});

function displayFixture({ resumeSettles = true } = {}) {
  const contexts = [];
  class Track {
    readyState = "live";
    constructor(kind) {
      this.kind = kind;
    }
    stop() {
      this.readyState = "ended";
    }
  }
  class Stream {
    constructor(tracks) {
      this.tracks = tracks;
    }
    getVideoTracks() {
      return this.tracks.filter((t) => t.kind === "video");
    }
    getAudioTracks() {
      return this.tracks.filter((t) => t.kind === "audio");
    }
    addTrack(track) {
      this.tracks.push(track);
    }
  }
  class AudioContext {
    state = "suspended";
    constructor() {
      this.oscillator = {
        frequency: {},
        connect: () => {},
        start: () => {},
        stop: () => {
          this.oscillator.stopped = true;
        },
      };
      contexts.push(this);
    }
    createMediaStreamDestination() {
      return { stream: new Stream([new Track("audio")]) };
    }
    createOscillator() {
      return this.oscillator;
    }
    resume() {
      // Without user activation a browser holds this until a gesture.
      if (!resumeSettles) return new Promise(() => {});
      this.state = "running";
      return Promise.resolve();
    }
    async close() {
      this.state = "closed";
    }
  }
  const window = {
    RTCPeerConnection: class {},
    WebSocket: class {},
    AudioContext,
    location: { href: "http://127.0.0.1/" },
    HTMLMediaElement: class {
      play() {
        return Promise.resolve();
      }
    },
  };
  const navigator = { mediaDevices: { getUserMedia: async () => {} } };
  runInContext(
    `(${instrument.toString()})({relay:false})`,
    createContext({
      window,
      navigator,
      URL,
      setInterval: () => 0,
      clearInterval: () => {},
      document: {
        createElement: () => ({
          getContext: () => ({ fillRect: () => {} }),
          captureStream: () => new Stream([new Track("video")]),
        }),
      },
    }),
  );
  return { window, navigator, contexts };
}

test("the Live fixture carries sound only when the app asks for it, and stopping it ends the oscillator", async () => {
  const { window, navigator, contexts } = displayFixture();
  const silent = await navigator.mediaDevices.getDisplayMedia({
    audio: false,
    video: true,
  });
  assert.equal(silent.getAudioTracks().length, 0);
  assert.equal(contexts.length, 0);
  assert.equal(window.__e2e.captures.at(-1).audio, undefined);
  const sound = await navigator.mediaDevices.getDisplayMedia({
    audio: { echoCancellation: false },
    video: true,
  });
  const [audio] = sound.getAudioTracks();
  assert.equal(sound.getVideoTracks().length, 1);
  assert.equal(audio.readyState, "live");
  assert.equal(contexts[0].state, "running");
  assert.equal(window.__e2e.captures.at(-1).audio, audio);
  audio.stop();
  assert.equal(audio.readyState, "ended");
  assert.equal(contexts[0].oscillator.stopped, true);
  assert.equal(contexts[0].state, "closed");
});

test("the Live fixture's picker returns its sound even while the audio context waits for a gesture", async () => {
  const { window, navigator, contexts } = displayFixture({
    resumeSettles: false,
  });
  let sound;
  void navigator.mediaDevices
    .getDisplayMedia({ audio: true, video: true })
    .then((stream) => (sound = stream));
  // Every step of the stand-in settles in microtasks, all run before the
  // next macrotask: a picker that awaits resume() has not returned then.
  await new Promise((resolve) => setImmediate(resolve));
  assert.ok(sound, "the picker waits for the audio context");
  assert.equal(sound.getAudioTracks().length, 1);
  assert.equal(contexts[0].state, "suspended");
  assert.equal(window.__e2e.captures.at(-1).audio, sound.getAudioTracks()[0]);
});

test("a Live's sound counts apart from the microphones, paired to its publisher's Live video by capture epoch", async () => {
  const connection = {
    connectionState: "connected",
    iceConnectionState: "connected",
    getStats: async () => report,
    getTransceivers: () => [],
    getSenders: () => [],
    getReceivers: () => [],
    localDescription: null,
  };
  const track = (id, kind = "audio") => ({ id, kind, readyState: "live" });
  const source = (id, publisher, sourceKind, epoch) => ({
    pc: connection,
    track: track(id, sourceKind === "s" ? "video" : "audio"),
    publisher,
    sourceKind,
    epoch,
  });
  const incomingTracks = [
    source("owner-mic", "owner", "a"),
    source("member-mic", "member", "a"),
    source("owner-live", "owner", "s", "e1"),
    source("owner-sound", "owner", "sa", "e1"),
  ];
  let report;
  // Tracks whose RTP has not arrived yet.
  const withoutRtp = new Set();
  const received = () =>
    new Map(
      incomingTracks
        .filter((t) => !withoutRtp.has(t.track.id))
        .map((t, i) => [
          String(i),
          {
            type: "inbound-rtp",
            kind: t.track.kind,
            trackIdentifier: t.track.id,
            packetsReceived: 5,
          },
        ]),
    );
  const element = (attributes) => ({
    tagName: "AUDIO",
    paused: false,
    muted: false,
    volume: 1,
    srcObject: {
      getAudioTracks: () => [track(Math.random().toString())],
      getVideoTracks: () => [],
    },
    getAttribute: (name) => attributes[name] ?? null,
  });
  const state = {
    peers: [connection],
    incomingTracks,
    expectedAudioPublishers: ["owner", "member"],
    expectedLivePublisher: "owner",
    mediaElements: new Set([
      element({ "data-voice": "owner" }),
      element({ "data-source-audio": "s", "data-publisher": "owner" }),
    ]),
    heldTracks: [],
    voiceRoster: [],
    sockets: [],
    captures: [],
    renderedVideos: new WeakMap(),
  };
  const context = createContext({
    window: { __e2e: state },
    document: { querySelectorAll: () => [] },
  });
  const read = () => {
    report = received();
    return runInContext(`(${sample.toString()})()`, context);
  };
  const paired = await read();
  assert.deepEqual([...paired.roomAudio.perSource], [1, 1]);
  assert.equal(paired.roomAudio.foreign, 0);
  assert.deepEqual(
    { ...paired.roomAudio.liveSound },
    { selected: 1, paired: 1, foreign: 0 },
  );
  // Arrays made in the page's context: compared as JSON.
  assert.equal(
    JSON.stringify(paired.playback.map((p) => [p.liveSound, p.livePublisher])),
    JSON.stringify([
      [false, null],
      [true, true],
    ]),
  );
  // The sound of an earlier capture is not paired to the current Live.
  incomingTracks[3].epoch = "e0";
  const stale = await read();
  assert.equal(stale.roomAudio.liveSound.paired, 0);
  incomingTracks[3].epoch = "e1";
  // A Live video whose RTP does not arrive pairs nothing.
  withoutRtp.add("owner-live");
  const videoless = await read();
  assert.deepEqual(
    { ...videoless.roomAudio.liveSound },
    { selected: 1, paired: 0, foreign: 0 },
  );
  withoutRtp.clear();
  // Another publisher's Live sound is foreign, and its element says so.
  state.expectedLivePublisher = "member";
  const foreign = await read();
  assert.deepEqual(
    { ...foreign.roomAudio.liveSound },
    { selected: 0, paired: 0, foreign: 1 },
  );
  assert.equal(foreign.playback[1].livePublisher, false);
});
