import { afterEach, describe, expect, it } from "vitest";

import type { CallEntry, SigEvent } from "../ws/protocol.ts";
import {
  EMPTY_LIVE,
  EMPTY_OCCUPANCY,
  EMPTY_WATCHES,
  VOICE_ICON_SLOT_PX,
  applyLiveStart,
  applyVoiceJoin,
  applyVoiceLeave,
  applyVoiceMute,
  applyVoiceDeafen,
  applyVoiceSig,
  applyVoiceSnap,
  applyVoiceStatus,
  isLiveIn,
  liveIn,
  resetVoiceRoster,
  useVoiceRoster,
  voiceOf,
} from "./roster.ts";

afterEach(() => {
  resetVoiceRoster();
});

describe("voice roster", () => {
  it("tracks join/leave/mute/deafen without regrouping members", () => {
    applyVoiceJoin("s1", "u1", "voice");
    expect(voiceOf(useVoiceRoster.getState().byServer, "s1", "u1")).toEqual({
      channelId: "voice",
      muted: false,
      deafened: false,
      modMuted: false,
      modDeafened: false,
      camera: false,
    });
    applyVoiceMute("s1", "u1", true);
    expect(voiceOf(useVoiceRoster.getState().byServer, "s1", "u1")?.muted).toBe(
      true,
    );
    applyVoiceDeafen("s1", "u1", true);
    expect(voiceOf(useVoiceRoster.getState().byServer, "s1", "u1")).toEqual({
      channelId: "voice",
      muted: true,
      deafened: true,
      modMuted: false,
      modDeafened: false,
      camera: false,
    });
    applyVoiceLeave("s1", "u1");
    expect(voiceOf(useVoiceRoster.getState().byServer, "s1", "u1")).toBeNull();
    expect(VOICE_ICON_SLOT_PX).toBe(32);
  });

  it("tracks several people live in one channel, in the order they started", () => {
    const people = () => liveIn(useVoiceRoster.getState().live, "s1", "voice");
    const sig = (t: "p" | "u", u: string, k: "s" | "sa" | "v") =>
      applyVoiceSig({ op: "sig", t, s: "s1", c: "voice", u, k });
    sig("p", "u1", "s");
    sig("p", "u2", "s");
    sig("p", "u3", "s");
    // Neither its sound nor a camera is a Live of its own.
    sig("p", "u4", "sa");
    sig("p", "u4", "v");
    expect(people()).toEqual(["u1", "u2", "u3"]);
    sig("u", "u1", "s");
    expect(people()).toEqual(["u2", "u3"]);
    sig("u", "u3", "s");
    expect(people()).toEqual(["u2"]);
    expect(isLiveIn(useVoiceRoster.getState().live.s1!, "u2")).toBe(true);
    expect(isLiveIn(useVoiceRoster.getState().live.s1!, "u1")).toBe(false);
  });

  it("clears live when the streamer leaves and restores it from a snap", () => {
    applyVoiceJoin("s1", "u1", "voice");
    applyLiveStart("s1", "voice", "u1", "s");
    applyVoiceLeave("s1", "u1");
    expect(liveIn(useVoiceRoster.getState().live, "s1", "voice")).toEqual([]);
    applyVoiceSnap("s1", [
      { u: "u2", c: "lounge", s: true },
      { u: "u3", c: "lounge", s: true },
      { u: "u4", c: "lounge" },
    ]);
    expect(liveIn(useVoiceRoster.getState().live, "s1", "lounge")).toEqual([
      "u2",
      "u3",
    ]);
  });

  it("knows since when someone is live from the snapshot on (GEL-222)", () => {
    const since = () =>
      useVoiceRoster.getState().live.s1?.voice?.u1?.since ?? null;
    const start = { op: "sig", t: "p", s: "s1", c: "voice", u: "u1", k: "s" };
    applyVoiceSig(start as SigEvent);
    expect(since()).toBeNull();
    applyVoiceSnap("s1", [{ u: "u1", c: "voice", s: true, ls: 1_000 }]);
    expect(since()).toBe(1_000);
    applyVoiceSig({ ...start, t: "u" } as SigEvent);
    applyVoiceSig(start as SigEvent);
    expect(since()).toBeNull();
  });

  it("keeps the order people went live in through a snapshot", () => {
    const people = () => liveIn(useVoiceRoster.getState().live, "s1", "voice");
    // u9 went live first, u1 after: a reconnect's snapshot lists by user id.
    applyVoiceSnap("s1", [
      { u: "u1", c: "voice", s: true, ls: 2_000 },
      { u: "u5", c: "voice" },
      { u: "u9", c: "voice", s: true, ls: 1_000 },
    ]);
    expect(people()).toEqual(["u9", "u1"]);
    // A Live that starts now goes behind them, and the next snapshot
    // keeps it there.
    applyVoiceSig({ op: "sig", t: "p", s: "s1", c: "voice", u: "u3", k: "s" });
    expect(people()).toEqual(["u9", "u1", "u3"]);
    applyVoiceSnap("s1", [
      { u: "u1", c: "voice", s: true, ls: 2_000 },
      { u: "u3", c: "voice", s: true, ls: 3_000 },
      { u: "u9", c: "voice", s: true, ls: 1_000 },
    ]);
    expect(people()).toEqual(["u9", "u1", "u3"]);
  });

  it("ends a Live in the channel a leave names", () => {
    applyVoiceJoin("s1", "u1", "a");
    applyLiveStart("s1", "a", "u1", "s");
    // Already seen in the next channel when the leave of the first arrives.
    applyVoiceJoin("s1", "u1", "b");
    applyVoiceSig({ op: "sig", t: "l", s: "s1", c: "a", u: "u1" });
    expect(liveIn(useVoiceRoster.getState().live, "s1", "a")).toEqual([]);
  });

  it("keeps someone where they are when another channel's leave comes", () => {
    // Live in b; a second device's seat in a leaves.
    applyVoiceJoin("s1", "u1", "b");
    applyLiveStart("s1", "b", "u1", "s");
    applyLiveStart("s1", "a", "u1", "s");
    applyVoiceSig({ op: "sig", t: "l", s: "s1", c: "a", u: "u1" });
    const state = useVoiceRoster.getState();
    expect(liveIn(state.live, "s1", "a")).toEqual([]);
    expect(liveIn(state.live, "s1", "b")).toEqual(["u1"]);
    expect(voiceOf(state.byServer, "s1", "u1")?.channelId).toBe("b");
    // Their own channel's leave still takes them out.
    applyVoiceSig({ op: "sig", t: "l", s: "s1", c: "b", u: "u1" });
    expect(liveIn(useVoiceRoster.getState().live, "s1", "b")).toEqual([]);
    expect(voiceOf(useVoiceRoster.getState().byServer, "s1", "u1")).toBeNull();
  });

  it("replaces occupancy on a snapshot so reconnects drop ghosts", () => {
    applyVoiceJoin("s1", "u-old", "voice");
    applyVoiceSnap("s1", [{ u: "u2", c: "lounge", m: true }]);
    expect(
      voiceOf(useVoiceRoster.getState().byServer, "s1", "u-old"),
    ).toBeNull();
    expect(voiceOf(useVoiceRoster.getState().byServer, "s1", "u2")).toEqual({
      channelId: "lounge",
      muted: true,
      deafened: false,
      modMuted: false,
      modDeafened: false,
      camera: false,
    });
    applyVoiceSig({
      op: "sig",
      t: "r",
      s: "s1",
      snap: [],
    });
    expect(useVoiceRoster.getState().byServer.s1).toEqual({});
  });

  it("keeps what a moderator set apart from the person's own choice (GEL-145)", () => {
    const flags = (u: string) =>
      voiceOf(useVoiceRoster.getState().byServer, "s1", u);
    applyVoiceSnap("s1", [
      { u: "u1", c: "voice", sm: true },
      { u: "u2", c: "voice", m: true, sd: true },
    ]);
    expect(flags("u1")).toMatchObject({ muted: false, modMuted: true });
    expect(flags("u2")).toMatchObject({
      muted: true,
      deafened: false,
      modMuted: false,
      modDeafened: true,
    });
    const sig = (t: "sm" | "sd", on: boolean) =>
      applyVoiceSig({ op: "sig", t, s: "s1", c: "voice", u: "u1", on });
    sig("sm", false);
    sig("sd", true);
    expect(flags("u1")).toMatchObject({
      muted: false,
      deafened: false,
      modMuted: false,
      modDeafened: true,
    });
    // Their own unmute lifts nothing a moderator set.
    applyVoiceSig({
      op: "sig",
      t: "d",
      s: "s1",
      c: "voice",
      u: "u1",
      on: false,
    });
    expect(flags("u1")?.modDeafened).toBe(true);
    // A join, also into another channel, says what holds.
    applyVoiceSig({
      op: "sig",
      t: "j",
      s: "s1",
      c: "other",
      u: "u1",
      sm: true,
    });
    expect(flags("u1")).toMatchObject({
      channelId: "other",
      modMuted: true,
      modDeafened: false,
      camera: false,
    });
  });

  it("knows whose camera is on, in the channel it is on in (GEL-165)", () => {
    const camera = (u: string) =>
      voiceOf(useVoiceRoster.getState().byServer, "s1", u)?.camera;
    const sig = (t: "j" | "p" | "u", c: string, u: string) =>
      applyVoiceSig({
        op: "sig",
        t,
        s: "s1",
        c,
        u,
        ...(t === "j" ? {} : { k: "v" as const }),
      });
    applyVoiceSnap("s1", [
      { u: "u1", c: "voice", v: true },
      { u: "u2", c: "voice", v: false },
    ]);
    expect([camera("u1"), camera("u2")]).toEqual([true, false]);
    // Another of their seats goes on or off elsewhere: not shown here.
    sig("p", "other", "u2");
    sig("u", "other", "u1");
    expect([camera("u1"), camera("u2")]).toEqual([true, false]);
    // A second device joins, then they move.
    sig("j", "voice", "u1");
    expect(camera("u1")).toBe(true);
    sig("j", "other", "u1");
    expect(camera("u1")).toBe(false);
    sig("p", "voice", "u2");
    expect(camera("u2")).toBe(true);
    applyVoiceSnap("s1", [{ u: "u2", c: "voice", v: false }]);
    expect(camera("u2")).toBe(false);
  });

  // A v0.24 server says nothing of cameras in its snapshots and sends one
  // after every change. Remove in v0.26.
  it("keeps the cameras it saw go on through a v0.24 server's snapshot", () => {
    const camera = (u: string) =>
      voiceOf(useVoiceRoster.getState().byServer, "s1", u)?.camera;
    applyVoiceSnap("s1", [
      { u: "u1", c: "voice" },
      { u: "u2", c: "voice" },
    ]);
    applyVoiceSig({ op: "sig", t: "p", s: "s1", c: "voice", u: "u1", k: "v" });
    applyVoiceSnap("s1", [
      { u: "u1", c: "voice" },
      { u: "u2", c: "voice", m: true },
    ]);
    expect([camera("u1"), camera("u2")]).toEqual([true, false]);
    applyVoiceSnap("s1", [{ u: "u1", c: "other" }]);
    expect(camera("u1")).toBe(false);
  });

  it("applies live sig frames, including join flags", () => {
    applyVoiceSig({
      op: "sig",
      t: "j",
      s: "s1",
      c: "voice",
      u: "u1",
      m: true,
    });
    expect(voiceOf(useVoiceRoster.getState().byServer, "s1", "u1")?.muted).toBe(
      true,
    );
    applyVoiceSig({
      op: "sig",
      t: "d",
      s: "s1",
      c: "voice",
      u: "u1",
      on: true,
    });
    expect(
      voiceOf(useVoiceRoster.getState().byServer, "s1", "u1")?.deafened,
    ).toBe(true);
    applyVoiceSig({
      op: "sig",
      t: "l",
      s: "s1",
      c: "voice",
      u: "u1",
    });
    expect(voiceOf(useVoiceRoster.getState().byServer, "s1", "u1")).toBeNull();
  });

  it("empty occupancy and live fallbacks stay referentially stable", () => {
    const occupancy =
      useVoiceRoster.getState().byServer.missing ?? EMPTY_OCCUPANCY;
    const live = useVoiceRoster.getState().live.missing ?? EMPTY_LIVE;
    expect(occupancy).toBe(EMPTY_OCCUPANCY);
    expect(live).toBe(EMPTY_LIVE);
    expect(occupancy).toBe(
      useVoiceRoster.getState().byServer.missing ?? EMPTY_OCCUPANCY,
    );
    expect(live).toBe(useVoiceRoster.getState().live.missing ?? EMPTY_LIVE);
  });

  it("replaces someone's watches with the set a w frame carries", () => {
    const watches = () =>
      useVoiceRoster.getState().watches.s1?.voice ?? EMPTY_WATCHES;
    const w = (u: string, owners?: string[]) =>
      applyVoiceSig({ op: "sig", t: "w", s: "s1", c: "voice", u, w: owners });
    w("u2", ["u1"]);
    w("u3", ["u1", "u4"]);
    expect(watches()).toEqual({ u2: ["u1"], u3: ["u1", "u4"] });
    w("u3", ["u4"]);
    expect(watches().u3).toEqual(["u4"]);
    w("u2", []);
    expect(watches().u2).toEqual([]);
    // A frame without a set means none.
    w("u3");
    expect(watches().u3).toEqual([]);
    // The same set again keeps the state.
    const before = useVoiceRoster.getState();
    w("u3", []);
    expect(useVoiceRoster.getState()).toBe(before);
  });

  it("drops a watcher's set when they leave or a snapshot lacks them", () => {
    applyVoiceJoin("s1", "u2", "voice");
    applyVoiceJoin("s1", "u3", "voice");
    applyVoiceSig({
      op: "sig",
      t: "w",
      s: "s1",
      c: "voice",
      u: "u2",
      w: ["u1"],
    });
    applyVoiceSig({
      op: "sig",
      t: "w",
      s: "s1",
      c: "voice",
      u: "u3",
      w: ["u1"],
    });
    applyVoiceSig({ op: "sig", t: "l", s: "s1", c: "voice", u: "u2" });
    expect(useVoiceRoster.getState().watches.s1).toEqual({
      voice: { u3: ["u1"] },
    });
    applyVoiceSig({
      op: "sig",
      t: "w",
      s: "s1",
      c: "voice",
      u: "u5",
      w: ["u1"],
    });
    applyVoiceSig({
      op: "sig",
      t: "r",
      s: "s1",
      snap: [{ u: "u3", c: "voice" }],
    });
    expect(useVoiceRoster.getState().watches.s1).toEqual({
      voice: { u3: ["u1"] },
    });
    resetVoiceRoster();
    expect(useVoiceRoster.getState().watches).toEqual({});
  });

  it("keeps watches when the leave is of a seat in another channel", () => {
    applyVoiceJoin("s1", "u2", "b");
    applyVoiceSig({ op: "sig", t: "w", s: "s1", c: "b", u: "u2", w: ["u1"] });
    applyVoiceSig({ op: "sig", t: "l", s: "s1", c: "a", u: "u2" });
    expect(useVoiceRoster.getState().watches.s1).toEqual({
      b: { u2: ["u1"] },
    });
  });

  it("keeps each room's watches apart for one person's seats in two rooms", () => {
    const w = (c: string, owners: string[]) =>
      applyVoiceSig({ op: "sig", t: "w", s: "s1", c, u: "x", w: owners });
    applyVoiceJoin("s1", "x", "one");
    w("one", ["a"]);
    // Another device's seat in a second room watches someone else there.
    applyVoiceJoin("s1", "x", "two");
    w("two", ["b"]);
    expect(useVoiceRoster.getState().watches.s1).toEqual({
      one: { x: ["a"] },
      two: { x: ["b"] },
    });
    // That seat leaves: only its room's set goes.
    applyVoiceSig({ op: "sig", t: "l", s: "s1", c: "two", u: "x" });
    expect(useVoiceRoster.getState().watches.s1).toEqual({ one: { x: ["a"] } });
  });

  it("drops the old room's watches on a move whose leave comes last", () => {
    applyVoiceJoin("s1", "x", "one");
    applyVoiceSig({ op: "sig", t: "w", s: "s1", c: "one", u: "x", w: ["a"] });
    applyVoiceSig({ op: "sig", t: "j", s: "s1", c: "two", u: "x" });
    applyVoiceSig({ op: "sig", t: "l", s: "s1", c: "one", u: "x" });
    expect(useVoiceRoster.getState().watches.s1).toEqual({});
    expect(useVoiceRoster.getState().byServer.s1?.x?.channelId).toBe("two");
  });
});

