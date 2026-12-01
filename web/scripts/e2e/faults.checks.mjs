/* global fetch, setTimeout, setInterval, clearInterval */
import { test } from "node:test";
import assert from "node:assert/strict";
import { createServer, createConnection } from "node:net";
import { createServer as httpServer } from "node:http";
import { once } from "node:events";
import { tcpFaultProxy, storageFaultProxy } from "./faults.mjs";
import { deleteTopicKeys, voiceSeats } from "./redis-command.mjs";

test("TCP fault interrupts only proxy connections; independent control and restore survive", async () => {
  const target = createServer((s) => s.pipe(s));
  target.listen(0, "127.0.0.1");
  await once(target, "listening");
  const proxy = await tcpFaultProxy(
    `redis://127.0.0.1:${target.address().port}`,
  );
  const sockets = [];
  async function echo(port) {
    const s = createConnection(port, "127.0.0.1");
    sockets.push(s);
    await once(s, "connect");
    const data = once(s, "data");
    s.write("control");
    assert.equal(String((await data)[0]), "control");
    return s;
  }
  try {
    const proxied = await echo(proxy.port);
    const closed = once(proxied, "close");
    proxy.block();
    await closed;
    const direct = await echo(target.address().port);
    direct.destroy();
    proxy.restore();
    const restored = await echo(proxy.port);
    restored.destroy();
    assert.equal(proxy.counters.accepted, 2);
    assert.ok(proxy.counters.interrupted > 0);
  } finally {
    for (const s of sockets) s.destroy();
    await proxy.close();
    await new Promise((r) => target.close(r));
  }
});
test("S3 fault preserves signed host/path, isolates bucket and restores DELETE", async () => {
  let host,
    path,
    deletes = 0;
  const target = httpServer((req, res) => {
    host = req.headers.host;
    path = req.url;
    if (req.method === "DELETE") deletes++;
    res.writeHead(204).end();
  });
  target.listen(0, "127.0.0.1");
  await once(target, "listening");
  const proxy = await storageFaultProxy(
    `http://127.0.0.1:${target.address().port}`,
    "gb-fault-abcd",
  );
  const origin = `http://127.0.0.1:${proxy.port}`;
  try {
    assert.equal(
      (
        await fetch(
          `${origin}/gb-fault-abcd/object?synthetic-signature=memory-only`,
          { method: "PUT" },
        )
      ).status,
      204,
    );
    assert.equal(host, `127.0.0.1:${proxy.port}`);
    assert.equal(path, "/gb-fault-abcd/object?synthetic-signature=memory-only");
    proxy.block("DELETE");
    assert.equal(
      (await fetch(`${origin}/gb-fault-abcd/object`, { method: "DELETE" }))
        .status,
      503,
    );
    assert.equal(deletes, 0);
    assert.equal(proxy.counters.deleteFailures, 1);
    assert.equal(
      (await fetch(`${origin}/gb-foreign/object`, { method: "DELETE" })).status,
      403,
    );
    proxy.restore();
    assert.equal(
      (await fetch(`${origin}/gb-fault-abcd/object`, { method: "DELETE" }))
        .status,
      204,
    );
    assert.equal(deletes, 1);
  } finally {
    await proxy.close();
    target.closeAllConnections();
    await new Promise((r) => target.close(r));
  }
});
test("fault proxies reject remote targets and foreign bucket identifiers", async () => {
  await assert.rejects(tcpFaultProxy("redis://example.test:6379"));
  await assert.rejects(
    storageFaultProxy("http://127.0.0.1:9000", "production"),
  );
});

test("native RESP authenticates/selects explicitly and reset deletes four owned keys", async () => {
  const commands = [];
  const target = createServer((socket) => {
    let buffer = "";
    socket.on("data", (data) => {
      buffer += String(data);
      // The narrow client waits for each response, so each complete command
      // here is isolated; fragmented writes are accumulated.
      const parts = buffer.split("\r\n");
      if (!parts[0].startsWith("*")) return;
      const size = Number(parts[0].slice(1));
      if (parts.length < size * 2 + 2) return;
      const command = Array.from({ length: size }, (_, i) => parts[i * 2 + 2]);
      commands.push(command);
      buffer = "";
      socket.write(command[0] === "DEL" ? ":4\r\n" : "+OK\r\n");
    });
  });
  target.listen(0, "127.0.0.1");
  await once(target, "listening");
  const id = "11111111-1111-4111-8111-111111111111";
  const keys = [
    `gb:n:c:${id}`,
    `gb:n:c:${id}:ep`,
    `gb:l:c:${id}`,
    `gb:n:c:${id}:delivery`,
  ];
  try {
    assert.equal(
      await deleteTopicKeys(
        `redis://default:synthetic@127.0.0.1:${target.address().port}/2`,
        keys,
      ),
      4,
    );
    assert.deepEqual(commands, [
      ["AUTH", "default", "synthetic"],
      ["SELECT", "2"],
      ["DEL", ...keys],
    ]);
    await assert.rejects(deleteTopicKeys("redis://example.test:6379", keys));
    await assert.rejects(
      deleteTopicKeys(`redis://127.0.0.1:${target.address().port}`, [
        ...keys.slice(0, 3),
        "foreign",
      ]),
    );
    assert.equal(commands.length, 3);
  } finally {
    await new Promise((r) => target.close(r));
  }
});

