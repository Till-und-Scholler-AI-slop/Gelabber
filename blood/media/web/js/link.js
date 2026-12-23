// Connections to the server: WebTransport, and WebSocket where the network blocks UDP. Both carry
// whole objects. A link has send(sure, slot, picture, bytes), forget(slot) and close().

// Where a firewall swallows UDP nothing ever answers, and browsers wait for many seconds.
const PATIENCE = 2500;
// What a WebSocket may hold before pictures wait here, where a voice can still overtake them.
const AHEAD = 65536;
const LAST_WORDS = 300;

const b64 = (s) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
const after = (ms) => new Promise((r) => setTimeout(r, ms));

async function whole(stream) {
  const parts = [];
  let size = 0;
  for (const reader = stream.getReader(); ; ) {
    const { value, done } = await reader.read();
    if (done) break;
    parts.push(value);
    size += value.length;
  }
  if (parts.length === 1) return parts[0];
  const all = new Uint8Array(size);
  let at = 0;
  for (const p of parts) { all.set(p, at); at += p.length; }
  return all;
}

async function each(stream, take) {
  for (const reader = stream.getReader(); ; ) {
    const { value, done } = await reader.read();
    if (done) return;
    take(value);
  }
}

export async function openWebTransport({ url, hashes, onObject, onClose }) {
  const wt = new WebTransport(url, {
    congestionControl: "low-latency",
    requireUnreliable: true,
    serverCertificateHashes: hashes.map((h) => ({ algorithm: "sha-256", value: b64(h) })),
  });
  let open = false, closing = false;
  wt.closed.catch(() => {}).then(() => { if (open && !closing) onClose(); });
  try {
    await Promise.race([wt.ready, after(PATIENCE).then(() => { throw new Error(`no answer over UDP for ${PATIENCE} ms`); })]);
  } catch (e) {
    try { wt.close(); } catch {}
    throw e;
  }
  open = true;
  const datagrams = (wt.datagrams.createWritable?.() ?? wt.datagrams.writable).getWriter();
  datagrams.closed.catch(() => {});
  // Sound that waited this long is worth nothing any more.
  wt.datagrams.outgoingMaxAge = 200;
  each(wt.datagrams.readable, onObject).catch(() => {});
  each(wt.incomingUnidirectionalStreams, (s) => whole(s).then(onObject, () => {})).catch(() => {});
  const leaving = new Map();
  const unfinished = new Set();
  let pictures = 0;

  async function onStream(slot, picture, bytes) {
    const gone = { writer: null, dropped: false };
    if (picture) leaving.set(gone, slot);
    try {
      // Control goes first, then the oldest picture, because the later ones build on it.
      const stream = await wt.createUnidirectionalStream({ sendOrder: picture ? -++pictures : 1 });
      gone.writer = stream.getWriter();
      if (gone.dropped) return void gone.writer.abort().catch(() => {});
      gone.writer.write(bytes).catch(() => {});
      await gone.writer.close();
    } catch {} finally { leaving.delete(gone); }
  }

  return {
    kind: "webtransport",
    send(sure, slot, picture, bytes) {
      if (!sure) return void datagrams.write(bytes).catch(() => {});
      const done = onStream(slot, picture, bytes);
      unfinished.add(done);
      done.then(() => unfinished.delete(done));
    },
    forget(slot) {
      for (const [gone, s] of leaving) {
        if (s !== slot) continue;
        gone.dropped = true;
        gone.writer?.abort().catch(() => {});
      }
    },
    async close() {
      closing = true;
      await Promise.race([Promise.all(unfinished), after(LAST_WORDS)]);
      // Firefox and WebKit settle a stream before its bytes have left.
      await after(50);
      try { wt.close(); } catch {}
    },
  };
}

export function openWebSocket({ wsUrl, onObject, onClose }) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(wsUrl);
    ws.binaryType = "arraybuffer";
    let waiting = [], closing = false, timer = 0;
    const push = () => {
      while (waiting.length && ws.bufferedAmount < AHEAD) ws.send(waiting.shift().bytes);
      clearTimeout(timer);
      if (waiting.length && ws.readyState === 1) timer = setTimeout(push, 5);
    };
    ws.onmessage = (e) => onObject(new Uint8Array(e.data));
    ws.onerror = () => reject(new Error("no WebSocket either"));
    ws.onclose = () => { if (!closing) onClose(); };
    ws.onopen = () => resolve({
      kind: "websocket",
      send(sure, slot, picture, bytes) {
        if (ws.readyState !== 1) return;
        if (picture) { waiting.push({ slot, bytes }); push(); } else if (sure || ws.bufferedAmount < 2 * AHEAD) ws.send(bytes);
      },
      forget(slot) { waiting = waiting.filter((p) => p.slot !== slot); },
      async close() { closing = true; waiting = []; ws.close(); },
    });
  });
}
