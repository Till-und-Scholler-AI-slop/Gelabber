// One viewer's download loses packets: the media server's bandwidth estimate
// steps that viewer down a simulcast layer and back up after the loss, while
// the other viewer stays on the top layer (GEL-412, the claim of v0.8.2).
// Each viewer reaches the media server's ICE port through a UDP relay of its
// own (receive-loss-proxy.mjs), and only the lossy viewer's relay drops
// packets; signalling (TCP) and the publisher go direct.
/* global window */
import { setTimeout as pause } from "node:timers/promises";
import { deadlineProbe, nativeEvaluate } from "./native-evaluate.mjs";
import { check, click, until, CheckFailure } from "./harness.mjs";
import { begin, progress } from "./media.mjs";
import { receiveLossProxy } from "./receive-loss-proxy.mjs";
import { attemptAll } from "./teardown.mjs";

export const RECEIVE_LOSS_CASE = "receive-loss-one-viewer-steps-down";
// From the start of the loss to the lossy viewer on a lower layer (measured
// 1.0 to 2.4 s on one host).
export const STEP_DOWN_MS = 15_000;
// From the end of the loss back to the top layer: an allowance, not a
// measured time. mediasoup does not climb back by itself (GEL-489: its
// estimate stays loss-limited near 0.9 Mbit/s, below the top layer's 2.8),
// so the return rests on the SFU's layer probe (backend/media/src/sfu/
// recover.rs). Its first probe comes 3.75 to 6.25 s after the step down, the
// next ones 7.5 to 12.5 s and 15 to 25 s later, each once the consumer's
// score shows no loss: with the loss over, that schedule puts three in the
// window. It is a schedule, not a guarantee: the gate on the score and the
// backoff after a failed probe can delay them. Measured on one host: back on
// the top layer 6.8 to 10.0 s after the loss ended (five runs of the final
// build, PR #1337; a sixth failed in the fixture's first frames, before the
// loss); one host and a fixed loss pattern, no WAN claim.
export const RECOVERY_MS = 60_000;
// How long the other viewer holds the top spatial and temporal layer before
// the loss. A viewer without loss can still step down while its estimate
// ramps up: one did 3.6 s after it got there
// (docs/v0.23-receive-loss-ramp-up-measurement.md, GEL-652). Later steps came
// from mediasoup's own bandwidth probes, and the SFU takes those back
// (docs/v0.24-estimate-dip-measurement.md, GEL-668): one that still happens
// fails the row, with the server's estimates in its evidence. The lossy viewer
// does not hold it: after 5 s or more there it stepped down after up to 11 s
// of loss, once not within STEP_DOWN_MS. Retransmission brings the layer's
// whole bitrate through, and mediasoup never estimates less than what arrives
// (docs/v0.24-late-step-down-measurement.md, GEL-656).
export const SETTLED_MS = 5_000;
// The window for each viewer's ramp-up, once it decodes: an allowance, not a
// measured time. The slowest viewer got to the top layer 10.9 s after its
// first layer report, and one that steps down climbs and holds again.
const RAMP_UP_MS = 45_000;
// An interruption, which the issue rules out ("without an interruption"):
// a viewer's decoded frames stand still for longer than this. The fixture
// sends 10 frames a second (probe.mjs).
export const STALL_MS = 1_500;
// Each poll's budget of its own, so that the last poll of a window is not
// cut off at the window's edge (pollWindow).
export const PROBE_MS = 5_000;
const POLL_MS = 200;
// The publisher's screen: large enough for three VP8 layers (320, 640 and
// 1280 pixels wide); libwebrtc sends two below 960x540.
const SCREEN = [1280, 720];

/** What the publisher sends of its Live, per simulcast layer. */
function publisherLayers() {
  const source = window.__e2e.outgoingSources?.get("s");
  if (!source?.sender) return null;
  return source.sender.getStats().then((report) => ({
    at: Date.now(),
    encodings: source.sender.getParameters().encodings.map((e) => ({
      rid: e.rid ?? null,
      active: e.active !== false,
      scale: e.scaleResolutionDownBy ?? null,
    })),
    layers: [...report.values()]
      .filter((r) => r.type === "outbound-rtp" && r.kind === "video")
      .map((r) => ({
        rid: r.rid ?? null,
        width: r.frameWidth ?? null,
        frames: r.framesEncoded ?? 0,
        bytes: r.bytesSent ?? null,
        codec: report.get(r.codecId)?.mimeType ?? null,
      })),
  }));
}

