import { describe, expect, it } from "vitest";

import {
  decode,
  encode,
  nextCursor,
  resumeFrame,
  topicKey,
} from "./protocol.ts";

describe("ws protocol", () => {
  it("decodes presence and typing without treating them as chat events", () => {
    expect(decode('{"op":"p","s":"srv","u":"u1","st":"o"}')).toEqual({
      op: "p",
      s: "srv",
      u: "u1",
      st: "o",
    });
    expect(decode('{"op":"y","s":"srv","c":"ch","u":"u1","on":true}')).toEqual({
      op: "y",
      s: "srv",
      c: "ch",
      u: "u1",
      on: true,
    });
    expect(encode({ op: "p", st: "i" })).toBe('{"op":"p","st":"i"}');
    expect(encode({ op: "y", s: "srv", c: "ch", on: true })).toBe(
      '{"op":"y","s":"srv","c":"ch","on":true}',
    );
  });

  it("decodes chat and signaling on separate ops", () => {
    const event = decode(
      '{"op":"e","t":"c","s":"srv","c":"ch","n":3,"i":"m1","d":{"b":"hi"}}',
    );
    expect(event).toEqual({
      op: "e",
      t: "c",
      s: "srv",
      c: "ch",
      n: 3,
      i: "m1",
      d: { b: "hi" },
    });
    const sig = decode('{"op":"sig","t":"j","s":"srv","c":"voice","u":"u1"}');
    expect(sig).toEqual({
      op: "sig",
      t: "j",
      s: "srv",
      c: "voice",
      u: "u1",
    });
    expect(
      decode('{"op":"sig","t":"m","s":"srv","c":"voice","u":"u1","on":true}'),
    ).toEqual({
      op: "sig",
      t: "m",
      s: "srv",
      c: "voice",
      u: "u1",
      on: true,
    });
    expect(
      decode(
        '{"op":"sig","t":"r","s":"srv","snap":[{"u":"u1","c":"voice","m":true}]}',
      ),
    ).toEqual({
      op: "sig",
      t: "r",
      s: "srv",
      snap: [{ u: "u1", c: "voice", m: true }],
    });
    expect(decode('{"op":"lk","t":"offer"}')).toBeNull();
    expect(decode("not-json")).toBeNull();
  });

  it("accepts the account's language frame", () => {
    expect(decode('{"op":"lc","l":"en"}')).toEqual({ op: "lc", l: "en" });
    expect(decode('{"op":"tf","f":"h12"}')).toEqual({ op: "tf", f: "h12" });
  });

  it("accepts the manual presence frame (#590)", () => {
    expect(decode('{"op":"pm","m":"dnd","u":"2026-11-15T18:30:00Z"}')).toEqual({
      op: "pm",
      m: "dnd",
      u: "2026-11-15T18:30:00Z",
    });
    expect(decode('{"op":"pm","m":"auto"}')).toEqual({ op: "pm", m: "auto" });
  });

  it("shows do not disturb, and a status it does not know as online", () => {
    expect(decode('{"op":"p","s":"srv","u":"ada","st":"d"}')).toEqual({
      op: "p",
      s: "srv",
      u: "ada",
      st: "d",
    });
    // A newer server's letter: connected all the same.
    expect(decode('{"op":"p","s":"srv","u":"ada","st":"z"}')).toEqual({
      op: "p",
      s: "srv",
      u: "ada",
      st: "o",
    });
    expect(
      decode(
        '{"op":"p","s":"srv","snap":[{"u":"a","st":"d"},{"u":"b","st":"q"}]}',
      ),
    ).toEqual({
      op: "p",
      s: "srv",
      snap: [
        { u: "a", st: "d" },
        { u: "b", st: "o" },
      ],
    });
  });

  it("accepts the directory's account frames", () => {
    expect(decode('{"op":"jn","s":"srv"}')).toEqual({ op: "jn", s: "srv" });
    expect(decode('{"op":"jq","s":"srv","n":3}')).toEqual({
      op: "jq",
      s: "srv",
      n: 3,
    });
  });

  it("accepts the reports' account frames (GEL-136)", () => {
    expect(decode('{"op":"fl","s":"srv","n":2}')).toEqual({
      op: "fl",
      s: "srv",
      n: 2,
    });
    expect(decode('{"op":"rh","n":{"id":"n1"}}')).toEqual({
      op: "rh",
      n: { id: "n1" },
    });
  });

  it("resumes with last seq and drops duplicates", () => {
    expect(resumeFrame({ s: "srv", c: "ch" }, 9)).toEqual({
      op: "s",
      s: "srv",
      c: "ch",
      n: 9,
    });
    expect(resumeFrame({ s: "srv" }, undefined)).toEqual({
      op: "s",
      s: "srv",
    });
    expect(topicKey({ s: "srv", c: "ch" })).toBe("c:ch");
    expect(nextCursor(5, 5)).toEqual({ accept: false, cursor: 5 });
    expect(nextCursor(5, 6)).toEqual({ accept: true, cursor: 6 });
    expect(nextCursor(undefined, 1)).toEqual({ accept: true, cursor: 1 });
  });

  it("passes on the account frames and errors the client acts on", () => {
    // Each of these reaches a handler in client.ts; a dropped one means a
    // blocked server, a read on another device or a new friend request
    // never shows.
    for (const frame of [
      { op: "err", e: "server_blocked", s: "srv" },
      { op: "ns" },
      // How messages are shown changed (GEL-244).
      { op: "ds" },
      {
        op: "rd",
        d: [
          {
            channel_id: "ch",
            server_id: "srv",
            read_message_id: "m9",
            read_at: "2026-11-27T12:00:00Z",
            unread_count: 0,
            mention_count: 0,
          },
        ],
      },
      { op: "fr" },
      { op: "mr" },
      { op: "bl" },
      // The viewer's nicknames changed (GEL-313).
      { op: "nn" },
      // Who may send the account requests changed (GEL-320).
      { op: "pv" },
      // The account's themes changed on some device (GEL-220).
      { op: "th", n: 7 },
      // The account arranged its servers anew (GEL-189, GEL-192).
      { op: "so" },
      // A scheduled message was added, sent or failed (GEL-96).
      { op: "sc" },
      { op: "nf", front: ["ch"], native: true },
      // A DM peer's new profile (GEL-278).
      {
        op: "pf",
        p: {
          user_id: "u2",
          name: "Bea",
          username: "bea",
          avatar_url: null,
          status_text: null,
          accent_color: "#ff8800",
          avatar_decoration: null,
        },
      },
      // The operator's notice changed (GEL-308).
      { op: "nt" },
      // What waits for the operators changed (GEL-172).
      { op: "oc" },
      // An official message from the operators, or their read state
      // (GEL-191).
      { op: "om" },
      {
        op: "om",
        m: { id: "m1", content: "Hallo", created_at: "2026-12-16T10:00:00Z" },
      },
      // Someone reacted to one of the account's messages (GEL-231).
      {
        op: "rx",
        message: "m1",
        channel: "dm1",
        emoji: "👍",
        from: { id: "u2", name: "Ada", avatar_url: null },
        others: 0,
        excerpt: "Hallo",
        at: "2026-12-17T10:00:00Z",
      },
      // Someone rings the account into a voice channel (GEL-202), and it
      // answered on some device.
      {
        op: "rg",
        s: "srv",
        c: "voice",
        n: {
          id: "r1",
          at: "2026-12-20T10:00:00Z",
          u: { id: "u2", name: "Ada", avatar_url: null },
        },
      },
      { op: "rg", s: "srv", c: "voice" },
      // Someone calls in a conversation (GEL-322), the ring is over, and how
      // the account's own call rings.
      {
        op: "cr",
        c: "dm1",
        n: {
          id: "r2",
          at: "2026-12-22T10:00:00Z",
          u: { id: "u2", name: "Ada", avatar_url: null },
        },
      },
      { op: "cr", c: "dm1" },
      { op: "cs", c: "dm1", left: 30_000, people: { u2: "ringing" } },
      // An event the account is going to begins (GEL-280).
      { op: "ev", n: { id: "n1", k: "started", event: "e1" } },
      // A message of the conversation was pinned (GEL-116).
      { op: "pin", s: "srv", c: "ch", m: "m1", on: true },
      // The call moved to another device of the account (GEL-304).
      { op: "vm", s: "srv", c: "voice" },
    ])
      expect(decode(JSON.stringify(frame)), frame.op).toEqual(frame);
  });

  it("accepts the frames about forum posts (GEL-272)", () => {
    for (const frame of [
      { op: "po", s: "s1", c: "f1", p: "p1" },
      { op: "po", s: "s1", c: "f1", p: "p1", x: true },
      { op: "fp" },
      {
        op: "mp",
        s: "s1",
        c: "f1",
        t: "Wie viele Karten?",
        d: { id: "m1" },
        p: true,
      },
    ])
      expect(decode(JSON.stringify(frame))).toEqual(frame);
  });

  // What lets a newer server send its new frames, as `rg` was (GEL-202).
  it("skips a frame of a newer server", () => {
    const frame = { op: "newer", s: "srv", c: "voice", n: { id: "r1" } };
    expect(decode(JSON.stringify(frame))).toBeNull();
  });

  it("keeps away and offline apart from online", () => {
    for (const st of ["i", "x"])
      expect(decode(`{"op":"p","s":"srv","u":"ada","st":"${st}"}`)).toEqual({
        op: "p",
        s: "srv",
        u: "ada",
        st,
      });
  });

  it("keys each server's topic apart from every other topic", () => {
    const keys = [
      topicKey({ s: "a" }),
      topicKey({ s: "b" }),
      topicKey({ s: "a", c: "ch" }),
    ];
    expect(new Set(keys).size, JSON.stringify(keys)).toBe(3);
  });
});