// GEL-162: what the server says about the call in an occupied channel.
describe("the calls of a server", () => {
  const snap = (calls?: CallEntry[], ...people: string[]) =>
    applyVoiceSig({
      op: "sig",
      t: "r",
      s: "s1",
      snap: people.map((u) => ({ u, c: "voice" })),
      calls,
    });
  const call = () => useVoiceRoster.getState().calls.s1?.voice;

  it("keep their start and status while people change, and end with the last", () => {
    snap([{ c: "voice", since: 5_000, status: "Raid 🎮" }], "u1");
    const first = call();
    expect(first).toMatchObject({ since: 5_000, status: "Raid 🎮" });
    applyVoiceJoin("s1", "u2", "voice");
    applyVoiceLeave("s1", "u1");
    snap([{ c: "voice", since: 5_000, status: "Raid 🎮" }], "u2");
    expect(call()).toEqual(first);
    applyVoiceJoin("s1", "u2", "elsewhere");
    expect(call()).toBeUndefined();
  });

  it("take a new status at once, and lose it again", () => {
    snap([{ c: "voice", since: 5_000 }], "u1");
    applyVoiceStatus({ op: "vst", s: "s1", c: "voice", text: "Pause" });
    expect(call()).toMatchObject({ since: 5_000, status: "Pause" });
    applyVoiceStatus({ op: "vst", s: "s1", c: "voice" });
    expect(call()).toMatchObject({ since: 5_000, status: null });
  });

  it("have no start when the server lost it", () => {
    snap([{ c: "voice", status: "Pause" }], "u1");
    expect(call()).toEqual({ since: null, startedAt: null, status: "Pause" });
  });

  it("are unknown on a v0.24 server", () => {
    snap(undefined, "u1");
    expect(useVoiceRoster.getState().calls.s1).toBeUndefined();
  });
});

// GEL-205
describe("seats in the room view", () => {
  const seat = (userId: string) =>
    useVoiceRoster.getState().byServer.s1?.[userId]?.seat;
  const sig = (t: "j" | "seat", u: string, c: string, at?: number) =>
    applyVoiceSig({ op: "sig", t, s: "s1", c, u, seat: at });

  it("come with a join and the snapshot, and change with a move", () => {
    sig("j", "u1", "voice", 2);
    expect(seat("u1")).toBe(2);
    sig("seat", "u1", "voice", 5);
    expect(seat("u1")).toBe(5);
    applyVoiceSnap("s1", [{ u: "u1", c: "voice", seat: 7 }]);
    expect(seat("u1")).toBe(7);
  });

  it("belong to their channel", () => {
    sig("j", "u1", "voice", 2);
    sig("seat", "u1", "elsewhere", 5);
    expect(seat("u1")).toBe(2);
    applyVoiceJoin("s1", "u1", "elsewhere");
    expect(seat("u1")).toBeUndefined();
  });

  it("are unknown on a v0.24 server", () => {
    sig("j", "u1", "voice", 2);
    applyVoiceSnap("s1", [{ u: "u1", c: "voice" }]);
    expect(seat("u1")).toBeUndefined();
  });
});