/** Kilobits per second each layer carried between two publisher reads. */
export function layerKbps(from, to) {
  return Object.fromEntries(
    to.layers.map((layer) => {
      const start = from.layers.find((l) => l.rid === layer.rid);
      return [
        layer.rid,
        start && Number.isFinite(start.bytes) && Number.isFinite(layer.bytes)
          ? Math.round(((layer.bytes - start.bytes) * 8) / (to.at - from.at))
          : null,
      ];
    }),
  );
}

/** The Live this viewer receives: the layer the server says it forwards and
 * what the browser decodes. */
async function viewerLayer() {
  const state = window.__e2e;
  const source = [...state.incomingTracks]
    .reverse()
    .find(
      (s) =>
        s.sourceKind === "s" &&
        s.track.readyState === "live" &&
        s.pc.connectionState !== "closed" &&
        s.receiver.track === s.track,
    );
  if (!source) return { present: false, at: Date.now() };
  const ssrcs = new Set(source.rtpParameters?.encodings?.map((e) => e.ssrc));
  const report = await source.receiver.getStats();
  const rows = [...report.values()].filter(
    (r) => r.type === "inbound-rtp" && r.kind === "video" && ssrcs.has(r.ssrc),
  );
  const layers = state.layers?.get(source.consumerId);
  const forwarded = layers?.generation === source.generation ? layers : null;
  const row = rows.length === 1 ? rows[0] : null;
  // mediasoup probes for a higher estimate with padding on SSRC 1234, which
  // mediasoup-client receives on its "probator" MID.
  const probation = [...(await source.pc.getStats()).values()].find(
    (r) => r.type === "inbound-rtp" && r.ssrc === 1234,
  );
  return {
    present: true,
    at: Date.now(),
    spatial: forwarded?.spatialLayer ?? null,
    temporal: forwarded?.temporalLayer ?? null,
    width: row?.frameWidth ?? null,
    frames: row?.framesDecoded ?? null,
    packets: row?.packetsReceived ?? null,
    lost: row?.packetsLost ?? null,
    bytes: row?.bytesReceived ?? null,
    probationBytes: probation?.bytesReceived ?? 0,
    codec: row ? (report.get(row.codecId)?.mimeType ?? null) : null,
    consumerId: source.consumerId,
    payloadTypes: (source.rtpParameters?.codecs ?? []).map(
      (c) => c.payloadType,
    ),
    // What the server may estimate from: its feedback and header extensions.
    feedback: (source.rtpParameters?.codecs?.[0]?.rtcpFeedback ?? []).map((f) =>
      [f.type, f.parameter ?? ""].join(" ").trim(),
    ),
    extensions: (source.rtpParameters?.headerExtensions ?? []).map((e) =>
      e.uri.replace(/^.*[/:]/, ""),
    ),
    connection: source.pc.connectionState,
    relayedCandidates: state.relayedCandidates ?? 0,
    // The server's reports for this consumer, oldest first (probe.mjs).
    layerHistory: (state.layerHistory ?? [])
      .filter((r) => r.consumerId === source.consumerId)
      .map((r) => [r.spatial, r.temporal, r.at]),
  };
}

const read = (actor) => nativeEvaluate(actor, viewerLayer);

const onTopLayer = (s, top) =>
  s.present && s.spatial === top.spatial && s.width === top.width;

/** On the top spatial and temporal layer, and no other layer report for
 * `heldMs`. */
export const rampedUp = (s, top, heldMs = 0) =>
  onTopLayer(s, top) &&
  s.temporal === top.temporal &&
  s.at - s.layerHistory.at(-1)[2] >= heldMs;

/** Milliseconds from a viewer's first layer report to its first on the top
 * spatial and temporal layer, null without one. */
export function rampUpMs(history, top) {
  const arrived = history.find(
    ([spatial, temporal]) =>
      spatial === top.spatial && temporal === top.temporal,
  );
  return arrived ? arrived[2] - history[0][2] : null;
}

/** What the media server's log says about one viewer (backend/media/src/sfu/
 * estimate.rs), from `from` on and in milliseconds since `zero`: its
 * transport's download estimate and the bitrate its streams ask for (kbit/s),
 * its consumer's score and its layers. Null without a line about it. */
