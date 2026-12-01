// The receive-loss relay (GEL-412) with real UDP sockets on loopback. A
// marker packet sent after each burst proves the burst went through: one
// socket pair on loopback keeps its order.
import { Buffer } from "node:buffer";
import { test } from "node:test";
import assert from "node:assert/strict";
import dgram from "node:dgram";
import { once } from "node:events";
import { isVideoRtp, receiveLossProxy } from "./receive-loss-proxy.mjs";

const VIDEO = 96,
  RTX = 97,
  AUDIO = 111;
const rtp = (type, seq) => {
  const packet = Buffer.alloc(20);
  packet[0] = 0x80;
  packet[1] = type;
  packet.writeUInt16BE(seq, 2);
  return packet;
};
const rtcp = () => Buffer.from([0x80, 200, 0, 6, 1, 2, 3, 4, 5, 6, 7, 8]);
const MARKER = Buffer.from([0, 1, 0, 0]); // a STUN-shaped packet

async function socket() {
  const s = dgram.createSocket("udp4");
  s.bind(0, "127.0.0.1");
  await once(s, "listening");
  return s;
}
/** Every packet until the marker. */
function receiveUntilMarker(s) {
  return new Promise((resolve) => {
    const got = [];
    const listener = (packet, from) => {
      if (packet.equals(MARKER)) {
        s.removeListener("message", listener);
        resolve({ got, from });
      } else got.push(packet);
    };
    s.on("message", listener);
  });
}
const send = (s, packet, port) =>
  new Promise((resolve, reject) =>
    s.send(packet, port, "127.0.0.1", (e) => (e ? reject(e) : resolve())),
  );

async function setup() {
  const server = await socket();
  const proxy = await receiveLossProxy({
    address: "127.0.0.1",
    port: server.address().port,
  });
  const client = await socket();
  // The client speaks first, as a browser's ICE check does.
  const first = receiveUntilMarker(server);
  await send(client, MARKER, proxy.port);
  const { from } = await first;
  const burst = async (packets) => {
    const arrived = receiveUntilMarker(client);
    for (const p of packets) await send(server, p, from.port);
    await send(server, MARKER, from.port);
    return (await arrived).got;
  };
  return { server, client, proxy, from, burst };
}

test("only video RTP counts as video, not RTCP or audio", () => {
  const types = new Set([VIDEO, RTX]);
  assert.equal(isVideoRtp(rtp(VIDEO, 1), types), true);
  assert.equal(isVideoRtp(rtp(RTX | 0x80, 1), types), true); // marker bit
  assert.equal(isVideoRtp(rtp(AUDIO, 1), types), false);
  assert.equal(isVideoRtp(rtcp(), types), false);
  assert.equal(isVideoRtp(MARKER, types), false);
});

test("the relay forwards both ways and drops every third video packet only while loss is on", async () => {
  const { server, client, proxy, from, burst } = await setup();
  try {
    // The server sees the relay's socket, not the browser's.
    assert.notEqual(from.port, client.address().port);
    proxy.setVideoPayloadTypes([VIDEO, RTX]);
    const mixed = () => [
      ...Array.from({ length: 9 }, (_, i) => rtp(i % 2 ? RTX : VIDEO, i)),
      rtp(AUDIO, 100),
      rtp(AUDIO, 101),
      rtcp(),
    ];
    assert.equal((await burst(mixed())).length, 12);
    proxy.setLoss(true);
    const lossy = await burst(mixed());
    const seqs = lossy
      .filter((p) => isVideoRtp(p, new Set([VIDEO, RTX])))
      .map((p) => p.readUInt16BE(2));
    assert.deepEqual(seqs, [0, 1, 3, 4, 6, 7]);
    assert.equal(lossy.filter((p) => p[1] === AUDIO).length, 2);
    assert.equal(lossy.filter((p) => p[1] === 200).length, 1);
    proxy.setLoss(false);
    assert.equal((await burst(mixed())).length, 12);
    const counters = proxy.snapshot();
    assert.equal(counters.dropped, 3);
    assert.equal(counters.video, 27);
    assert.equal(counters.clients, 1);
  } finally {
    await proxy.close();
    client.close();
    server.close();
  }
});

test("each browser socket gets its own upstream socket", async () => {
  const { server, client, proxy, from } = await setup();
  const second = await socket();
  try {
    const arrived = receiveUntilMarker(server);
    await send(second, MARKER, proxy.port);
    const other = (await arrived).from;
    assert.notEqual(other.port, from.port);
    // The server's answer to each goes back to its own browser socket.
    const toSecond = receiveUntilMarker(second);
    await send(server, MARKER, other.port);
    await toSecond;
    assert.equal(proxy.snapshot().clients, 2);
  } finally {
    await proxy.close();
    for (const s of [client, second, server]) s.close();
  }
});

test("packets to the relay's upstream from anyone but the server are not forwarded", async () => {
  const { server, client, proxy, from, burst } = await setup();
  const stranger = await socket();
  try {
    await send(stranger, rtcp(), from.port);
    // The stranger's packet went first; the burst's marker proves it was read.
    assert.equal((await burst([rtcp()])).length, 1);
    assert.equal(proxy.snapshot().foreign, 1);
  } finally {
    await proxy.close();
    for (const s of [client, stranger, server]) s.close();
  }
});

test("the relay forwards only to an address of this host", async () => {
  await assert.rejects(
    receiveLossProxy({ address: "192.0.2.1", port: 20000 }),
    /only to a media server on this host/,
  );
});
