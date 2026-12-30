import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Member } from "../servers/types.ts";
import type { VoiceFlags } from "./roster.ts";

const fixture = vi.hoisted(() => ({
  voice: {} as Record<string, unknown>,
  byServer: {} as Record<string, Record<string, VoiceFlags>>,
  watches: {} as Record<
    string,
    Record<string, Record<string, readonly string[]>>
  >,
}));
vi.mock("./session.ts", () => ({
  useVoice: (select: (state: unknown) => unknown) => select(fixture.voice),
}));
vi.mock("./roster.ts", () => ({
  EMPTY_OCCUPANCY: {},
  EMPTY_WATCHES: {},
  useVoiceRoster: (select: (state: unknown) => unknown) =>
    select({
      byServer: fixture.byServer,
      watches: fixture.watches,
      calls: {},
    }),
}));
vi.mock("../auth/store.ts", () => ({
  useSession: (select: (state: unknown) => unknown) =>
    select({ user: { id: "lena", name: "Lena", avatar_url: null } }),
}));
import { LiveWatchCount, WatcherLists } from "./LiveWatchers.tsx";
import { useLiveWatchers } from "./useLiveWatchers.ts";
import { fakeMember } from "../servers/fixtures.testing.ts";

const member = (user_id: string, name: string): Member =>
  fakeMember(user_id, name, { joined_at: "" }) as Member;
const members = [
  member("lena", "Lena"),
  member("jonas", "Jonas"),
  member("mira", "Mira"),
  member("tom", "Tom"),
  member("ada", "Ada"),
];
const flags = (channelId: string): VoiceFlags => ({
  channelId,
  muted: false,
  deafened: false,
});

beforeEach(() => {
  fixture.voice = {
    status: "joined",
    serverId: "home",
    channelId: "sofa",
    sourceSubscriptions: {},
  };
  fixture.byServer = {
    home: {
      jonas: flags("sofa"),
      tom: flags("sofa"),
      mira: flags("sofa"),
      ada: flags("sofa"),
      // In another room: never in the lists.
      bob: flags("kino"),
    },
  };
  fixture.watches = { home: { sofa: { tom: ["jonas"], mira: ["jonas"] } } };
});

/** What a hook gives in a render. */
function hooked<T>(hook: () => T): T {
  let out: T | undefined;
  const probe = () => {
    out = hook();
    return null;
  };
  renderToStaticMarkup(createElement(probe));
  return out as T;
}

const count = (owner: string) =>
  renderToStaticMarkup(
    <LiveWatchCount
      serverId="home"
      channelId="sofa"
      owner={owner}
      members={members}
    />,
  );

describe("who watches a Live", () => {
  it("splits the channel's people by name, the owner and other rooms left out", () => {
    const list = hooked(() =>
      useLiveWatchers({
        serverId: "home",
        channelId: "sofa",
        owner: "jonas",
        members,
      }),
    );
    expect(list.watching.map((person) => person.name)).toEqual(["Mira", "Tom"]);
    // The own join counts before the roster's echo, as "(du)"; the avatar
    // keeps the plain name.
    expect(list.notWatching.map((person) => person.label)).toEqual([
      "Ada",
      "Lena (du)",
    ]);
    expect(list.notWatching.map((person) => person.name)).toEqual([
      "Ada",
      "Lena",
    ]);
  });

  it("counts the own watch from the local state, not the gateway's echo", () => {
    fixture.voice.sourceSubscriptions = { jonas: { s: true } };
    const list = hooked(() =>
      useLiveWatchers({
        serverId: "home",
        channelId: "sofa",
        owner: "jonas",
        members,
      }),
    );
    expect(list.watching.map((person) => person.id)).toContain("lena");
  });

  it("names the count's button by how many watch, from nobody up", () => {
    expect(count("jonas")).toContain(
      'aria-label="2 schauen zu – Liste anzeigen"',
    );
    expect(count("jonas")).toContain("<span>2</span>");
    fixture.watches = { home: { sofa: { tom: ["jonas"] } } };
    expect(count("jonas")).toContain(
      'aria-label="1 schaut zu – Liste anzeigen"',
    );
    fixture.watches = {};
    expect(count("jonas")).toContain(
      'aria-label="Niemand schaut zu – Liste anzeigen"',
    );
    expect(count("jonas")).toContain("<span>0</span>");
    // Closed until pressed.
    expect(count("jonas")).toContain('aria-expanded="false"');
    expect(count("jonas")).not.toContain("data-popover");
  });
});

describe("the watchers' list", () => {
  const person = (name: string) => ({
    id: name.toLowerCase(),
    name,
    label: name,
    url: null,
  });
  const list = (watching: string[], notWatching: string[]) =>
    renderToStaticMarkup(
      <WatcherLists
        list={{
          watching: watching.map(person),
          notWatching: notWatching.map(person),
        }}
      />,
    );

  it("lists who watches, and the others of the channel apart", () => {
    expect(list(["Mira", "Tom"], ["Ada"])).toMatch(
      /Mira<\/span>.*Tom<\/span>.*<h3>Im Kanal, schaut nicht zu<\/h3>.*Ada/,
    );
  });

  it("has no second part when everyone watches", () => {
    expect(list(["Mira", "Tom"], [])).not.toContain("<h3>");
  });
});
