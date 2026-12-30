// A UDP relay between one browser and the media server's ICE port, for
// receive loss on that browser's download only (GEL-412). SRTP goes through
// unchanged: STUN, DTLS, RTCP and the browser's own packets always pass, and
// while loss is on every third video RTP packet towards the browser is
// dropped (the RTP header, payload type included, is not encrypted).
import assert from "node:assert/strict";
import dgram from "node:dgram";
import { networkInterfaces } from "node:os";

/** While loss is on, one video packet in this many is dropped. */
const DROP_EVERY = 3;

/** An RTP packet (not RTCP: RFC 5761 keeps payload types 64-95 for it)
 * with one of the video payload types. */
export function isVideoRtp(packet, payloadTypes) {
  if (packet.length < 12 || (packet[0] & 0xc0) !== 0x80) return false;
  if (packet[1] >= 192 && packet[1] <= 223) return false;
  return payloadTypes.has(packet[1] & 0x7f);
}

/** IPv4 addresses of this host: the relay forwards to nothing else. */
export function localAddresses() {
  return new Set(
    Object.values(networkInterfaces())
      .flat()
      .filter((item) => item?.family === "IPv4")
      .map((item) => item.address),
  );
}

/** Relays to the media server at `address`:`port` (a local address) from a
 * port of its own on the same address. Each browser socket that sends to it
 * gets its own upstream socket, so the server sees one address per
 * browser socket, as without the relay. */
export async function receiveLossProxy({ address, port }) {
  const local = localAddresses();
  assert.ok(
    local.has(address),
    "The relay forwards only to a media server on this host",
  );
  assert.ok(Number.isInteger(port) && port > 1024 && port <= 65535);
  const counters = {
    clients: 0,
    up: 0,
    down: 0,
    video: 0,
    dropped: 0,
    foreign: 0,
  };
  const clients = new Map();
  let loss = false,
    videoSeen = 0,
    payloadTypes = new Set(),
    failure;
  const fail = (error) => {
    if (error) failure ??= error;
  };
  const front = dgram.createSocket("udp4");
  front.on("error", fail);
  await new Promise((resolve, reject) => {
    front.once("error", reject);
    front.bind(0, address, () => {
      front.removeListener("error", reject);
      resolve();
    });
  });
  function upstreamFor(remote) {
    const key = `${remote.address}:${remote.port}`;
    let upstream = clients.get(key);
    if (upstream) return upstream;
    upstream = dgram.createSocket("udp4");
    upstream.on("error", fail);
    // Node queues sends until the bind completes.
    upstream.bind(0, address);
    upstream.on("message", (packet, from) => {
      if (from.address !== address || from.port !== port) {
        counters.foreign++;
        return;
      }
      if (isVideoRtp(packet, payloadTypes)) {
        counters.video++;
        if (loss && ++videoSeen % DROP_EVERY === 0) {
          counters.dropped++;
          return;
        }
      }
      counters.down++;
      front.send(packet, remote.port, remote.address, fail);
    });
    clients.set(key, upstream);
    counters.clients++;
    return upstream;
  }
  front.on("message", (packet, remote) => {
    // Only this host's browsers reach the relay's port.
    if (!local.has(remote.address)) {
      counters.foreign++;
      return;
    }
    counters.up++;
    upstreamFor(remote).send(packet, port, address, fail);
  });
  return {
    address,
    port: front.address().port,
    /** The consumer's payload types (its codecs and their RTX). */
    setVideoPayloadTypes(values) {
      assert.ok(
        values.length > 0 &&
          values.every((v) => Number.isInteger(v) && v >= 0 && v <= 127),
        "video payload types",
      );
      payloadTypes = new Set(values);
    },
    setLoss(value) {
      loss = value;
    },
    snapshot() {
      if (failure) throw failure;
      return { ...counters };
    },
    async close() {
      await Promise.all(
        [front, ...clients.values()].map(
          (socket) => new Promise((resolve) => socket.close(resolve)),
        ),
      );
      if (failure) throw failure;
    },
  };
}