export function viewerRecord(log, consumerId, zero, from) {
  const lines = log.split("\n").flatMap((line) => {
    if (!line.includes('"viewer ')) return [];
    const { message, timestamp, ...fields } = JSON.parse(line);
    return [{ message, at: Date.parse(timestamp), ...fields }];
  });
  const transport = lines.find((l) => l.consumer === consumerId)?.transport;
  if (!transport) return null;
  const rows = (message, mine, columns) =>
    lines
      .filter((l) => l.message === message && l.at >= from && mine(l))
      .map((l) => [l.at - zero, ...columns(l)]);
  const own = (l) => l.consumer === consumerId;
  return {
    estimates: rows(
      "viewer estimate",
      (l) => l.transport === transport,
      (l) => [l.estimate, l.desired].map((bps) => Math.round(bps / 1_000)),
    ),
    scores: rows("viewer score", own, (l) => [l.score]),
    layers: rows("viewer layer", own, (l) => [
      l.spatial ?? null,
      l.temporal ?? null,
    ]),
  };
}

/** Follows one viewer across a phase, sample by sample: `holds` must hold
 * of every sample, else it fails with `code`, and its decoded frames must
 * never stand still for longer than STALL_MS, else `stallCode`. */
function decodingWatch(phase, { holds, code, stallCode, metrics = {} }) {
  let last = null,
    advancedAt = null,
    stallMs = 0,
    samples = 0;
  return {
    observe(s) {
      samples++;
      check(holds(s), code, {
        controlConfirmed: true,
        phase,
        sample: s,
        ...metrics,
      });
      if (last && s.frames > last.frames) advancedAt = s.at;
      advancedAt ??= s.at;
      stallMs = Math.max(stallMs, s.at - advancedAt);
      check(stallMs <= STALL_MS, stallCode, {
        controlConfirmed: true,
        phase,
        stallMs,
        sample: s,
      });
      last = s;
    },
    summary: () => ({ samples, maxStallMs: stallMs, last }),
  };
}

/** The unaffected viewer: it stays on the top layer and keeps decoding. */
export const steadyWatch = (top, phase) =>
  decodingWatch(phase, {
    holds: (s) => onTopLayer(s, top),
    code: "other-viewer-left-top-layer",
    stallCode: "other-viewer-interrupted",
    metrics: { top },
  });

/** The lossy viewer after the loss: it keeps its Live, connected, and keeps
 * decoding on whatever layer. Staying below the top layer for the whole
 * window fails the row on its own (`lossy-viewer-did-not-recover`, GEL-489);
 * this watch fails it any other way. */
export const lossyWatch = (phase) =>
  decodingWatch(phase, {
    holds: (s) =>
      s.present &&
      s.connection === "connected" &&
      s.spatial !== null &&
      s.width !== null,
    code: "lossy-viewer-lost-live-after-loss",
    stallCode: "lossy-viewer-stopped-after-loss",
  });

/** Polls every POLL_MS until `accept` takes a sample or `windowMs` ends, and
 * returns `{ accepted, last }`, `accepted` null when the window ended first.
 * Unlike until(), each poll gets a budget of its own (`probeMs`), not the
 * rest of the window: a poll that starts just before the window ends still
 * finishes, so the row ends with its caller's verdict, not as a broken native
 * interface. No poll starts after the window. */
export async function pollWindow(windowMs, probe, accept, probeMs = PROBE_MS) {
  const end = Date.now() + windowMs;
  let last = null;
  while (Date.now() < end) {
    const next = Date.now() + POLL_MS;
    last = await deadlineProbe(probe, Date.now() + probeMs);
    if (accept(last)) return { accepted: last, last };
    const wakeAt = Math.min(next, end);
    while (Date.now() < wakeAt) await pause(wakeAt - Date.now());
  }
  return { accepted: null, last };
}

/** Needs a media server on this host: the relay forwards to nothing else. */
export async function receiveLossScenario(h, f, options) {
  await h.run(RECEIVE_LOSS_CASE, ["01"], async () => {
    const viewers = [];
    let result, failure;
    try {
      result = await measure(h, f, options, viewers);
    } catch (error) {
      failure = error;
    }
    const failed = await attemptAll(
      viewers.flatMap(({ actor, relays }) => [
        [`${actor.label}-close`, () => actor.context.close()],
        ...[...relays.values()].map((relay, index) => [
          `${actor.label}-relay-${index}-close`,
          async () => (await relay).close(),
        ]),
      ]),
    );
    // A failed row keeps its own reason; a failed close fails a passed one.
    if (failure) throw failure;
    check(failed.length === 0, "receive-loss-teardown-failed", { failed });
    return result;
  });
}

