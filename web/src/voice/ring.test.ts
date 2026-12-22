import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { ServerDetail } from "../servers/types.ts";
import { createRings, RING_MS, useRings, type RingDeps } from "./ring.ts";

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
  elsewhere: false,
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
    ["the desktop app announces it", { elsewhere: true }, false, false],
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
