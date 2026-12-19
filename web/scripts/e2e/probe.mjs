/* global window, navigator, document, URL, DOMException, setInterval, clearInterval, setTimeout, clearTimeout */
// Observe native peers/sockets. Never retain tickets, cookies, SDP, ICE addresses,
// message bodies, captions, track IDs or DOM text in durable evidence.
export function instrument({ relay }) {
  const state = (window.__e2e = {
    peers: [],
    sockets: [],
    captures: [],
    micCalls: 0,
    displayCalls: 0,
    cameraCalls: 0,
    playRejected: 0,
    // Audio play() calls on a stream that resolved: what a retry starts.
    audioPlayStarted: 0,
    mediaElements: new Set(),
    heldTracks: [],
    incomingTracks: [],
    outgoingSources: new Map(),
    rejectedSdp: 0,
    rejectedSdpErrors: [],
    renderedVideos: new WeakMap(),
    voiceRoster: [],
    voiceRosterSnapshots: 0,
    // Rosters that showed nobody in `expectedVoiceChannel`: a frame, so a
    // scenario sees an empty room however briefly it lasted (GEL-421).
    voiceRosterEmptied: 0,
    cancelNextCapture: false,
  });
  // A page given the binding `__gelabberIceRelay` reaches the media server
  // through a UDP relay of the runner's (receive-loss.mjs, GEL-412): each of
  // the server's candidates, which mediasoup gives as UDP host candidates in
  // the remote SDP, is replaced by the relay's port on the same address.
  async function relayCandidates(sdp) {
    const lines = [];
    for (const line of sdp.split("\r\n")) {
      if (!line.startsWith("a=candidate:")) {
        lines.push(line);
        continue;
      }
      const parts = line.split(" ");
      if (parts.length < 8 || parts[2].toLowerCase() !== "udp")
        throw new Error("E2E_ICE_RELAY_UDP_ONLY");
      parts[5] = String(
        await window.__gelabberIceRelay({
          address: parts[4],
          port: Number(parts[5]),
        }),
      );
      state.relayedCandidates = (state.relayedCandidates ?? 0) + 1;
      lines.push(parts.join(" "));
    }
    return lines.join("\r\n");
  }
  const Peer = window.RTCPeerConnection;
  window.RTCPeerConnection = class extends Peer {
    constructor(config) {
      super(relay ? { ...config, iceTransportPolicy: "relay" } : config);
      state.peers.push(this);
    }
    setRemoteDescription(description) {
      if (
        typeof window.__gelabberIceRelay === "function" &&
        typeof description?.sdp === "string"
      )
        return relayCandidates(description.sdp).then((sdp) =>
          this.#setRemote({ type: description.type, sdp }),
        );
      return this.#setRemote(description);
    }
    #setRemote(description) {
      if (
        state.rejectNextVideoAnswer &&
        description?.type === "answer" &&
        this.getSenders().some(
          (s) => s.track?.kind === "video" && s.track.readyState === "live",
        )
      ) {
        state.rejectNextVideoAnswer = false;
        state.rejectedSdp++;
        // Let the real browser reject malformed SDP; never fake negotiated stats.
        return super
          .setRemoteDescription({
            type: "answer",
            sdp: "invalid native SDP rejection control",
          })
          .catch((error) => {
            state.rejectedSdpErrors.push({
              name:
                typeof error.name === "string" ? error.name.slice(0, 64) : null,
              errorDetail:
                typeof error.errorDetail === "string"
                  ? error.errorDetail.slice(0, 64)
                  : null,
              isError: error instanceof Error,
              isDOMException:
                typeof DOMException !== "undefined" &&
                error instanceof DOMException,
            });
            if (state.rejectedSdpErrors.length > 4)
              state.rejectedSdpErrors.shift();
            throw error;
          });
      }
      return super.setRemoteDescription(description);
    }
  };
  // Source identity comes from the authenticated Consumer, not browser MSID.
  window.addEventListener?.("gelabber:media-consumer", ({ detail }) => {
    const {
      receiver,
      track,
      owner,
      k,
      consumerId,
      generation,
      producerId,
      epoch,
      rtpParameters,
    } = detail;
    const pc = state.peers.find((peer) =>
      peer.getReceivers().includes(receiver),
    );
    if (!pc || receiver.track !== track)
      throw new Error("E2E_CONSUMER_BINDING_UNAVAILABLE");
    state.incomingTracks.push({
      pc,
      track,
      receiver,
      publisher: owner,
      sourceKind: k,
      consumerId,
      generation,
      producerId,
      epoch,
      rtpParameters,
      // When each step of a slow start happened (GEL-460).
      arrivedAt: Date.now(),
    });
  });
  window.addEventListener?.("gelabber:media-layers", ({ detail }) => {
    state.layers ??= new Map();
    state.layers.set(detail.consumerId, { ...detail, at: Date.now() });
    // Every report, not only the last, without IDs (GEL-460).
    state.layerHistory ??= [];
    state.layerHistory.push({
      consumerId: detail.consumerId,
      spatial: detail.spatialLayer ?? null,
      temporal: detail.temporalLayer ?? null,
      at: Date.now(),
    });
    if (state.layerHistory.length > 64) state.layerHistory.shift();
  });
  window.addEventListener?.("gelabber:media-producer", ({ detail }) => {
    const pc = state.peers.find((peer) =>
      peer.getSenders().includes(detail.sender),
    );
    state.outgoingSources.set(detail.k, { ...detail, pc });
  });
  // A read the gateway started has landed (announceRead, useRealtime.ts):
  // counted on the socket it belongs to, the one open now.
  window.addEventListener?.("gelabber:realtime-read", ({ detail }) => {
    const socket = state.sockets.findLast(
      (item) => item.plane === "gateway" && item.ws.readyState === 1,
    );
    if (!socket) return;
    if (detail?.round === true) socket.recoveryRounds++;
    if (typeof detail?.channel === "string")
      socket.firstReads.add(detail.channel);
  });
  const Socket = window.WebSocket;
  state.NativeSocket = Socket;
  window.WebSocket = class extends Socket {
    constructor(url, protocols) {
      super(url, protocols);
      const path = new URL(url, window.location.href).pathname;
      const item = {
        ws: this,
        // Vite HMR and any other socket must never be a media fault target.
        plane:
          path === "/ws" ? "gateway" : path === "/media/ws" ? "media" : "other",
        offers: 0,
        maxSdp: 0,
        receivedEvents: 0,
        gaps: 0,
        resyncs: 0,
        dmDiscoveries: 0,
        topics: new Map(),
        liveOn: 0,
        liveOff: 0,
        pendingMedia: new Map(),
        mediaRpc: [],
        // Recovery rounds that landed, and channels whose first-subscribe
        // read landed, on this socket.
        recoveryRounds: 0,
        firstReads: new Set(),
      };
      state.sockets.push(item);
      super.addEventListener("message", (event) => {
        try {
          const frame = JSON.parse(event.data);
          if (item.plane === "media" && ["result", "err"].includes(frame.op)) {
            const request = item.pendingMedia.get(frame.id);
            if (request) {
              request.status = frame.op === "result" ? "PASS" : "FAIL";
              request.answeredAt = Date.now();
              request.error =
                frame.op === "err" && typeof frame.e === "string"
                  ? /^[a-z_]{1,64}$/.test(frame.e)
                    ? frame.e
                    : "unclassified"
                  : null;
              item.pendingMedia.delete(frame.id);
            }
          }
          if (
            frame.op === "sig" &&
            frame.t === "r" &&
            Array.isArray(frame.snap)
          ) {
            state.voiceRoster = frame.snap;
            state.voiceRosterSnapshots++;
            if (
              !frame.snap.some(
                (entry) => entry.c === state.expectedVoiceChannel,
              )
            )
              state.voiceRosterEmptied++;
          }
          if (frame.op === "gap") item.gaps++;
          if (frame.op === "resync") item.resyncs++;
          if (frame.op === "dm") item.dmDiscoveries++;
          if (frame.op === "e") {
            item.receivedEvents++;
          }
          if (["ok", "e", "gap"].includes(frame.op)) {
            if (typeof frame.c === "string" && Number.isSafeInteger(frame.n)) {
              const previous = item.topics.get(frame.c);
              item.topics.set(frame.c, {
                n: frame.n,
                ep: frame.ep,
                epochChanges:
                  (previous?.epochChanges ?? 0) +
                  (previous && previous.ep !== frame.ep ? 1 : 0),
              });
            }
          }
        } catch {
          /* Non-JSON is not evidence. */
        }
      });
      // Delay authoritative Consumer announcements to exercise out-of-order
      // arrival. Suppress local cleanup only for independently held receivers.
      this.addEventListener = (type, listener, options) => {
        if (type !== "message" || typeof listener !== "function")
          return super.addEventListener(type, listener, options);
        return super.addEventListener(
          type,
          (event) => {
            let frame;
            try {
              frame = JSON.parse(event.data);
            } catch {
              /* delegate below */
            }
            if (
              item.plane === "media" &&
              state.holdMediaCleanup &&
              [
                "consumerClosed",
                "consumerState",
                "producerClosed",
                "err",
              ].includes(frame?.op)
            )
              return;
            if (
              item.plane === "media" &&
              state.holdTracks &&
              frame?.op === "consumer"
            ) {
              state.heldTracks.push({
                event,
                kind: frame.kind,
                deliver: () => listener.call(this, event),
              });
              return;
            }
            listener.call(this, event);
          },
          options,
        );
      };
      const send = this.send.bind(this);
      this.send = (data) => {
        try {
          const frame = JSON.parse(data);
          if (item.plane === "media" && Number.isSafeInteger(frame.id)) {
            const consumer = state.incomingTracks.find(
              (source) =>
                source.consumerId === frame.consumerId &&
                source.generation === frame.generation,
            );
            const request = {
              method: frame.op,
              kind: frame.k ?? consumer?.sourceKind ?? null,
              on: typeof frame.on === "boolean" ? frame.on : null,
              status: "pending",
              error: null,
              sentAt: Date.now(),
              answeredAt: null,
            };
            item.pendingMedia.set(frame.id, request);
            if (item.pendingMedia.size > 64)
              item.pendingMedia.delete(item.pendingMedia.keys().next().value);
            item.mediaRpc.push(request);
            if (item.mediaRpc.length > 128) item.mediaRpc.shift();
          }
          if (typeof frame.sdp === "string") {
            item.offers++;
            item.maxSdp = Math.max(item.maxSdp, frame.sdp.length);
          }
          if (frame.op === "sig" && frame.k === "s") {
            if (frame.t === "p") item.liveOn++;
            else if (frame.t === "u") item.liveOff++;
          }
        } catch {
          /* Observe only known scalar metadata. */
        }
        return send(data);
      };
    }
  };
  const play = window.HTMLMediaElement.prototype.play;
  window.HTMLMediaElement.prototype.play = function (...args) {
    state.mediaElements.add(this);
    const result =
      state.rejectPlayback && this.srcObject
        ? Promise.reject(
            new DOMException("synthetic blocked play", "NotAllowedError"),
          )
        : play.apply(this, args);
    result?.then(
      () => {
        if (this.srcObject && this instanceof window.HTMLAudioElement)
          state.audioPlayStarted++;
      },
      () => state.playRejected++,
    );
    return result;
  };
  function canvasSource(kind, slot) {
    const canvas = document.createElement("canvas");
    // A Live can be larger: libwebrtc sends three VP8 layers from 960x540
    // on, two at 640x360 (receive-loss.mjs).
    const [width, height] =
      kind === "display" && state.displaySize ? state.displaySize : [640, 360];
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext("2d");
    let frame = 0;
    const colors =
      kind === "camera"
        ? [30, 60, 220]
        : slot % 2
          ? [220, 30, 30]
          : [30, 220, 30];
    // A larger screen also carries grain in its lower half that moves with
    // every frame, so its layers cost what a busy real screen costs; the
    // half's mean shade, which the probe reads, stays about the same.
    let grain = null;
    if (kind === "display" && state.displaySize) {
      grain = document.createElement("canvas");
      grain.width = width;
      grain.height = height;
      const g = grain.getContext("2d");
      const noise = g.createImageData(width, height);
      for (let i = 0; i < noise.data.length; i += 4) {
        const v = Math.floor(Math.random() * 256);
        noise.data.set([v, v, v, 255], i);
      }
      g.putImageData(noise, 0, 0);
    }
    const draw = () => {
      ctx.fillStyle = `rgb(${colors.join(",")})`;
      ctx.fillRect(0, 0, width, height / 2);
      const shade = 15 + ((frame++ * 23) % 220);
      ctx.fillStyle = `rgb(${shade},${shade},${shade})`;
      ctx.fillRect(0, height / 2, width, height / 2);
      if (grain) {
        // The grain at a new offset each frame, over the lower half only.
        const x = Math.floor(Math.random() * width);
        const y = Math.floor(Math.random() * (height / 2));
        ctx.save();
        ctx.beginPath();
        ctx.rect(0, height / 2, width, height / 2);
        ctx.clip();
        ctx.globalAlpha = 0.25;
        ctx.drawImage(grain, -x, height / 2 - y);
        ctx.drawImage(grain, width - x, height / 2 - y);
        ctx.restore();
      }
    };
    draw();
    const timer = setInterval(draw, 100);
    const stream = canvas.captureStream(10);
    const track = stream.getVideoTracks()[0];
    // MediaStreamTrack.stop() does not fire ended; release the synthetic timer too.
    const stop = track.stop.bind(track);
    track.stop = () => {
      clearInterval(timer);
      stop();
    };
    state.captures.push({ kind, slot, track, stream, colors });
    return stream;
  }
  const gum = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
  navigator.mediaDevices.getUserMedia = async (constraints) => {
    if (constraints.audio) state.micCalls++;
    if (!constraints.video) return gum(constraints);
    state.cameraCalls++;
    const stream = canvasSource("camera", state.cameraCalls);
    if (constraints.audio) {
      const audio = await gum({ audio: constraints.audio });
      for (const track of audio.getTracks()) stream.addTrack(track);
    }
    return stream;
  };
  navigator.mediaDevices.getDisplayMedia = async (constraints) => {
    state.displayCalls++;
    if (state.cancelNextCapture) {
      state.cancelNextCapture = false;
      throw new DOMException(
        "synthetic picker cancellation",
        "NotAllowedError",
      );
    }
    const stream = canvasSource("display", state.displayCalls);
    // As a browser's picker: sound only when the app asks for it, which it
    // does only with "Ton mitsenden" on (sharesSourceAudio).
    if (constraints?.audio) {
      const context = new window.AudioContext();
      const destination = context.createMediaStreamDestination();
      const oscillator = context.createOscillator();
      oscillator.frequency.value = 440;
      oscillator.connect(destination);
      oscillator.start();
      // Not awaited: without user activation the promise waits for a
      // gesture and would hold the picker. A context that stays suspended
      // sends no sound, and the scenario's RTP checks see that.
      void context.resume().catch(() => {});
      const audio = destination.stream.getAudioTracks()[0];
      const stop = audio.stop.bind(audio);
      audio.stop = () => {
        stop();
        if (context.state !== "closed") {
          oscillator.stop();
          void context.close();
        }
      };
      stream.addTrack(audio);
      state.captures.at(-1).audio = audio;
    }
    return stream;
  };
}
export async function samplePublicationFlow({ kind }) {
  const state = window.__e2e;
  const producer = state.outgoingSources?.get(kind);
  const counters = async (native, type, track, ssrcs) => {
    if (!native)
      return { available: false, rows: null, packets: null, frames: null };
    let report;
    try {
      report = await native.getStats();
    } catch {
      return { available: false, rows: null, packets: null, frames: null };
    }
    const rows = [...report.values()].filter((row) => {
      if (row.type !== type || (row.kind ?? row.mediaType) !== "video")
        return false;
      if (ssrcs) return ssrcs.has(row.ssrc);
      const identifier =
        row.trackIdentifier ?? report.get(row.mediaSourceId)?.trackIdentifier;
      return identifier === track.id;
    });
    return {
      available: rows.length > 0,
      rows: rows.length,
      packets:
        rows.length &&
        rows.every((r) =>
          Number.isFinite(
            type === "outbound-rtp" ? r.packetsSent : r.packetsReceived,
          ),
        )
          ? rows.reduce(
              (n, r) =>
                n +
                (type === "outbound-rtp" ? r.packetsSent : r.packetsReceived),
              0,
            )
          : null,
      frames:
        rows.length &&
        rows.every((r) =>
          Number.isFinite(
            type === "outbound-rtp" ? r.framesEncoded : r.framesDecoded,
          ),
        )
          ? rows.reduce(
              (n, r) =>
                n +
                (type === "outbound-rtp" ? r.framesEncoded : r.framesDecoded),
              0,
            )
          : null,
    };
  };
  return {
    producer: {
      present: !!producer,
      bound: !!(
        producer &&
        producer.pc?.getSenders().includes(producer.sender) &&
        producer.sender.track === producer.track
      ),
      connection: producer?.pc?.connectionState ?? null,
      trackLive: producer?.track?.readyState === "live",
      trackEnabled: producer?.track?.enabled ?? null,
      native: await counters(producer?.sender, "outbound-rtp", producer?.track),
    },
    consumers: await Promise.all(
      state.incomingTracks
        .filter(
          (source) =>
            source.sourceKind === kind &&
            source.pc.connectionState !== "closed",
        )
        .map(async (source) => ({
          arrivedAt: source.arrivedAt ?? null,
          // The server's last word on which layer it forwards; no IDs.
          layerHistory: (state.layerHistory ?? [])
            .filter((report) => report.consumerId === source.consumerId)
            .map(({ spatial, temporal, at }) => ({ spatial, temporal, at })),
          layers: (({ spatialLayer, temporalLayer, at } = {}) =>
            at === undefined
              ? null
              : {
                  spatial: spatialLayer ?? null,
                  temporal: temporalLayer ?? null,
                  at,
                })(state.layers?.get(source.consumerId)),
          bound:
            source.pc.getReceivers().includes(source.receiver) &&
            source.receiver.track === source.track,
          connection: source.pc.connectionState,
          trackLive: source.track.readyState === "live",
          identitiesBound: [
            source.producerId,
            source.consumerId,
            source.epoch,
            source.generation,
          ].every((value) => typeof value === "string" && value.length > 0),
          native: await counters(
            source.receiver,
            "inbound-rtp",
            source.track,
            new Set(
              source.rtpParameters?.encodings?.map((encoding) => encoding.ssrc),
            ),
          ),
        })),
    ),
    rpc: state.sockets
      .filter((socket) => socket.plane === "media")
      .flatMap((socket) => socket.mediaRpc ?? []),
  };
}
// Count actual authenticated Consumers, keeping SSRCs and native track identities
// in browser memory. The SDK also creates its own video probation receiver
// (MID "probator", SSRC 1234); it is never a Gelabber publication. Its track ID
// says nothing: random from Chromium 160 on (GEL-648).
export async function sampleVideoConsumers({ publisher, deadlineEpochMs }) {
  const state = window.__e2e;
  const result = {
    sources: 0,
    selectedLiveSources: 0,
    foreignSources: 0,
    sourceRtpRows: 0,
    probatorRtpRows: 0,
    unexpectedRtpRows: 0,
    invalidBindings: 0,
    identitiesBound: 0,
  };
  const readStats = async (native) => {
    if (Date.now() >= deadlineEpochMs)
      throw new Error("E2E_NATIVE_STATS_DEADLINE");
    let timer;
    try {
      const report = await Promise.race([
        native.getStats(),
        new Promise((_, reject) => {
          timer = setTimeout(
            () => reject(new Error("E2E_NATIVE_STATS_DEADLINE")),
            Math.max(1, deadlineEpochMs - Date.now()),
          );
        }),
      ]);
      if (Date.now() >= deadlineEpochMs)
        throw new Error("E2E_NATIVE_STATS_DEADLINE");
      return [...report.values()].filter(
        (row) =>
          row.type === "inbound-rtp" && (row.kind ?? row.mediaType) === "video",
      );
    } finally {
      clearTimeout(timer);
    }
  };
  for (const pc of state.peers) {
    if (pc.connectionState !== "connected") continue;
    const receivers = pc.getReceivers();
    const sources = [
      ...new Map(
        state.incomingTracks
          .filter(
            (s) =>
              s.pc === pc &&
              s.track.kind === "video" &&
              s.track.readyState === "live",
          )
          .map((s) => [s.receiver, s]),
      ).values(),
    ];
    const sourceSsrcs = new Set();
    for (const source of sources) {
      result.sources++;
      if (source.publisher === publisher && source.sourceKind === "s")
        result.selectedLiveSources++;
      else result.foreignSources++;
      const encodings = source.rtpParameters?.encodings;
      if (
        ![
          source.consumerId,
          source.producerId,
          source.epoch,
          source.generation,
        ].every(
          (value) =>
            typeof value === "string" &&
            value.length > 0 &&
            value.length <= 128,
        ) ||
        !receivers.includes(source.receiver) ||
        source.receiver.track !== source.track ||
        !Array.isArray(encodings) ||
        encodings.length !== 1 ||
        !Number.isInteger(encodings[0].ssrc) ||
        encodings[0].ssrc <= 0 ||
        encodings[0].ssrc === 1234 ||
        sourceSsrcs.has(encodings[0].ssrc)
      ) {
        result.invalidBindings++;
        continue;
      }
      result.identitiesBound++;
      const ssrc = encodings[0].ssrc;
      const rows = (await readStats(source.receiver)).filter(
        (row) => row.ssrc === ssrc,
      );
      if (
        rows.length !== 1 ||
        !Number.isFinite(rows[0].packetsReceived) ||
        rows[0].packetsReceived <= 0 ||
        !Number.isFinite(rows[0].framesDecoded) ||
        rows[0].framesDecoded <= 0
      )
        result.invalidBindings++;
      else sourceSsrcs.add(ssrc);
    }
    const probators = pc
      .getTransceivers()
      .filter(({ mid }) => mid === "probator")
      .map(({ receiver }) => receiver)
      .filter(
        (receiver) =>
          receiver.track?.kind === "video" &&
          receiver.track.readyState === "live" &&
          !sources.some((source) => source.receiver === receiver),
      );
    let nativeProbator = false;
    if (probators.length === 1)
      nativeProbator = (await readStats(probators[0])).some(
        (row) => row.ssrc === 1234,
      );
    for (const row of await readStats(pc)) {
      if (sourceSsrcs.has(row.ssrc)) result.sourceRtpRows++;
      else if (nativeProbator && row.ssrc === 1234) result.probatorRtpRows++;
      else result.unexpectedRtpRows++;
    }
  }
  return result;
}
// Bind native sender stats to actual fixture capture objects in browser memory.
// Persist fixture ordinals and RID labels, never native track identifiers or SDP.
export async function sampleVideoSenders({ deadlineEpochMs } = {}) {
  const state = window.__e2e;
  const captures = state.captures
    .map((capture, index) => ({ capture, index }))
    .filter(({ capture }) => capture.track.readyState === "live");
  const senders = [];
  for (const [peerIndex, peer] of state.peers.entries()) {
    if (peer.connectionState !== "connected") continue;
    for (const [senderIndex, sender] of peer.getSenders().entries()) {
      const track = sender.track;
      if (track?.kind !== "video" || track.readyState !== "live") continue;
      const capture = captures.find((item) => item.capture.track === track);
      if (deadlineEpochMs !== undefined && Date.now() >= deadlineEpochMs)
        throw new Error("E2E_NATIVE_STATS_DEADLINE");
      let timer;
      let report;
      try {
        report =
          deadlineEpochMs === undefined
            ? await sender.getStats()
            : await Promise.race([
                sender.getStats(),
                new Promise((_, reject) => {
                  timer = setTimeout(
                    () => reject(new Error("E2E_NATIVE_STATS_DEADLINE")),
                    Math.max(0, deadlineEpochMs - Date.now() - 10),
                  );
                }),
              ]);
      } finally {
        if (timer !== undefined) clearTimeout(timer);
      }
      const current =
        peer.connectionState === "connected" &&
        sender.track === track &&
        track.readyState === "live";
      const encodings = [...report.values()]
        .filter((entry) => {
          if (
            entry.type !== "outbound-rtp" ||
            (entry.kind ?? entry.mediaType) !== "video"
          )
            return false;
          const identifier =
            entry.trackIdentifier ??
            report.get(entry.mediaSourceId)?.trackIdentifier;
          return identifier === undefined || identifier === track.id;
        })
        .map((entry) => ({
          rid: typeof entry.rid === "string" ? entry.rid : null,
          frames: entry.framesEncoded ?? null,
          packets: entry.packetsSent ?? 0,
        }));
      senders.push({
        peer: peerIndex,
        sender: senderIndex,
        capture: capture?.index ?? null,
        current,
        encodings,
      });
    }
  }
  return {
    captures: captures.map(({ capture, index }) => ({
      capture: index,
      kind: capture.kind,
      slot: capture.slot,
    })),
    senders,
  };
}
export async function sample({ deadlineEpochMs } = {}) {
  const state = window.__e2e;
  const peers = [];
  const audioRtpTracks = new Map();
  const videoRtpTracks = new Map();
  const closedPeer = () => ({
    connection: "closed",
    ice: "closed",
    transceivers: null,
    senders: null,
    receivers: null,
    localSdpBytes: null,
    selected: [],
    inbound: [],
    outbound: [],
    nativeSnapshotAvailable: false,
  });
  for (const pc of state.peers) {
    if (pc.connectionState === "closed") {
      peers.push(closedPeer());
      continue;
    }
    let report = new Map();
    if (pc.connectionState !== "closed") {
      try {
        state.samplePhase = "native-getStats";
        if (deadlineEpochMs !== undefined && Date.now() >= deadlineEpochMs)
          throw new Error("E2E_NATIVE_STATS_DEADLINE");
        let statsTimer;
        try {
          report =
            deadlineEpochMs === undefined
              ? await pc.getStats()
              : await Promise.race([
                  pc.getStats(),
                  new Promise((_, reject) => {
                    statsTimer = setTimeout(
                      () => reject(new Error("E2E_NATIVE_STATS_DEADLINE")),
                      Math.max(
                        0,
                        deadlineEpochMs -
                          Date.now() -
                          Math.min(
                            100,
                            Math.max(1, (deadlineEpochMs - Date.now()) / 10),
                          ),
                      ),
                    );
                  }),
                ]);
        } finally {
          if (statsTimer !== undefined) clearTimeout(statsTimer);
        }
        state.samplePhase = "native-stats-resolved";
      } catch (error) {
        // Firefox can reject or leave getStats pending when close races this
        // sample. Only a confirmed closed peer has unavailable native stats.
        if (pc.connectionState !== "closed") {
          if (error.message === "E2E_NATIVE_STATS_DEADLINE")
            throw new Error(
              `${error.message} pc=${state.peers.indexOf(pc)} connection=${pc.connectionState} ice=${pc.iceConnectionState}`,
              { cause: error },
            );
          throw error;
        }
      }
    }
    if (pc.connectionState === "closed") {
      peers.push(closedPeer());
      continue;
    }
    const entries = [...report.values()];
    audioRtpTracks.set(
      pc,
      new Set(
        entries
          .filter(
            (s) =>
              s.type === "inbound-rtp" &&
              (s.kind ?? s.mediaType) === "audio" &&
              s.packetsReceived > 0,
          )
          .map(
            (s) =>
              s.trackIdentifier ?? report.get(s.receiverId)?.trackIdentifier,
          )
          .filter((id) => typeof id === "string"),
      ),
    );
    videoRtpTracks.set(
      pc,
      new Set(
        entries
          .filter(
            (s) =>
              s.type === "inbound-rtp" &&
              (s.kind ?? s.mediaType) === "video" &&
              s.packetsReceived > 0,
          )
          .map(
            (s) =>
              s.trackIdentifier ?? report.get(s.receiverId)?.trackIdentifier,
          )
          .filter((id) => typeof id === "string"),
      ),
    );
    const selected = [];
    for (const transport of entries.filter(
      (s) => s.type === "transport" && s.selectedCandidatePairId,
    )) {
      const pair = report.get(transport.selectedCandidatePairId);
      if (pair)
        selected.push({
          state: pair.state,
          local: report.get(pair.localCandidateId)?.candidateType,
          remote: report.get(pair.remoteCandidateId)?.candidateType,
        });
    }
    const rtp = (type, outbound) =>
      entries
        .filter((s) => s.type === type)
        .map((s) => ({
          kind: s.kind ?? s.mediaType,
          // Which source a received stream is, or the SDK's padding-only
          // probation stream that never decodes (GEL-460).
          ...(outbound
            ? {}
            : {
                source:
                  s.ssrc === 1234
                    ? "probator"
                    : (state.incomingTracks.find((source) =>
                        source.rtpParameters?.encodings?.some(
                          (encoding) => encoding.ssrc === s.ssrc,
                        ),
                      )?.sourceKind ?? null),
              }),
          bytes: (outbound ? s.bytesSent : s.bytesReceived) ?? 0,
          packets: (outbound ? s.packetsSent : s.packetsReceived) ?? 0,
          frames: (outbound ? s.framesEncoded : s.framesDecoded) ?? null,
          keyframes:
            (outbound ? s.keyFramesEncoded : s.keyFramesDecoded) ?? null,
          lost: s.packetsLost ?? 0,
          jitter: s.jitter ?? 0,
          pli: s.pliCount ?? 0,
        }));
    state.samplePhase = "native-peer-getters";
    peers.push({
      connection: pc.connectionState,
      ice: pc.iceConnectionState,
      transceivers: pc.getTransceivers().length,
      senders: pc.getSenders().filter((s) => s.track?.readyState === "live")
        .length,
      receivers: pc.getReceivers().filter((r) => r.track?.readyState === "live")
        .length,
      localSdpBytes: pc.localDescription?.sdp.length ?? 0,
      iceEndpointCategories: (pc.getConfiguration?.().iceServers ?? []).flatMap(
        (server) =>
          (Array.isArray(server.urls) ? server.urls : [server.urls]).map(
            (raw) => {
              try {
                const endpoint = new URL(
                  raw.replace(/^(turns?|stuns?):/, "http://"),
                );
                return {
                  scheme: raw.split(":")[0],
                  category: ["localhost", "127.0.0.1", "[::1]"].includes(
                    endpoint.hostname,
                  )
                    ? "loopback"
                    : "non-loopback",
                };
              } catch {
                return { category: "unparseable" };
              }
            },
          ),
      ),
      audioSenders: pc
        .getSenders()
        .filter((s) => s.track?.kind === "audio")
        .map((s) => ({
          live: s.track.readyState === "live",
          enabled: s.track.enabled,
        })),
      selected,
      inbound: rtp("inbound-rtp", false),
      outbound: rtp("outbound-rtp", true),
    });
  }
  state.samplePhase = "native-video-observation";
  const videos = [...document.querySelectorAll("figure video")].map((video) => {
    const figcaption = video.closest("figure").querySelector("figcaption");
    const caption = figcaption?.textContent ?? "";
    // The floating view (GEL-147) plays a watched Live of the call while the
    // call's page is not on screen; it sits beside the page, not on its
    // stage. In the narrow layout it docks under the header without a
    // caption.
    const floating = Boolean(video.closest(".live-float"));
    // The stage's Live caption has the LIVE badge; the overview's reads
    // "{name} — Live".
    const live =
      floating ||
      Boolean(figcaption?.classList?.contains("voice-live-caption")) ||
      caption.includes("— Live");
    let pixels = null;
    if (video.readyState >= 2 && video.videoWidth) {
      const canvas = document.createElement("canvas");
      canvas.width = 2;
      canvas.height = 2;
      const ctx = canvas.getContext("2d");
      ctx.drawImage(video, 0, 0, 2, 2);
      const data = ctx.getImageData(0, 0, 2, 2).data;
      pixels = {
        source: [...data.slice(0, 3)],
        motion: [...data.slice(8, 11)],
      };
    }
    let rendered = state.renderedVideos.get(video);
    if (!rendered) {
      rendered = { callbacks: 0, presented: 0 };
      state.renderedVideos.set(video, rendered);
      if (typeof video.requestVideoFrameCallback === "function") {
        const onFrame = (_now, metadata) => {
          rendered.callbacks++;
          if (
            Number.isSafeInteger(metadata.presentedFrames) &&
            metadata.presentedFrames > 0
          )
            rendered.presented = Math.max(
              rendered.presented,
              metadata.presentedFrames,
            );
          video.requestVideoFrameCallback(onFrame);
        };
        video.requestVideoFrameCallback(onFrame);
      }
    }
    const qualityFrames = video.getVideoPlaybackQuality?.().totalVideoFrames;
    const callbackFrames = rendered.presented || rendered.callbacks;
    const hasQuality = Number.isSafeInteger(qualityFrames) && qualityFrames > 0;
    // Whose Live the tile shows, against the name a scenario expects; only
    // the comparison leaves the page, never the caption.
    const name = video
      .closest("figure")
      .querySelector(".voice-live-caption-name")?.textContent;
    return {
      kind: live ? "live" : "camera",
      floating,
      expectedPublisher:
        typeof state.expectedLiveName === "string"
          ? name?.trim() === state.expectedLiveName
          : null,
      width: video.videoWidth,
      height: video.videoHeight,
      paused: video.paused,
      ready: video.readyState,
      renderedFrames: hasQuality ? qualityFrames : callbackFrames,
      renderedFramesSource: hasQuality
        ? "native-playback-quality"
        : typeof video.requestVideoFrameCallback === "function"
          ? "native-video-frame-callback"
          : "unavailable",
      playbackQualityFrames: Number.isSafeInteger(qualityFrames)
        ? qualityFrames
        : null,
      videoFrameCallbacks: rendered.callbacks,
      videoPresentedFrames: rendered.presented,
      pixels,
    };
  });
  state.samplePhase = "native-snapshot-complete";
  return {
    micCalls: state.micCalls,
    displayCalls: state.displayCalls,
    cameraCalls: state.cameraCalls,
    playRejected: state.playRejected,
    audioPlayStarted: state.audioPlayStarted,
    voiceRosterSnapshots: state.voiceRosterSnapshots,
    voiceOccupancy: state.voiceRoster.filter(
      (entry) => entry.c === state.expectedVoiceChannel,
    ).length,
    liveOccupancy: state.voiceRoster.filter(
      // `s`: publishes a screen (gateway VoiceEntry), i.e. is Live.
      (entry) => entry.c === state.expectedVoiceChannel && entry.s,
    ).length,
    rejectedSdp: state.rejectedSdp,
    rejectedSdpErrors: state.rejectedSdpErrors?.slice() ?? [],
    // Over every connection that received RTP for the track, not one
    // connection a scenario picked: a pick made before the receiving
    // connection was up took the send connection, which receives nothing
    // (GEL-466). A second live path for one source counts twice.
    roomAudio: (() => {
      const incoming = [
        ...new Map(state.incomingTracks.map((t) => [t.track, t])).values(),
      ].filter(
        (t) =>
          t.pc.connectionState !== "closed" &&
          t.track.kind === "audio" &&
          t.track.readyState === "live" &&
          audioRtpTracks.get(t.pc)?.has(t.track.id),
      );
      // A Live's sound (`sa`) counts apart from the microphones: paired
      // when it shares its capture epoch with that publisher's Live video
      // whose RTP arrives here (the produce request names its parent and capture epoch).
      const liveSound = incoming.filter((t) => t.sourceKind === "sa");
      const selected = liveSound.filter(
        (t) => t.publisher === state.expectedLivePublisher,
      );
      return {
        perSource: (state.expectedAudioPublishers ?? []).map(
          (publisher) =>
            incoming.filter(
              (t) => t.publisher === publisher && t.sourceKind !== "sa",
            ).length,
        ),
        foreign: incoming.filter(
          (t) => !(state.expectedAudioPublishers ?? []).includes(t.publisher),
        ).length,
        liveSound: {
          selected: selected.length,
          paired: selected.filter(
            (sound) =>
              sound.epoch != null &&
              state.incomingTracks.some(
                (t) =>
                  t.publisher === sound.publisher &&
                  t.sourceKind === "s" &&
                  t.epoch === sound.epoch &&
                  t.track.readyState === "live" &&
                  t.pc.connectionState !== "closed" &&
                  videoRtpTracks.get(t.pc)?.has(t.track.id),
              ),
          ).length,
          foreign: liveSound.length - selected.length,
        },
      };
    })(),
    watchVideoSources: (() => {
      const incoming = [
        ...new Map(state.incomingTracks.map((t) => [t.track, t])).values(),
      ].filter(
        (t) =>
          t.pc.connectionState !== "closed" &&
          t.track.kind === "video" &&
          t.track.readyState === "live" &&
          videoRtpTracks.get(t.pc)?.has(t.track.id),
      );
      return {
        selectedLive: incoming.filter(
          (t) =>
            t.publisher === state.expectedLivePublisher && t.sourceKind === "s",
        ).length,
        foreign: incoming.filter(
          (t) =>
            t.publisher !== state.expectedLivePublisher || t.sourceKind !== "s",
        ).length,
      };
    })(),
    heldTrackCount: state.heldTracks.length,
    heldVideoTracks: state.heldTracks.filter((t) => t.kind === "video").length,
    playback: [...state.mediaElements].map((el) => ({
      kind: el.tagName === "AUDIO" ? "audio" : "video",
      // The element that plays a Live's sound (receivedAudio.ts), and
      // whether its publisher is the one a scenario expects; only the
      // comparison leaves the page.
      liveSound: el.getAttribute?.("data-source-audio") === "s",
      livePublisher:
        el.getAttribute?.("data-source-audio") === "s"
          ? el.getAttribute("data-publisher") === state.expectedLivePublisher
          : null,
      paused: el.paused,
      muted: el.muted,
      volume: el.volume,
      audioTracks:
        el.srcObject?.getAudioTracks().filter((t) => t.readyState === "live")
          .length ?? 0,
      videoTracks:
        el.srcObject?.getVideoTracks().filter((t) => t.readyState === "live")
          .length ?? 0,
    })),
    duplicateAudioPlaybackTracks: (() => {
      const tracks = [...state.mediaElements]
        .filter((el) => !el.paused && el.srcObject)
        .flatMap((el) =>
          el.srcObject.getAudioTracks().filter((t) => t.readyState === "live"),
        );
      return tracks.length - new Set(tracks).size;
    })(),
    peers,
    videos,
    captures: state.captures.map((c) => ({
      kind: c.kind,
      slot: c.slot,
      state: c.track.readyState,
      muted: c.track.muted,
      colors: c.colors,
      // A display capture's sound, when the app asked for one.
      audio: c.audio?.readyState ?? null,
    })),
    sockets: state.sockets.map((s) => ({
      plane: s.plane,
      ready: s.ws.readyState,
      offers: s.offers,
      maxSdp: s.maxSdp,
      receivedEvents: s.receivedEvents,
      gaps: s.gaps,
      resyncs: s.resyncs,
      dmDiscoveries: s.dmDiscoveries,
      epochChanges: [...s.topics.values()].reduce(
        (n, t) => n + t.epochChanges,
        0,
      ),
      liveOn: s.liveOn,
      liveOff: s.liveOff,
    })),
  };
}
// What the publisher sends of one source, per simulcast layer, every
// `everyMs` for `forMs` (GEL-460): whether a slow first frame waited for the
// encoder or for the server. Runs in the page; read it with sendTimeline().
export function startSendTimeline({ kind, everyMs = 200, forMs = 6_000 }) {
  const state = window.__e2e;
  const samples = (state.sendTimeline = []);
  const until = Date.now() + forMs;
  const tick = async () => {
    const source = state.outgoingSources?.get(kind);
    const sample = { at: Date.now(), bwe: null, layers: [] };
    try {
      if (source?.sender) {
        const active = (source.sender.getParameters?.().encodings ?? []).map(
          (encoding) => encoding.active !== false,
        );
        const report = await source.sender.getStats();
        for (const row of report.values()) {
          if (row.type === "outbound-rtp")
            sample.layers.push({
              rid: row.rid ?? null,
              frames: row.framesEncoded ?? 0,
              keyframes: row.keyFramesEncoded ?? 0,
              sent: row.framesSent ?? null,
              pli: row.pliCount ?? 0,
              fir: row.firCount ?? 0,
              width: row.frameWidth ?? null,
              limit: row.qualityLimitationReason ?? null,
              active: active[row.encodingIndex ?? sample.layers.length] ?? null,
            });
          if (row.type === "candidate-pair" && row.nominated)
            sample.bwe = row.availableOutgoingBitrate ?? null;
        }
      }
    } catch {
      sample.error = true;
    }
    samples.push(sample);
    if (Date.now() < until) state.sendTimelineTimer = setTimeout(tick, everyMs);
  };
  clearTimeout(state.sendTimelineTimer);
  void tick();
}
export function sendTimeline() {
  return window.__e2e.sendTimeline ?? [];
}
