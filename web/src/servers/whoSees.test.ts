// `membersWhoSee` keeps its answer for the channels open to everyone
// (GEL-1039): whatever changes who sees one must show at once, through the
// same updates of the cached server as in the app.
import { MutationObserver, QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { takeStamp } from "../auth/scope.ts";
import { login, resetSessionForTests } from "../auth/session.ts";
import { fakeUser } from "../auth/user.testing.ts";
import {
  fakeChannel,
  fakeMember,
  fakeRole,
  fakeServerDetail,
} from "./fixtures.testing.ts";
import {
  applyMemberJoined,
  applyMemberRemoved,
  deleteRoleOptions,
  serverKeys,
  setMemberRolesOptions,
  updateChannelOptions,
  updateRoleOptions,
} from "./queries.ts";
import { membersWhoSee, seesChannel } from "./roles.ts";
import type { ServerDetail } from "./types.ts";

const me = fakeUser("lena", "Lena", { email: "lena@test.invalid" });
const viewer = fakeRole("r-view", "Zuschauer", {
  permissions: ["view_channels"],
  position: 0,
});
const guests = fakeRole("r-guest", "Gäste", { permissions: [], position: 1 });
/** Who sees a channel does so through a role: "Alle Mitglieder" has not got
 * the flag. */
const server = fakeServerDetail({
  id: "s1",
  name: "Spieleabend",
  owner_id: "lena",
  role: "owner",
  member_permissions: ["send_messages"],
  roles: [viewer, guests],
  channels: [fakeChannel("allgemein"), fakeChannel("spiele")],
  members: [
    fakeMember("lena", "Lena", { role: "owner" }),
    fakeMember("jonas", "Jonas", { role_ids: ["r-view"] }),
    fakeMember("mira", "Mira", { role_ids: ["r-guest"] }),
  ],
});

let client: QueryClient;
let answer: unknown;
const key = () => {
  const { userId, generation } = takeStamp()!;
  return serverKeys.detail(userId, generation, "s1");
};
const cached = () => client.getQueryData<ServerDetail>(key())!;
/** Who sees each channel, as the `@…` suggestions ask on every switch. */
const seeing = () =>
  Object.fromEntries(
    cached().channels.map((channel) => [
      channel.id,
      membersWhoSee(cached(), channel).map((member) => member.user_id),
    ]),
  );
const both = (...ids: string[]) => ({ allgemein: ids, spiele: ids });

beforeEach(async () => {
  resetSessionForTests();
  client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  answer = null;
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL) =>
      Promise.resolve(
        Response.json(
          String(input).includes("/auth/login")
            ? { user: me, csrf_token: "csrf" }
            : answer,
        ),
      ),
    ),
  );
  await login(me.email, "password");
  client.setQueryData(key(), server);
  // The answers of before are there to be kept.
  expect(seeing()).toEqual(both("lena", "jonas"));
});
afterEach(() => {
  client.clear();
  resetSessionForTests();
  vi.unstubAllGlobals();
});

describe("who sees a channel, right after", () => {
  it("a role gains the right to see channels, and loses it", async () => {
    const save = new MutationObserver(
      client,
      updateRoleOptions(client, me.id, "s1"),
    );
    answer = { ...guests, permissions: ["view_channels"] };
    await save.mutate({
      id: "r-guest",
      patch: { permissions: ["view_channels"] },
    });
    expect(seeing()).toEqual(both("lena", "jonas", "mira"));
    answer = { ...viewer, permissions: [] };
    await save.mutate({ id: "r-view", patch: { permissions: [] } });
    expect(seeing()).toEqual(both("lena", "mira"));
  });

  it("a role change that the server refuses is taken back", async () => {
    const reply = Promise.withResolvers<Response>();
    vi.mocked(fetch).mockImplementation(() => reply.promise);
    const done = new MutationObserver(
      client,
      updateRoleOptions(client, me.id, "s1"),
    ).mutate({ id: "r-guest", patch: { permissions: ["view_channels"] } });
    await vi.waitFor(() =>
      expect(seeing()).toEqual(both("lena", "jonas", "mira")),
    );
    reply.resolve(Response.json({ error: "forbidden" }, { status: 403 }));
    await done.catch(() => null);
    expect(seeing()).toEqual(both("lena", "jonas"));
  });

  it("a role is deleted", async () => {
    await new MutationObserver(
      client,
      deleteRoleOptions(client, me.id, "s1"),
    ).mutate("r-view");
    expect(seeing()).toEqual(both("lena"));
  });

  it("a member gets other roles", async () => {
    answer = { user_id: "mira", role_ids: ["r-view"] };
    await new MutationObserver(
      client,
      setMemberRolesOptions(client, me.id, "s1"),
    ).mutate({ userId: "mira", roleIds: ["r-view"] });
    expect(seeing()).toEqual(both("lena", "jonas", "mira"));
  });

  it("a member joins, and leaves", () => {
    const { generation } = takeStamp()!;
    const tom = fakeMember("tom", "Tom", { role_ids: ["r-view"] });
    applyMemberJoined(client, me.id, generation, "s1", tom);
    expect(seeing()).toEqual(both("lena", "jonas", "tom"));
    applyMemberRemoved(client, me.id, generation, "s1", "jonas");
    expect(seeing()).toEqual(both("lena", "tom"));
  });

  it("a channel is limited, and opened again", async () => {
    const save = new MutationObserver(
      client,
      updateChannelOptions(client, "s1"),
    );
    const limited = { limited: true, role_ids: ["r-guest"], member_ids: [] };
    answer = { ...server.channels[1]!, ...limited };
    await save.mutate({ id: "spiele", patch: limited });
    // Mira holds the role, but may not see channels at all.
    expect(seeing()).toEqual({
      allgemein: ["lena", "jonas"],
      spiele: ["lena"],
    });
    const open = { limited: false, role_ids: [], member_ids: [] };
    answer = { ...server.channels[1]!, ...open };
    await save.mutate({ id: "spiele", patch: open });
    expect(seeing()).toEqual(both("lena", "jonas"));
  });

  it.each<[string, Partial<ServerDetail>, string[]]>([
    [
      "everyone may see channels",
      { member_permissions: ["view_channels"] },
      ["lena", "jonas", "mira"],
    ],
    [
      "the server has a new owner",
      {
        owner_id: "mira",
        members: server.members.map((member) => ({
          ...member,
          role: member.user_id === "mira" ? "owner" : "member",
        })),
      },
      ["jonas", "mira"],
    ],
  ])("a new read says: %s", (_, change, ids) => {
    client.setQueryData(key(), { ...structuredClone(server), ...change });
    expect(seeing()).toEqual(both(...ids));
  });
});

it("checks each member once, however many open channels are visited", () => {
  let checks = 0;
  const counted = {
    ...server,
    members: server.members.map((member) => ({
      ...member,
      get role_ids() {
        checks++;
        return member.role_ids;
      },
    })),
  };
  const [first, second] = server.channels;
  membersWhoSee(counted, first!);
  const once = checks;
  expect(once).toBeGreaterThan(0);
  membersWhoSee(counted, second!);
  membersWhoSee(counted, first!);
  expect(checks).toBe(once);
  // A limited channel has its own answer each time.
  const limited = { ...second!, limited: true, member_ids: ["jonas"] };
  expect(membersWhoSee(counted, limited)).toEqual(
    counted.members.filter((member) => seesChannel(member, limited, server)),
  );
  expect(checks).toBeGreaterThan(once);
});