test("native RESP reads a voice channel's running seats, skipping run-out keys", async () => {
  const channel = "22222222-2222-4222-8222-222222222222";
  const [publisher, watcher] = [
    "33333333-3333-4333-8333-333333333333",
    "44444444-4444-4444-8444-444444444444",
  ];
  const seat = (n) => `gb:voice:seat:5555555${n}-5555-4555-8555-555555555555`;
  const record = (u, p) =>
    JSON.stringify({ id: "x", u, s: "y", c: channel, m: false, d: false, p });
  const bulk = (text) => `$${text.length}\r\n${text}\r\n`;
  const replies = new Map([
    [seat(1), bulk(record(publisher, ["a", "s"]))],
    // Its lease ran out after the index was read: no seat.
    [seat(2), "$-1\r\n"],
    [seat(3), bulk(record(watcher, ["a"]))],
  ]);
  const commands = [];
  let refuse = false;
  const target = createServer((socket) => {
    let buffer = "";
    socket.on("data", (data) => {
      buffer += String(data);
      const parts = buffer.split("\r\n");
      if (!parts[0].startsWith("*")) return;
      const size = Number(parts[0].slice(1));
      if (parts.length < size * 2 + 2) return;
      const command = Array.from({ length: size }, (_, i) => parts[i * 2 + 2]);
      commands.push(command);
      buffer = "";
      if (refuse) socket.write("-ERR private detail\r\n");
      else if (command[0] === "ZRANGE") {
        const reply = `*3\r\n${[1, 2, 3].map((n) => bulk(seat(n))).join("")}`;
        // A reply split across reads is read whole.
        socket.write(reply.slice(0, 20));
        setTimeout(() => socket.write(reply.slice(20)), 0);
      } else socket.write(replies.get(command[1]));
    });
  });
  target.listen(0, "127.0.0.1");
  await once(target, "listening");
  const url = `redis://127.0.0.1:${target.address().port}`;
  try {
    assert.deepEqual(await voiceSeats(url, channel), [
      { u: publisher, live: true },
      { u: watcher, live: false },
    ]);
    assert.deepEqual(commands, [
      ["ZRANGE", `gb:voice:channel:${channel}`, "0", "-1"],
      ["GET", seat(1)],
      ["GET", seat(2)],
      ["GET", seat(3)],
    ]);
    refuse = true;
    await assert.rejects(voiceSeats(url, channel), {
      message: "Owned Redis command rejected",
    });
    await assert.rejects(voiceSeats("redis://example.test:6379", channel));
    await assert.rejects(voiceSeats(url, "*"));
    assert.equal(commands.length, 5);
  } finally {
    await new Promise((r) => target.close(r));
  }
});

test("native RESP ends a reply that never completes with a fixed code", async () => {
  // The reply keeps arriving, one byte per write, and never ends: the
  // connection is never idle, so only a deadline on the whole command ends it.
  const sockets = new Set();
  let trickle;
  const target = createServer((socket) => {
    sockets.add(socket);
    socket.on("error", () => {});
    socket.once("data", () => {
      socket.write("*1\r\n$100000\r\n");
      trickle = setInterval(() => socket.write("x"), 100);
    });
  });
  target.listen(0, "127.0.0.1");
  await once(target, "listening");
  try {
    await assert.rejects(
      voiceSeats(
        `redis://127.0.0.1:${target.address().port}`,
        "22222222-2222-4222-8222-222222222222",
      ),
      { message: "Owned Redis command timed out" },
    );
  } finally {
    clearInterval(trickle);
    for (const socket of sockets) socket.destroy();
    await new Promise((r) => target.close(r));
  }
});
