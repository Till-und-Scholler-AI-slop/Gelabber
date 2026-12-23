import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { ServerDetail } from "../servers/types.ts";
import {
  CALL_SOUND_MS,
  createRings,
  RING_MS,
  useRings,
  type RingDeps,
} from "./ring.ts";

const server = {
  id: "srv",
  name: "Runde",
  channels: [
    { id: "lounge", name: "Lounge", kind: "voice" },
    { id: "bar", name: "Bar", kind: "voice" },
  ],
  members: [
    {
      user_id: "ada",
      name: "Ada",
      avatar_url: null,
      server_avatar_url: "/api/server-avatars/srv/ada/f",
    },
  ],
} as unknown as ServerDetail;

const ada = { id: "ada", name: "Ada", avatar_url: null };
const ring = (id: string, extra: object = {}, c = "lounge") => ({
  op: "rg" as const,
  s: "srv",
  c,
  n: { id, at: "2026-12-20T10:00:00Z", u: ada, ...extra },
});
const over = { op: "rg" as const, s: "srv", c: "lounge" };

/** What the window and the switches say; each test changes what it is
 * about. */
const window = {
  desktop: true,
  hidden: true,
  focused: false,
  mobile: false,
  deafened: false,
  hideContent: false,
  elsewhere: null as "viewed" | "native" | null,
};

function setup(device: Partial<typeof window> = {}) {
  const { elsewhere, ...shown } = { ...window, ...device };
  const deps = {
    me: "me",
    server: vi.fn(() => Promise.resolve(server)),
    inside: vi.fn<RingDeps["inside"]>(() => null),
    device: () => ({ ...shown, announcedElsewhere: () => elsewhere }),
    holds: () => true,
    notify: vi.fn<RingDeps["notify"]>(),
    withdraw: vi.fn(),
    sound: vi.fn(),
    join: vi.fn(),
    answer: vi.fn(),
    conversation: vi.fn<RingDeps["conversation"]>(() =>
      Promise.resolve({ kind: "dm", name: "Ada" }),
    ),
    accept: vi.fn<RingDeps["accept"]>((_, taken) => taken()),
    decline: vi.fn(),
  } satisfies RingDeps;
  return { deps, rings: createRings(deps) };
}

const notices = () =>
  useRings
    .getState()
    .rings.map((row) => `${row.from.name} → ${row.channelName}`);

beforeEach(() => {
  vi.useFakeTimers();
  useRings.setState({ rings: [] });
});
afterEach(() => vi.useRealTimers());