/** A new viewer whose every server candidate goes through a relay of its
 * own, one per server address and port. */
async function relayedViewer(h, f, label, viewers) {
  const actor = await h.actor(label);
  const relays = new Map();
  viewers.push({ actor, relays });
  await actor.context.exposeBinding(
    "__gelabberIceRelay",
    async (_source, { address, port }) => {
      const key = `${address}:${port}`;
      if (!relays.has(key))
        relays.set(key, receiveLossProxy({ address, port }));
      return (await relays.get(key)).port;
    },
  );
  await f.join(actor);
  return { actor, relays };
}

async function measure(h, f, options, viewers) {
  // Both viewers reach the server through a relay: only the loss tells
  // them apart.
  const lossy = await relayedViewer(h, f, "LossyWatch", viewers);
  const steady = await relayedViewer(h, f, "SteadyWatch", viewers);
  await begin(f, { displaySize: SCREEN, watch: false });
  const sized = { ...options, widths: [320, 640, 1280] };
  async function startWatching(viewer) {
    await click(viewer.actor, "Zuschauen");
    await progress(viewer.actor, sized);
  }
  await startWatching(steady);
  const publisher = await nativeEvaluate(f.owner, publisherLayers);
  check(
    publisher?.encodings.length === 3 &&
      publisher.encodings.every((e) => e.active),
    "fixture-publisher-not-sending-three-layers",
    { publisher },
  );
  // The full-size layer; the publisher turns it on once its upload allows.
  const top = { spatial: 2, temporal: 2, width: SCREEN[0] };
  const ready = (probe, accept, code) =>
    until(probe, accept, code, RAMP_UP_MS).catch(async (error) => {
      if (error instanceof CheckFailure)
        error.metrics = {
          ...error.metrics,
          top,
          publisher: await nativeEvaluate(f.owner, publisherLayers),
        };
      throw error;
    });
  const settled = (s) => rampedUp(s, top, SETTLED_MS);
  // mediasoup starts each viewer on the top layer (attach.rs).
  await ready(
    () => read(steady.actor),
    settled,
    "fixture-other-viewer-not-settled-on-top-layer",
  );
  await startWatching(lossy);
  const before = await ready(
    async () => ({
      lossy: await read(lossy.actor),
      other: await read(steady.actor),
    }),
    (both) => rampedUp(both.lossy, top) && settled(both.other),
    "fixture-viewers-not-on-top-layer",
  );
  check(
    before.lossy.relayedCandidates > 0 &&
      before.other.relayedCandidates > 0 &&
      lossy.relays.size > 0 &&
      steady.relays.size > 0,
    "fixture-viewers-not-relayed",
    {
      candidates: [before.lossy, before.other].map((s) => s.relayedCandidates),
      relays: [lossy.relays.size, steady.relays.size],
    },
  );
  const proxies = await Promise.all(lossy.relays.values());
  const steadyProxies = await Promise.all(steady.relays.values());
  const sum = (list) =>
    list
      .map((p) => p.snapshot())
      .reduce((total, c) => {
        for (const [key, value] of Object.entries(c))
          total[key] = (total[key] ?? 0) + value;
        return total;
      }, {});
  const counted = () => sum(proxies);
  // Both viewers and the publisher's layers at every poll, from the start
  // of the loss: [ms, spatial, width, frames, lost, bytes, probation bytes]
  // per viewer, frames encoded per layer.
  const timeline = [];
  const sentAtLoss = await nativeEvaluate(f.owner, publisherLayers);
  for (const proxy of steadyProxies)
    proxy.setVideoPayloadTypes(before.other.payloadTypes);
  for (const proxy of proxies) {
    proxy.setVideoPayloadTypes(before.lossy.payloadTypes);
    proxy.setLoss(true);
  }
  const lossAt = Date.now();
  // The three reads side by side: a poll then takes as long as its slowest.
  async function poll(watch, lossyAfter = null) {
    const [l, o, p] = await Promise.all([
      read(lossy.actor),
      read(steady.actor),
      nativeEvaluate(f.owner, publisherLayers),
    ]);
    const row = (s) => [
      s.at - lossAt,
      s.spatial,
      s.width,
      s.frames,
      s.lost,
      s.bytes,
      s.probationBytes,
    ];
    timeline.push({
      lossy: row(l),
      other: row(o),
      sent: Object.fromEntries(p.layers.map((x) => [x.rid, x.frames])),
    });
    if (timeline.length > 1200) timeline.shift();
    watch.observe(o);
    lossyAfter?.observe(l);
    return l;
  }
  // Why the server moved a viewer (GEL-668). Null on a media server this run
  // did not start, whose log it cannot read.
  const serverRecord = async () => {
    const log = await h.faultRuntime?.media?.readLog();
    if (!log) return null;
    const record = (s) =>
      viewerRecord(log, s.consumerId, lossAt, lossAt - SETTLED_MS);
    return { lossy: record(before.lossy), other: record(before.other) };
  };
  const evidence = async (error, extra) => {
    if (error instanceof CheckFailure)
      error.metrics = {
        ...error.metrics,
        controlConfirmed: true,
        before,
        ...extra,
        relay: counted(),
        steadyRelay: sum(steadyProxies),
        sentKbps: layerKbps(
          sentAtLoss,
          await nativeEvaluate(f.owner, publisherLayers),
        ),
        timeline,
        serverRecord: await serverRecord(),
      };
    throw error;
  };
  const other = steadyWatch(top, "loss");
  const down = await pollWindow(
    STEP_DOWN_MS,
    () => poll(other),
    (s) =>
      s.present &&
      s.spatial !== null &&
      s.spatial < top.spatial &&
      s.width !== null &&
      s.width < top.width &&
      s.frames > before.lossy.frames,
  ).catch((error) => evidence(error, { other: other.summary() }));
  if (!down.accepted)
    await evidence(
      new CheckFailure("lossy-viewer-did-not-step-down", { last: down.last }),
      { other: other.summary() },
    );
  const stepped = down.accepted;
  const steppedMs = stepped.at - lossAt;
  const loss = counted();
  const sentKbps = layerKbps(
    sentAtLoss,
    await nativeEvaluate(f.owner, publisherLayers),
  );
  // The loss reached the lossy browser and was not the relay's alone.
  check(
    loss.dropped > 20 && stepped.lost > before.lossy.lost,
    "fixture-receive-loss-not-observed",
    { loss, before: before.lossy, stepped },
  );
  for (const proxy of proxies) proxy.setLoss(false);
  const lossEndedAt = Date.now();
  const otherAfter = steadyWatch(top, "recovery");
  const lossyAfter = lossyWatch("recovery");
  const recoveryEvidence = () => ({
    stepped,
    steppedMs,
    lossEndedMs: lossEndedAt - lossAt,
    other: otherAfter.summary(),
    lossy: lossyAfter.summary(),
  });
  const back = await pollWindow(
    RECOVERY_MS,
    () => poll(otherAfter, lossyAfter),
    (s) => onTopLayer(s, top) && s.frames > stepped.frames,
  ).catch((error) => evidence(error, recoveryEvidence()));
  // Reached only by a lossy viewer that kept decoding below the top layer
  // for the whole window (GEL-489).
  if (!back.accepted)
    await evidence(
      new CheckFailure("lossy-viewer-did-not-recover", { last: back.last }),
      recoveryEvidence(),
    );
  const recovered = back.accepted;
  return {
    publisher,
    codec: before.lossy.codec,
    top,
    before,
    // The other viewer's includes the publisher's own ramp-up when
    // `publisher` shows that its upper layers had not started yet.
    rampUpMs: {
      lossy: rampUpMs(before.lossy.layerHistory, top),
      other: rampUpMs(before.other.layerHistory, top),
    },
    stepped,
    steppedMs,
    recovered,
    recoveredMs: recovered.at - lossEndedAt,
    other: { loss: other.summary(), recovery: otherAfter.summary() },
    lossy: { recovery: lossyAfter.summary() },
    relay: { ...counted(), droppedDuringLoss: loss.dropped },
    steadyRelay: sum(steadyProxies),
    // What each layer carried from the start of the loss to the step down.
    sentKbps,
    timeline,
    serverRecord: await serverRecord(),
    limitation:
      "one host, a UDP relay that drops every third video RTP packet to one viewer; no WAN or load claim",
  };
}
