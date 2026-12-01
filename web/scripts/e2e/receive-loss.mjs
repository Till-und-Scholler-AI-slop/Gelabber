// One viewer's download loses packets: the media server's bandwidth estimate
// steps that viewer down a simulcast layer and back up after the loss, while
// the other viewer stays on the top layer (GEL-412, the claim of v0.8.2).
// Each viewer reaches the media server's ICE port through a UDP relay of its
// own (receive-loss-proxy.mjs), and only the lossy viewer's relay drops
// packets; signalling (TCP) and the publisher go direct.
/* global window */
import { nativeEvaluate } from "./native-evaluate.mjs";
import { check, click, until, CheckFailure } from "./harness.mjs";
import { begin, progress } from "./media.mjs";
import { receiveLossProxy } from "./receive-loss-proxy.mjs";
import { attemptAll } from "./teardown.mjs";

export const RECEIVE_LOSS_CASE = "receive-loss-one-viewer-steps-down";
// From the start of the loss to the lossy viewer on a lower layer (measured
// 1.0 to 2.4 s on one host), and from its end back to the top layer:
// GoogCC's 8 % a second climbs from layer 1 (about 0.5 Mbit/s) to the top
// layer (about 2.8 Mbit/s) in about 25 s even without probing.
export const STEP_DOWN_MS = 15_000;
export const RECOVERY_MS = 60_000;
// The other viewer's decoded frames never stand still for longer: the
// fixture sends 10 frames a second (probe.mjs).
export const STALL_MS = 1_500;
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
  const row = rows.length === 1 ? rows[0] : null;
  // mediasoup probes for a higher estimate with padding on SSRC 1234, which
  // mediasoup-client receives on its "probator" track.
  const probation = [...(await source.pc.getStats()).values()].find(
    (r) => r.type === "inbound-rtp" && r.ssrc === 1234,
  );
  return {
    present: true,
    at: Date.now(),
    spatial:
      layers?.generation === source.generation
        ? (layers.spatialLayer ?? null)
        : null,
    width: row?.frameWidth ?? null,
    frames: row?.framesDecoded ?? null,
    packets: row?.packetsReceived ?? null,
    lost: row?.packetsLost ?? null,
    bytes: row?.bytesReceived ?? null,
    probationBytes: probation?.bytesReceived ?? 0,
    codec: row ? (report.get(row.codecId)?.mimeType ?? null) : null,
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

/** Follows the unaffected viewer across a phase: it must stay on the top
 * layer and keep decoding, sample by sample. */
function steadyWatch(top, phase) {
  let last = null,
    advancedAt = null,
    stallMs = 0,
    samples = 0;
  return {
    observe(s) {
      samples++;
      check(
        s.present && s.spatial === top.spatial && s.width === top.width,
        "other-viewer-left-top-layer",
        { controlConfirmed: true, phase, sample: s, top },
      );
      if (last && s.frames > last.frames) advancedAt = s.at;
      advancedAt ??= s.at;
      stallMs = Math.max(stallMs, s.at - advancedAt);
      check(stallMs <= STALL_MS, "other-viewer-interrupted", {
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
  for (const viewer of [lossy, steady]) {
    await click(viewer.actor, "Zuschauen");
    await progress(viewer.actor, sized);
  }
  const publisher = await nativeEvaluate(f.owner, publisherLayers);
  check(
    publisher?.encodings.length === 3 &&
      publisher.encodings.every((e) => e.active),
    "fixture-publisher-not-sending-three-layers",
    { publisher },
  );
  // The full-size layer; the publisher turns it on once its upload allows.
  const top = { spatial: 2, width: SCREEN[0] };
  const onTop = (s) =>
    s.present && s.spatial === top.spatial && s.width === top.width;
  // mediasoup starts each viewer on the top layer (attach.rs).
  const before = await until(
    async () => ({
      lossy: await read(lossy.actor),
      other: await read(steady.actor),
    }),
    (both) => onTop(both.lossy) && onTop(both.other),
    "fixture-viewers-not-on-top-layer",
    15_000,
  ).catch(async (error) => {
    if (error instanceof CheckFailure)
      error.metrics = {
        ...error.metrics,
        top,
        publisher: await nativeEvaluate(f.owner, publisherLayers),
      };
    throw error;
  });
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
  async function poll(watch) {
    const l = await read(lossy.actor);
    const o = await read(steady.actor);
    const p = await nativeEvaluate(f.owner, publisherLayers);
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
    return l;
  }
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
      };
    throw error;
  };
  const other = steadyWatch(top, "loss");
  const stepped = await until(
    () => poll(other),
    (s) =>
      s.present &&
      s.spatial !== null &&
      s.spatial < top.spatial &&
      s.width !== null &&
      s.width < top.width &&
      s.frames > before.lossy.frames,
    "lossy-viewer-did-not-step-down",
    STEP_DOWN_MS,
  ).catch((error) => evidence(error, { other: other.summary() }));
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
  const recovered = await until(
    () => poll(otherAfter),
    (s) => onTop(s) && s.frames > stepped.frames,
    "lossy-viewer-did-not-recover",
    RECOVERY_MS,
  ).catch((error) =>
    evidence(error, {
      stepped,
      steppedMs,
      lossEndedMs: lossEndedAt - lossAt,
      other: otherAfter.summary(),
    }),
  );
  return {
    publisher,
    codec: before.lossy.codec,
    top,
    before,
    stepped,
    steppedMs,
    recovered,
    recoveredMs: recovered.at - lossEndedAt,
    other: { loss: other.summary(), recovery: otherAfter.summary() },
    relay: { ...counted(), droppedDuringLoss: loss.dropped },
    steadyRelay: sum(steadyProxies),
    // What each layer carried from the start of the loss to the step down.
    sentKbps,
    timeline,
    limitation:
      "one host, a UDP relay that drops every third video RTP packet to one viewer; no WAN or load claim",
  };
}