describe("a ring into a voice channel", () => {
  it("shows a notice for two minutes, with a system notification and one sound", async () => {
    const { deps, rings } = setup();
    await rings.handle(ring("r1"));
    expect(notices()).toEqual(["Ada → Lounge"]);
    // By the caller's picture in that server (GEL-94).
    expect(useRings.getState().rings[0]?.from.avatar_url).toBe(
      "/api/server-avatars/srv/ada/f",
    );
    expect(deps.sound).toHaveBeenCalledOnce();
    expect(deps.notify.mock.calls[0]?.[0]).toMatchObject({
      title: "Ada · Runde",
      body: "Ada holt dich in Lounge",
      // The push of the same ring names it so, and leads there too.
      messageId: "r1",
      createdAt: "2026-12-20T10:00:00Z",
      path: "/s/srv/c/lounge#ring",
    });

    vi.advanceTimersByTime(RING_MS - 1);
    expect(notices()).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(notices()).toEqual([]);
    expect(deps.withdraw).toHaveBeenCalledWith({
      user: "me",
      channelId: "lounge",
      messageId: "r1",
    });
    expect(deps.answer).not.toHaveBeenCalled();
  });

  it("only shows the notice on Do not disturb or with the server muted", async () => {
    const { deps, rings } = setup();
    await rings.handle(ring("r1", { q: true }));
    expect(notices()).toEqual(["Ada → Lounge"]);
    expect(deps.sound).not.toHaveBeenCalled();
    expect(deps.notify).not.toHaveBeenCalled();
  });

  it.each([
    ["in front", { hidden: false, focused: true }, true, false],
    ["notifications off", { desktop: false }, true, false],
    ["deafened", { deafened: true }, false, true],
    ["a phone in the background", { mobile: true }, false, true],
    [
      "the desktop app announces it",
      { elsewhere: "native" as const },
      false,
      false,
    ],
    ["shown in another window", { elsewhere: "viewed" as const }, false, false],
  ])("%s", async (_, device, sound, notification) => {
    const { deps, rings } = setup(device);
    await rings.handle(ring("r1"));
    expect(notices()).toHaveLength(1);
    expect(deps.sound).toHaveBeenCalledTimes(sound ? 1 : 0);
    expect(deps.notify).toHaveBeenCalledTimes(notification ? 1 : 0);
  });

  it("says who, not where, with the content hidden", async () => {
    const { deps, rings } = setup({ hideContent: true });
    await rings.handle(ring("r1"));
    expect(deps.notify.mock.calls[0]?.[0]).toMatchObject({
      title: "Ada holt dich in einen Sprachkanal",
      body: "",
    });
  });

  it("goes with either answer, and joins only with one", async () => {
    const { deps, rings } = setup();
    await rings.handle(ring("r1"));
    rings.answer(useRings.getState().rings[0]!, false);
    expect(notices()).toEqual([]);
    expect(deps.answer).toHaveBeenCalledExactlyOnceWith("lounge");
    expect(deps.join).not.toHaveBeenCalled();

    // A click on the system notification answers as "Beitreten" does.
    await rings.handle(ring("r2"));
    deps.notify.mock.lastCall?.[1]();
    expect(notices()).toEqual([]);
    expect(deps.answer).toHaveBeenCalledTimes(2);
    expect(deps.join).toHaveBeenCalledOnce();
  });

  it("goes once another device answered, also while its server loads", async () => {
    const { deps, rings } = setup();
    await rings.handle(ring("r1"));
    await rings.handle(ring("r2", {}, "bar"));
    await rings.handle(over);
    expect(notices()).toEqual(["Ada → Bar"]);
    expect(deps.answer).not.toHaveBeenCalled();

    const loading = rings.handle(ring("r3"));
    await rings.handle(over);
    await loading;
    expect(notices()).toEqual(["Ada → Bar"]);
  });

  it("goes when the user joins by another way, and says so from this device", async () => {
    const { deps, rings } = setup();
    await rings.handle(ring("r1"));
    rings.seated();
    expect(notices()).toHaveLength(1);

    deps.inside.mockReturnValue("elsewhere");
    rings.seated();
    expect(notices()).toEqual([]);
    expect(deps.answer).not.toHaveBeenCalled();

    deps.inside.mockReturnValue(null);
    await rings.handle(ring("r2"));
    deps.inside.mockReturnValue("here");
    rings.seated();
    expect(deps.answer).toHaveBeenCalledExactlyOnceWith("lounge");
  });

  it("leaves a malformed frame alone", async () => {
    const { rings } = setup();
    await rings.handle(ring("r1"));
    await rings.handle({ ...over, n: { id: "r2" } });
    await rings.handle({ ...over, n: null });
    expect(notices()).toEqual(["Ada → Lounge"]);
  });
});

