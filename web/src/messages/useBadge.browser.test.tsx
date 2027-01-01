// Every unread badge against its rule, read straight off the rows, and how
// often badges draw (GEL-1038).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Profiler } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render } from "vitest-browser-react";

import { takeStamp } from "../auth/scope.ts";
import { signIn } from "../auth/session.testing.ts";
import { useSession } from "../auth/store.ts";
import { friendKeys } from "../friends/queries.ts";
import { operatorInboxKey } from "../operatorMessages/queries.ts";
import { badgeOf, sumBadges, type Badge } from "./notifyLevel.ts";
import { readKey, useMarkRead, type ReadState } from "./readState.ts";
import { fakeRead } from "./readState.testing.ts";
import {
  titleWith,
  unreadMark,
  useUnreadIndicators,
} from "./unreadIndicators.ts";
import { useBadge, type BadgeScope } from "./useBadge.ts";

const title = document.title;
const appBadge = vi.fn(() => Promise.resolve());
let client: QueryClient;

beforeEach(() => {
  signIn("lena", "Lena");
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  Object.defineProperty(navigator, "setAppBadge", {
    configurable: true,
    value: appBadge,
  });
  Object.defineProperty(navigator, "clearAppBadge", {
    configurable: true,
    value: () => appBadge(...([0] as unknown as [])),
  });
  client = new QueryClient({
    defaultOptions: { queries: { staleTime: Infinity, retry: false } },
  });
  const stamp = takeStamp()!;
  client.setQueryData(operatorInboxKey(stamp), { unread: 2, messages: [] });
  client.setQueryData(friendKeys.requests(stamp.userId, stamp.generation), {
    incoming: [],
    outgoing: [],
  });
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  Reflect.deleteProperty(navigator, "setAppBadge");
  Reflect.deleteProperty(navigator, "clearAppBadge");
  useSession.setState({ status: "unknown", user: null });
  document.title = title;
});

const show = (rows: ReadState[]) =>
  client.setQueryData(readKey(takeStamp()!), rows);

/** The conversation being read, as an open chat at its end says it. */
function Reading({ channel }: { channel: string }) {
  useMarkRead(channel, undefined, true, true);
  return null;
}
function Shown({ name, scope }: { name: string; scope: BadgeScope }) {
  const { count, dot } = useBadge(scope);
  return <output data-badge={name}>{`${count} ${dot}`}</output>;
}
function Outside() {
  useUnreadIndicators();
  return null;
}

/** Repeats itself for a seed. */
function randomFrom(seed: number) {
  let state = seed;
  return (below: number) => {
    state = (state * 1_103_515_245 + 12_345) % 2_147_483_648;
    return Math.floor((state / 2_147_483_648) * below);
  };
}

const SERVERS = ["s0", "s1", "s2", "s3"];
const DMS = ["d0", "d1", "d2"];
const FORUM = "s0-forum";
const CHANNELS = SERVERS.flatMap((s) => [0, 1, 2].map((n) => `${s}-c${n}`));
const POSTS = ["p0", "p1", "p2"];

function randomRows(random: (below: number) => number): ReadState[] {
  const hour = 3_600_000;
  const settings = (): Partial<ReadState> => ({
    unread_count: random(3) * random(60),
    mention_count: random(3) === 0 ? random(5) : 0,
    level: (["all", "all", "mentions", "none"] as const)[random(4)],
    muted: random(3) === 0,
    // Until turned back on, running, or over.
    muted_until: [
      null,
      new Date(Date.now() + hour).toISOString(),
      new Date(Date.now() - hour).toISOString(),
    ][random(3)],
  });
  const some = <T,>(all: T[]) => all.filter(() => random(5) > 0);
  return [
    ...some(CHANNELS).map((channel_id) =>
      fakeRead({
        channel_id,
        server_id: channel_id.slice(0, 2),
        ...settings(),
      }),
    ),
    ...some(DMS).map((channel_id) =>
      fakeRead({ channel_id, server_id: null, ...settings() }),
    ),
    ...some(POSTS).map((channel_id) =>
      fakeRead({
        channel_id,
        server_id: "s0",
        forum_id: FORUM,
        following: true,
        ...settings(),
      }),
    ),
  ].sort(() => random(2) - 0.5);
}

