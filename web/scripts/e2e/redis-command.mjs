/* global setTimeout, clearTimeout */
import assert from "node:assert/strict";
import { createConnection } from "node:net";
import { URL } from "node:url";
import { Buffer } from "node:buffer";

// Narrow RESP client: only AUTH/SELECT, deletion of explicitly owned topic
// keys and a read of one voice channel's seats. No dependency on an unpinned
// or missing redis-cli installation.
export async function deleteTopicKeys(target, keys) {
  const url = loopback(target);
  assert.equal(keys.length, 4);
  const id = keys[0].match(/^gb:n:([sc]):([a-f0-9-]{36})$/);
  assert.ok(id);
  const prefix = keys[0];
  assert.deepEqual(keys, [
    prefix,
    `${prefix}:ep`,
    `gb:l:${id[1]}:${id[2]}`,
    `${prefix}:delivery`,
  ]);
  const count = Number(
    await withRedis(url, (command) => command(["DEL", ...keys])),
  );
  assert.ok(
    Number.isSafeInteger(count) && count > 0 && count <= 4,
    "Owned Redis topic control missing",
  );
  return count;
}

/** The seats in one voice channel whose lease still runs, read as the
 * gateway's roster pass reads them (the channel's index, then each seat's
 * key; a key that ran out is no seat): the authority a passive member's
 * roster comes to agree with. `live`: the seat publishes a screen. */
export async function voiceSeats(target, channelId) {
  const url = loopback(target);
  assert.match(
    channelId,
    /^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$/,
  );
  return withRedis(url, async (command) => {
    const keys = await command([
      "ZRANGE",
      `gb:voice:channel:${channelId}`,
      "0",
      "-1",
    ]);
    assert.ok(Array.isArray(keys), "Owned Redis seat index unreadable");
    const seats = [];
    for (const key of keys) {
      assert.match(
        String(key),
        /^gb:voice:seat:[a-f0-9-]{36}$/,
        "Owned Redis seat index unreadable",
      );
      const raw = await command(["GET", key]);
      if (raw === null) continue;
      let seat;
      try {
        seat = JSON.parse(raw);
      } catch {
        assert.fail("Owned Redis seat unreadable");
      }
      assert.ok(
        typeof seat?.u === "string" &&
          seat.c === channelId &&
          Array.isArray(seat.p),
        "Owned Redis seat unreadable",
      );
      seats.push({ u: seat.u, live: seat.p.includes("s") });
    }
    return seats;
  });
}

function loopback(target) {
  const url = new URL(target);
  assert.equal(url.protocol, "redis:");
  assert.ok(["127.0.0.1", "localhost", "[::1]"].includes(url.hostname));
  return url;
}

/** One RESP reply in `buffer` from `at`, or null while it is incomplete. */
function readReply(buffer, at) {
  const end = buffer.indexOf("\r\n", at);
  if (end < 0) return null;
  const type = String.fromCharCode(buffer[at]);
  const line = buffer.toString("utf8", at + 1, end);
  const next = end + 2;
  // Error replies can carry private runtime values; expose only a fixed code.
  assert.ok(
    type === "+" || type === ":" || type === "$" || type === "*",
    "Owned Redis command rejected",
  );
  if (type === "+" || type === ":") return { value: line, next };
  const size = Number(line);
  assert.ok(
    Number.isSafeInteger(size) && size >= -1,
    "Owned Redis reply unreadable",
  );
  if (size === -1) return { value: null, next };
  if (type === "$") {
    if (buffer.length < next + size + 2) return null;
    return {
      value: buffer.toString("utf8", next, next + size),
      next: next + size + 2,
    };
  }
  const items = [];
  let cursor = next;
  for (let i = 0; i < size; i++) {
    const item = readReply(buffer, cursor);
    if (!item) return null;
    items.push(item.value);
    cursor = item.next;
  }
  return { value: items, next: cursor };
}

/** One connection for `run`'s commands, connect included, all within
 * `deadlineMs`: a reply that never completes (a stalled or trickling server)
 * ends the connection with a fixed code instead of holding the caller. */
async function withRedis(url, run, deadlineMs = 2_000) {
  const db = url.pathname.slice(1) || "0";
  assert.match(db, /^\d+$/);
  const socket = createConnection({
    host: url.hostname,
    port: Number(url.port || 6379),
  });
  let buffer = Buffer.alloc(0);
  let waiter;
  const wake = () => waiter?.();
  socket.on("data", (data) => {
    buffer = Buffer.concat([buffer, data]);
    wake();
  });
  // Error details can contain private runtime values; expose only a fixed code.
  let connected = false;
  let failed = false;
  let timedOut = false;
  socket.on("connect", () => {
    connected = true;
    wake();
  });
  socket.on("error", () => {
    failed = true;
    wake();
  });
  socket.on("close", () => {
    failed = true;
    wake();
  });
  const deadline = setTimeout(() => {
    timedOut = true;
    socket.destroy();
  }, deadlineMs);
  async function wait(ready) {
    while (!ready()) {
      assert.ok(!timedOut, "Owned Redis command timed out");
      assert.ok(!failed, "Owned Redis command connection failed");
      await new Promise((r) => {
        waiter = r;
      });
    }
  }
  async function command(parts) {
    const encoded = parts
      .map((x) => `$${Buffer.byteLength(x)}\r\n${x}\r\n`)
      .join("");
    socket.write(`*${parts.length}\r\n${encoded}`);
    let reply;
    await wait(() => (reply = readReply(buffer, 0)));
    buffer = buffer.subarray(reply.next);
    return reply.value;
  }
  try {
    await wait(() => connected);
    if (url.password)
      await command(
        url.username
          ? [
              "AUTH",
              decodeURIComponent(url.username),
              decodeURIComponent(url.password),
            ]
          : ["AUTH", decodeURIComponent(url.password)],
      );
    if (db !== "0") await command(["SELECT", db]);
    return await run(command);
  } finally {
    clearTimeout(deadline);
    socket.destroy();
  }
}