// GEL-322: someone calls in a direct message or a group.
describe("a call in a conversation", () => {
  const call = (id: string, extra: object = {}) => ({
    op: "cr" as const,
    c: "dm-1",
    n: { id, at: "2026-12-20T10:00:00Z", u: ada, ...extra },
  });
  const callOver = { op: "cr" as const, c: "dm-1" };
  const card = () => useRings.getState().rings[0]!;

  it("rings for 30 seconds, with one system notification and the sound over and over", async () => {
    const { deps, rings } = setup();
    await rings.handleCall(call("r1"));
    expect(notices()).toEqual(["Ada → Ada"]);
    expect(deps.notify.mock.calls.map(([shown]) => shown)).toEqual([
      expect.objectContaining({
        title: "Ada ruft an",
        body: "",
        channelId: "dm-1",
        messageId: "r1",
        path: "/d/dm-1#ring",
      }),
    ]);
    expect(deps.sound).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(CALL_SOUND_MS);
    expect(deps.sound).toHaveBeenCalledTimes(2);

    vi.advanceTimersByTime(30_000 - CALL_SOUND_MS - 1);
    expect(notices()).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(notices()).toEqual([]);
    expect(deps.withdraw).toHaveBeenCalledWith({
      user: "me",
      channelId: "dm-1",
      messageId: "r1",
    });
    const sounds = deps.sound.mock.calls.length;
    vi.advanceTimersByTime(30_000);
    expect(deps.sound).toHaveBeenCalledTimes(sounds);
    // Nobody answered: the server ends the ring by itself.
    expect(deps.accept).not.toHaveBeenCalled();
    expect(deps.decline).not.toHaveBeenCalled();
  });

  it("names the group, and not with the content hidden", async () => {
    const group = { kind: "group" as const, name: "Wandern" };
    const { deps, rings } = setup();
    deps.conversation.mockResolvedValue(group);
    await rings.handleCall(call("r1"));
    expect(card()).toMatchObject({ serverName: "Wandern" });
    expect(deps.notify.mock.calls[0]?.[0]).toMatchObject({
      title: "Ada ruft an",
      body: "Wandern",
    });

    const hidden = setup({ hideContent: true });
    hidden.deps.conversation.mockResolvedValue(group);
    await hidden.rings.handleCall(call("r2"));
    expect(hidden.deps.notify.mock.calls[0]?.[0]).toMatchObject({
      title: "Ada ruft an",
      body: "",
    });
  });

  it("only shows the card on Do not disturb or with the conversation muted", async () => {
    const { deps, rings } = setup();
    await rings.handleCall(call("r1", { q: true }));
    vi.advanceTimersByTime(CALL_SOUND_MS);
    expect(notices()).toHaveLength(1);
    expect(deps.sound).not.toHaveBeenCalled();
    expect(deps.notify).not.toHaveBeenCalled();
  });

  it("rings beside another window, and leaves it to the desktop app", async () => {
    const viewed = setup({ elsewhere: "viewed" });
    await viewed.rings.handleCall(call("r1"));
    expect(viewed.deps.sound).toHaveBeenCalledOnce();
    expect(viewed.deps.notify).toHaveBeenCalledOnce();

    const native = setup({ elsewhere: "native" });
    await native.rings.handleCall(call("r2"));
    vi.advanceTimersByTime(CALL_SOUND_MS);
    expect(native.deps.sound).not.toHaveBeenCalled();
    expect(native.deps.notify).not.toHaveBeenCalled();
  });

  it("goes with „Ablehnen“, which the server hears", async () => {
    const { deps, rings } = setup();
    await rings.handleCall(call("r1"));
    rings.answer(card(), false);
    expect(notices()).toEqual([]);
    expect(deps.decline).toHaveBeenCalledExactlyOnceWith("dm-1");
    expect(deps.accept).not.toHaveBeenCalled();
    vi.advanceTimersByTime(CALL_SOUND_MS);
    expect(deps.sound).toHaveBeenCalledOnce();
  });

  it("stays, silent, while „Annehmen“ still asks something", async () => {
    const { deps, rings } = setup();
    let taken = () => {};
    deps.accept.mockImplementation((_, then) => {
      taken = then;
    });
    await rings.handleCall(call("r1"));
    // A click on the system notification answers as "Annehmen" does.
    deps.notify.mock.lastCall?.[1]();
    vi.advanceTimersByTime(CALL_SOUND_MS);
    expect(notices()).toHaveLength(1);
    expect(deps.sound).toHaveBeenCalledOnce();
    taken();
    expect(notices()).toEqual([]);
    expect(deps.decline).not.toHaveBeenCalled();
  });

  it("goes once another device answered or the caller hung up, also while it loads", async () => {
    const { deps, rings } = setup();
    await rings.handleCall(call("r1"));
    await rings.handleCall(callOver);
    expect(notices()).toEqual([]);

    const loading = rings.handleCall(call("r2"));
    await rings.handleCall(callOver);
    await loading;
    expect(notices()).toEqual([]);
    expect(deps.accept).not.toHaveBeenCalled();
    expect(deps.decline).not.toHaveBeenCalled();
  });

  it("goes when the user joins by another way, without an answer of its own", async () => {
    const { deps, rings } = setup();
    await rings.handleCall(call("r1"));
    deps.inside.mockReturnValue("here");
    rings.seated();
    expect(notices()).toEqual([]);
    // The server takes the join as the answer.
    expect(deps.answer).not.toHaveBeenCalled();
  });

  it("rings also when the conversation cannot be read", async () => {
    const { deps, rings } = setup();
    deps.conversation.mockRejectedValue(new Error("offline"));
    await rings.handleCall(call("r1"));
    expect(notices()).toEqual(["Ada → Ada"]);
  });
});