/** Each badge with the rows that count for it. */
const BADGES: Record<string, [BadgeScope, (row: ReadState) => boolean]> = {
  dms: [{ dms: true }, (row) => row.server_id === null],
  "dms without d1": [
    { dms: true, except: new Set(["d1"]) },
    (row) => row.server_id === null && row.channel_id !== "d1",
  ],
  folder: [
    { serverIds: new Set(["s0", "s2", "gone"]) },
    (row) => row.server_id === "s0" || row.server_id === "s2",
  ],
  "empty folder": [{ serverIds: new Set() }, () => false],
  "unknown server": [{ serverId: "gone" }, () => false],
  nothing: [{}, () => false],
  ...Object.fromEntries(
    SERVERS.map((id) => [
      id,
      [{ serverId: id }, (row: ReadState) => row.server_id === id],
    ]),
  ),
  ...Object.fromEntries(
    [...CHANNELS, ...DMS, ...POSTS, FORUM].map((id) => [
      id,
      [
        { channelId: id, dms: DMS.includes(id) },
        (row: ReadState) => row.channel_id === id || row.forum_id === id,
      ],
    ]),
  ),
};

it("shows every badge, the tab title and the app's badge by their rules, in any read state", async () => {
  const random = randomFrom(1038);
  const tree = (reading: string) => (
    <QueryClientProvider client={client}>
      <Reading channel={reading} />
      <Outside />
      {Object.entries(BADGES).map(([name, [scope]]) => (
        <Shown key={name} name={name} scope={scope} />
      ))}
    </QueryClientProvider>
  );
  show([]);
  const screen = await render(tree("s0-c0"));
  const all = [...CHANNELS, ...DMS, ...POSTS];
  let rows: ReadState[] = [];
  for (let round = 0; round < 60; round++) {
    // A new snapshot, or one changed row of the last, as an event brings it.
    const next = randomRows(random);
    const changed = new Map(next.map((row) => [row.channel_id, row]));
    const one = rows[random(rows.length)]?.channel_id;
    rows =
      round % 2 === 0
        ? next
        : rows.map((row) =>
            row.channel_id === one ? (changed.get(one) ?? row) : row,
          );
    const reading = all[random(all.length)]!;
    show(rows);
    await screen.rerender(tree(reading));
    const now = Date.now();
    const text = ({ count, dot }: Badge) => `${count} ${dot}`;
    const wanted = Object.fromEntries(
      Object.entries(BADGES).map(([name, [scope, counts]]) => {
        const badge = sumBadges(
          rows.filter(counts).map((row) => badgeOf(row, reading, now)),
        );
        // The operators' two unread messages.
        const official = scope.dms && !scope.channelId ? 2 : 0;
        return [name, text({ ...badge, count: badge.count + official })];
      }),
    );
    await expect
      .poll(() =>
        Object.fromEntries(
          [...document.querySelectorAll<HTMLElement>("[data-badge]")].map(
            (shown) => [shown.dataset.badge, shown.textContent],
          ),
        ),
      )
      .toEqual(wanted);
    const mark = unreadMark(rows, reading, now);
    await expect
      .poll(() => document.title)
      .toBe(titleWith(null, { count: mark.count + 2, any: true }));
    expect(appBadge).toHaveBeenLastCalledWith(mark.count + 2);
  }
});

it("shows a badge again once its mute has run out", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] });
  show([
    fakeRead({
      unread_count: 1,
      muted: true,
      muted_until: new Date(Date.now() + 45_000).toISOString(),
    }),
  ]);
  const { container } = await render(
    <QueryClientProvider client={client}>
      <Shown name="s1" scope={{ serverId: "s1" }} />
    </QueryClientProvider>,
  );
  await expect.poll(() => container.textContent).toBe("0 false");
  await vi.advanceTimersByTimeAsync(30_000);
  expect(container.textContent).toBe("0 false");
  await vi.advanceTimersByTimeAsync(30_000);
  await expect.poll(() => container.textContent).toBe("0 true");
});

it("draws a badge only when the conversation being read changes", async () => {
  show([fakeRead({ unread_count: 1 })]);
  const draws = vi.fn();
  const { container } = await render(
    <QueryClientProvider client={client}>
      <Profiler id="badge" onRender={draws}>
        <Shown name="c1" scope={{ channelId: "c1" }} />
      </Profiler>
      <Reading channel="c1" />
    </QueryClientProvider>,
  );
  await expect.poll(() => container.textContent).toBe("0 false");
  draws.mockClear();
  // The pane says again that c1 is being read.
  for (let i = 0; i < 5; i++) {
    window.dispatchEvent(new Event("focus"));
    // Each on its own: draws of one turn are one draw.
    await new Promise(requestAnimationFrame);
  }
  vi.mocked(document.hasFocus).mockReturnValue(false);
  window.dispatchEvent(new Event("blur"));
  await expect.poll(() => container.textContent).toBe("0 true");
  expect(draws).toHaveBeenCalledTimes(1);
});
