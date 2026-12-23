import { MutationObserver, QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { takeStamp } from "../auth/scope.ts";
import { login, resetSessionForTests } from "../auth/session.ts";
import { clearToasts, useToasts } from "../components/toasts.ts";
import {
  chooseRoleOptions,
  closeRoleChoiceOptions,
  createChannelOptions,
  createRoleOptions,
  deleteRoleOptions,
  duplicateRoleOptions,
  isPendingId,
  moveInListOptions,
  refetchOnAccessChange,
  reorderRolesOptions,
  serverKeys,
  setMemberRolesOptions,
  updateChannelOptions,
  updateRoleOptions,
} from "./queries.ts";
import type {
  Channel,
  Member,
  Server,
  ServerDetail,
  ServerRole,
} from "./types.ts";

const created_at = "2026-11-01T00:00:00Z";
const me = {
  id: "jonas",
  name: "Jonas",
  username: "jonas",
  username_chosen: true,
  email: "jonas@test.invalid",
  locale: "de",
  avatar_url: null,
  created_at,
};

const role = (
  id: string,
  name: string,
  position: number,
  permissions: ServerRole["permissions"] = [],
): ServerRole => ({
  id,
  server_id: "s1",
  name,
  color: "blue",
  color2: null,
  icon: null,
  permissions,
  position,
  hoist: false,
  mentionable: false,
  self_assignable: false,
  description: null,
  created_at,
});
const member = (user_id: string, role_ids: string[] = []): Member => ({
  user_id,
  name: user_id,
  username: user_id.toLowerCase(),
  avatar_url: null,
  nickname: null,
  server_avatar_url: null,
  joined_at: created_at,
  deactivated: false,
  bot: false,
  role: user_id === "lena" ? "owner" : "member",
  role_ids,
});
const spiele: Channel = {
  id: "spiele",
  server_id: "s1",
  category_id: null,
  name: "spiele",
  kind: "text",
  created_at,
  limited: true,
  role_ids: ["r-mod"],
  user_limit: null,
  audio_quality: "standard",
  topic: null,
  content_warning: null,
};
const moderation = role("r-mod", "Moderation", 0, ["moderate_members"]);
const regulars = role("r-reg", "Stammgäste", 1);
const listItem: Server = {
  default_notify_level: "all",
  afk_channel_id: null,
  afk_timeout_s: 900,
  system_channel_id: null,
  banner_url: null,
  description: "",
  role_choice: false,
  join_approval: false,
  join_request_prompt: null,
  join_message_required: false,
  needs_rules: false,
  rail_folder: null,
  stats_since: "2026-12-21T00:00:00Z",
  adult: false,
  adult_notice: false,
  accent: null,
  whiteboard: true,
  webhooks: true,
  id: "s1",
  name: "Spieleabend",
  owner_id: "lena",
  created_at,
  role: "member",
  permissions: ["moderate_members", "send_messages"],
  member_permissions: ["send_messages"],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
};
const detail: ServerDetail = {
  ...listItem,
  categories: [],
  channels: [spiele],
  members: [member("lena"), member("jonas", ["r-mod"]), member("mira")],
  roles: [moderation, regulars],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};

const json = (body: unknown, status = 200) =>
  new Response(body === null ? null : JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
const failure = () => json({ error: "forbidden" }, 403);

let client: QueryClient;
let respond: (url: URL, init: RequestInit) => Response | Promise<Response>;
const requests: { method: string; path: string; body: unknown }[] = [];

function held() {
  let resolve!: (r: Response) => void;
  const promise = new Promise<Response>((r) => {
    resolve = r;
  });
  return { resolve, promise };
}

function keys() {
  const stamp = takeStamp()!;
  return {
    detail: serverKeys.detail(stamp.userId, stamp.generation, "s1"),
    list: serverKeys.list(stamp.userId, stamp.generation),
  };
}
const cachedDetail = () => client.getQueryData<ServerDetail>(keys().detail)!;
const cachedList = () => client.getQueryData<Server[]>(keys().list)!;
const listStale = () => client.getQueryState(keys().list)?.isInvalidated;

beforeEach(async () => {
  resetSessionForTests();
  requests.length = 0;
  client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  respond = () => json(null);
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
      const url = new URL(String(input), "https://test.invalid");
      if (url.pathname === "/api/auth/login")
        return Promise.resolve(json({ user: me, csrf_token: "csrf" }));
      requests.push({
        method: init.method ?? "GET",
        path: url.pathname,
        body: typeof init.body === "string" ? JSON.parse(init.body) : null,
      });
      return Promise.resolve(respond(url, init));
    }),
  );
  await login(me.email, "password");
  client.setQueryData(keys().detail, detail);
  client.setQueryData(keys().list, [listItem]);
});

afterEach(() => {
  client.clear();
  resetSessionForTests();
  vi.unstubAllGlobals();
});

describe("useCreateRole", () => {
  it("shows a pending role at once and swaps in the created one", async () => {
    const reply = held();
    respond = () => reply.promise;
    const observer = new MutationObserver(
      client,
      createRoleOptions(client, "s1"),
    );
    const done = observer.mutate({ name: " Neue Rolle ", color: "green" });

    await vi.waitFor(() => expect(cachedDetail().roles).toHaveLength(3));
    const pending = cachedDetail().roles[2]!;
    expect(isPendingId(pending.id)).toBe(true);
    expect(pending).toMatchObject({
      name: "Neue Rolle",
      color: "green",
      permissions: [],
      position: 2,
    });
    expect(requests.at(-1)).toEqual({
      method: "POST",
      path: "/api/servers/s1/roles",
      body: { name: " Neue Rolle ", color: "green" },
    });

    const real = { ...role("r-new", "Neue Rolle", 2), color: "green" };
    reply.resolve(json(real, 201));
    await done;
    expect(cachedDetail().roles).toEqual([moderation, regulars, real]);
    expect(listStale()).toBe(true);
  });

  it("drops the pending role when the server refuses", async () => {
    respond = failure;
    const observer = new MutationObserver(
      client,
      createRoleOptions(client, "s1"),
    );
    await observer.mutate({ name: "Neu", color: "amber" }).catch(() => null);
    expect(cachedDetail().roles).toEqual([moderation, regulars]);
  });
});

describe("useDuplicateRole (GEL-323)", () => {
  it("puts the copy right below its role and in its channels, once", async () => {
    const copy = role("r-copy", "Moderation (Kopie)", 1, ["moderate_members"]);
    respond = () => json(copy, 201);
    const observer = new MutationObserver(
      client,
      duplicateRoleOptions(client, "s1"),
    );
    await observer.mutate({ id: "r-mod", name: "Moderation (Kopie)" });

    expect(requests.at(-1)).toEqual({
      method: "POST",
      path: "/api/roles/r-mod/duplicate",
      body: { name: "Moderation (Kopie)" },
    });
    expect(cachedDetail().roles).toEqual([
      moderation,
      { ...regulars, position: 2 },
      copy,
    ]);
    expect(cachedDetail().channels[0]!.role_ids).toEqual(["r-mod", "r-copy"]);
    // Nobody holds the copy.
    expect(cachedDetail().members.map((m) => m.role_ids)).toEqual([
      [],
      ["r-mod"],
      [],
    ]);

    // A read that brought the copy already is left as it is.
    await observer.mutate({ id: "r-mod", name: "Moderation (Kopie)" });
    expect(cachedDetail().roles).toHaveLength(3);
    expect(cachedDetail().roles[1]!.position).toBe(2);
  });

  it("says so and changes nothing when the server refuses", async () => {
    clearToasts();
    respond = failure;
    const observer = new MutationObserver(
      client,
      duplicateRoleOptions(client, "s1"),
    );
    await observer
      .mutate({ id: "r-mod", name: "Moderation (Kopie)" })
      .catch(() => null);
    expect(cachedDetail()).toEqual(detail);
    expect(useToasts.getState().toasts).toHaveLength(1);
  });
});

describe("choosing roles (GEL-163)", () => {
  const mine = () =>
    cachedDetail().members.find((m) => m.user_id === "jonas")!.role_ids;
  const choose = () =>
    new MutationObserver(client, chooseRoleOptions(client, "jonas", "s1"));

  it("takes and drops one's own role at once, nobody else's", async () => {
    const reply = held();
    respond = () => reply.promise;
    const done = choose().mutate({ roleId: "r-reg", chosen: true });
    await vi.waitFor(() => expect(mine()).toEqual(["r-mod", "r-reg"]));
    expect(cachedDetail().members[2]!.role_ids).toEqual([]);
    reply.resolve(json({ user_id: "jonas", role_ids: ["r-mod", "r-reg"] }));
    await done;
    expect(mine()).toEqual(["r-mod", "r-reg"]);

    respond = () => json({ user_id: "jonas", role_ids: ["r-mod"] });
    await choose().mutate({ roleId: "r-reg", chosen: false });
    expect(mine()).toEqual(["r-mod"]);
    expect(requests.map(({ method, path }) => `${method} ${path}`)).toEqual([
      "PUT /api/servers/s1/members/me/roles/r-reg",
      "DELETE /api/servers/s1/members/me/roles/r-reg",
    ]);
  });

  it("puts the role back, says so and reads the server again when it cannot be chosen any more", async () => {
    clearToasts();
    respond = failure;
    await choose()
      .mutate({ roleId: "r-reg", chosen: true })
      .catch(() => null);
    expect(mine()).toEqual(["r-mod"]);
    expect(useToasts.getState().toasts).toHaveLength(1);
    expect(client.getQueryState(keys().detail)?.isInvalidated).toBe(true);
  });

  it("closes the step after joining in the detail and the list", async () => {
    client.setQueryData(keys().detail, { ...detail, role_choice: true });
    client.setQueryData(keys().list, [{ ...listItem, role_choice: true }]);
    await new MutationObserver(
      client,
      closeRoleChoiceOptions(client, "s1"),
    ).mutate();
    expect(requests.at(-1)).toMatchObject({
      method: "DELETE",
      path: "/api/servers/s1/members/me/role-choice",
    });
    expect(cachedDetail().role_choice).toBe(false);
    expect(cachedList()[0]!.role_choice).toBe(false);
  });
});

describe("useUpdateRole", () => {
  it("applies the change and recomputes the caller's own flags", async () => {
    const reply = held();
    respond = () => reply.promise;
    const observer = new MutationObserver(
      client,
      updateRoleOptions(client, me.id, "s1"),
    );
    const done = observer.mutate({
      id: "r-mod",
      patch: { permissions: ["moderate_members", "manage_messages"] },
    });

    await vi.waitFor(() =>
      expect(cachedDetail().roles[0]!.permissions).toContain("manage_messages"),
    );
    const mine = ["moderate_members", "manage_messages", "send_messages"];
    expect(cachedDetail().permissions).toEqual(mine);
    expect(cachedList()[0]!.permissions).toEqual(mine);
    expect(requests.at(-1)).toEqual({
      method: "PATCH",
      path: "/api/roles/r-mod",
      body: { permissions: ["moderate_members", "manage_messages"] },
    });

    const saved = {
      ...moderation,
      permissions: ["moderate_members", "manage_messages"],
    } satisfies ServerRole;
    reply.resolve(json(saved));
    await done;
    expect(cachedDetail().roles[0]).toEqual(saved);
    expect(listStale()).toBe(true);
  });

  it("rolls back when the server refuses", async () => {
    respond = failure;
    const observer = new MutationObserver(
      client,
      updateRoleOptions(client, me.id, "s1"),
    );
    await observer
      .mutate({ id: "r-mod", patch: { name: "Mods", color: "pink" } })
      .catch(() => null);
    expect(cachedDetail()).toEqual(detail);
    expect(cachedList()).toEqual([listItem]);
  });

  it("does not let a failed click undo a later one; the burst ends with a refetch", async () => {
    const first = held();
    const second = held();
    const replies = [first, second];
    respond = (url) =>
      url.pathname === "/api/servers/s1"
        ? json(detail)
        : replies.shift()!.promise;
    const a = new MutationObserver(
      client,
      updateRoleOptions(client, me.id, "s1"),
    );
    const b = new MutationObserver(
      client,
      updateRoleOptions(client, me.id, "s1"),
    );
    const doneA = a
      .mutate({ id: "r-reg", patch: { name: "Gäste" } })
      .catch(() => null);
    const doneB = b.mutate({ id: "r-reg", patch: { color: "violet" } });
    await vi.waitFor(() =>
      expect(cachedDetail().roles[1]).toMatchObject({
        name: "Gäste",
        color: "violet",
      }),
    );

    first.resolve(failure());
    await doneA;
    // No rollback to the snapshot from before both clicks.
    expect(cachedDetail().roles[1]).toMatchObject({ color: "violet" });

    second.resolve(json({ ...regulars, color: "violet" }));
    await doneB;
    expect(client.getQueryState(keys().detail)?.isInvalidated).toBe(true);
  });
});

describe("access changes during a burst", () => {
  const detailStale = () => client.getQueryState(keys().detail)?.isInvalidated;

  it("read the server again at once when no write is in flight", () => {
    const { userId, generation } = takeStamp()!;
    refetchOnAccessChange(client, userId, generation, "s1");
    expect(detailStale()).toBe(true);
    expect(listStale()).toBe(true);
  });

  it("wait for the caller's own role writes, so a refetch cannot land between two clicks", async () => {
    const reply = held();
    respond = (url) =>
      url.pathname === "/api/servers/s1" ? json(detail) : reply.promise;
    const observer = new MutationObserver(
      client,
      updateRoleOptions(client, me.id, "s1"),
    );
    const done = observer.mutate({ id: "r-reg", patch: { color: "violet" } });
    await vi.waitFor(() =>
      expect(cachedDetail().roles[1]).toMatchObject({ color: "violet" }),
    );

    // Our own PATCH announces {"k":"a"} while it is still in flight.
    const { userId, generation } = takeStamp()!;
    refetchOnAccessChange(client, userId, generation, "s1");
    expect(detailStale()).toBe(false);
    expect(listStale()).toBe(false);

    reply.resolve(json({ ...regulars, color: "violet" }));
    await done;
    expect(detailStale()).toBe(true);
  });
});

describe("useDeleteRole", () => {
  it("drops the role from members and channels; the channel stays limited", async () => {
    const reply = held();
    respond = () => reply.promise;
    const observer = new MutationObserver(
      client,
      deleteRoleOptions(client, me.id, "s1"),
    );
    const done = observer.mutate("r-mod");

    await vi.waitFor(() => expect(cachedDetail().roles).toEqual([regulars]));
    const after = cachedDetail();
    expect(after.members.find((m) => m.user_id === "jonas")!.role_ids).toEqual(
      [],
    );
    expect(after.channels[0]).toMatchObject({ limited: true, role_ids: [] });
    expect(after.permissions).toEqual(["send_messages"]);
    expect(requests.at(-1)).toMatchObject({
      method: "DELETE",
      path: "/api/roles/r-mod",
    });

    reply.resolve(new Response(null, { status: 204 }));
    await done;
    expect(listStale()).toBe(true);
  });

  it("restores everything when the server refuses", async () => {
    respond = failure;
    const observer = new MutationObserver(
      client,
      deleteRoleOptions(client, me.id, "s1"),
    );
    await observer.mutate("r-mod").catch(() => null);
    expect(cachedDetail()).toEqual(detail);
    expect(cachedList()).toEqual([listItem]);
  });
});

describe("useSetMemberRoles", () => {
  it("replaces the member's roles in position order and keeps the answer", async () => {
    const reply = held();
    respond = () => reply.promise;
    const observer = new MutationObserver(
      client,
      setMemberRolesOptions(client, me.id, "s1"),
    );
    const done = observer.mutate({
      userId: "mira",
      roleIds: ["r-reg", "r-mod"],
    });

    await vi.waitFor(() =>
      expect(
        cachedDetail().members.find((m) => m.user_id === "mira")!.role_ids,
      ).toEqual(["r-mod", "r-reg"]),
    );
    expect(requests.at(-1)).toEqual({
      method: "PUT",
      path: "/api/servers/s1/members/mira/roles",
      body: { role_ids: ["r-reg", "r-mod"] },
    });
    // Someone else's roles leave the caller's flags alone.
    expect(cachedDetail().permissions).toEqual(listItem.permissions);

    reply.resolve(json({ user_id: "mira", role_ids: ["r-mod", "r-reg"] }));
    await done;
    expect(
      cachedDetail().members.find((m) => m.user_id === "mira")!.role_ids,
    ).toEqual(["r-mod", "r-reg"]);
    expect(listStale()).toBe(true);
  });

  it("takes the caller's own rights away with their last role", async () => {
    const observer = new MutationObserver(
      client,
      setMemberRolesOptions(client, me.id, "s1"),
    );
    respond = () => json({ user_id: "jonas", role_ids: [] });
    await observer.mutate({ userId: "jonas", roleIds: [] });
    expect(cachedDetail().permissions).toEqual(["send_messages"]);
    expect(cachedList()[0]!.permissions).toEqual(["send_messages"]);
  });

  it("rolls back when the server refuses", async () => {
    respond = failure;
    const observer = new MutationObserver(
      client,
      setMemberRolesOptions(client, me.id, "s1"),
    );
    await observer
      .mutate({ userId: "mira", roleIds: ["r-reg"] })
      .catch(() => null);
    expect(cachedDetail()).toEqual(detail);
  });
});

describe("useReorderRoles (GEL-317)", () => {
  beforeEach(() => clearToasts());

  it("renumbers the roles at once, sends the whole order and keeps the answer", async () => {
    const reply = held();
    respond = () => reply.promise;
    client.setQueryData(keys().detail, {
      ...detail,
      members: [...detail.members, member("tom", ["r-mod", "r-reg"])],
    });
    const observer = new MutationObserver(
      client,
      reorderRolesOptions(client, me.id, "s1"),
    );
    const done = observer.mutate(["r-reg", "r-mod"]);

    await vi.waitFor(() =>
      expect(cachedDetail().roles.map((r) => [r.id, r.position])).toEqual([
        ["r-mod", 1],
        ["r-reg", 0],
      ]),
    );
    // A member's roles follow the new order.
    expect(
      cachedDetail().members.find((m) => m.user_id === "tom")!.role_ids,
    ).toEqual(["r-reg", "r-mod"]);
    expect(requests.at(-1)).toEqual({
      method: "PUT",
      path: "/api/servers/s1/roles/order",
      body: { role_ids: ["r-reg", "r-mod"] },
    });

    reply.resolve(
      json([
        { ...regulars, position: 0 },
        { ...moderation, position: 1 },
      ]),
    );
    await done;
    expect(cachedDetail().roles.map((r) => [r.id, r.position])).toEqual([
      ["r-mod", 1],
      ["r-reg", 0],
    ]);
  });

  it("rolls back and says why when the server refuses", async () => {
    respond = () =>
      json(
        {
          error: "role_hierarchy",
          message:
            "This role or member is ranked at or above your highest role.",
        },
        403,
      );
    const observer = new MutationObserver(
      client,
      reorderRolesOptions(client, me.id, "s1"),
    );
    await observer.mutate(["r-reg", "r-mod"]).catch(() => null);
    expect(cachedDetail()).toEqual(detail);
    expect(useToasts.getState().toasts.map((t) => t.message)).toEqual([
      "Rollen nicht gespeichert. Das geht nur bei Rollen und Mitgliedern unter deiner höchsten Rolle.",
    ]);
  });
});

describe("role hierarchy refusals (GEL-317)", () => {
  beforeEach(() => clearToasts());

  it("name what the server refused when a role is not saved", async () => {
    const refusals = [
      [
        "permission_not_held",
        "Du kannst nur Rechte vergeben, die du selbst hast.",
      ],
      [
        "own_manage_server",
        "Du kannst dir „Server verwalten“ nicht selbst wegnehmen.",
      ],
      [
        "role_hierarchy",
        "Das geht nur bei Rollen und Mitgliedern unter deiner höchsten Rolle.",
      ],
      [
        "administrator_owner_only",
        "Nur der Inhaber kann „Administrator“ vergeben oder wegnehmen.",
      ],
    ] as const;
    // One at a time: the toasts keep only the newest few.
    for (const [code, text] of refusals) {
      clearToasts();
      respond = () => json({ error: code, message: code }, 403);
      const observer = new MutationObserver(
        client,
        updateRoleOptions(client, me.id, "s1"),
      );
      await observer
        .mutate({ id: "r-reg", patch: { permissions: ["manage_server"] } })
        .catch(() => null);
      expect(useToasts.getState().toasts.map((t) => t.message)).toEqual([
        `Rolle nicht gespeichert. ${text}`,
      ]);
    }
  });
});

describe("a role deleted in the meantime (GEL-135)", () => {
  // Another admin deleted a chosen role before this tab heard of it: the
  // server's roles are read again and the toast says what to do.
  const stale = () =>
    json(
      {
        error: "validation_failed",
        message: "role_ids invalid",
        fields: { role_ids: "invalid" },
      },
      422,
    );
  const detailStale = () => client.getQueryState(keys().detail)?.isInvalidated;
  const toasts = () =>
    useToasts.getState().toasts.map((toast) => toast.message);
  const told = (failed: string) => [
    `${failed} Eine Rolle wurde inzwischen gelöscht. Prüfe die Auswahl und speichere noch einmal.`,
  ];

  beforeEach(() => {
    clearToasts();
    respond = stale;
  });

  it("reads the roles again after a channel edit", async () => {
    const observer = new MutationObserver(
      client,
      updateChannelOptions(client, "s1"),
    );
    await observer
      .mutate({ id: "spiele", patch: { role_ids: ["r-gone"] } })
      .catch(() => null);
    expect(detailStale()).toBe(true);
    expect(toasts()).toEqual(told("Kanal nicht gespeichert."));
  });

  it("reads the roles again after a channel create", async () => {
    const observer = new MutationObserver(
      client,
      createChannelOptions(client, "s1"),
    );
    await observer
      .mutate({
        name: "neu",
        kind: "text",
        category_id: null,
        role_ids: ["r-gone"],
      })
      .catch(() => null);
    expect(detailStale()).toBe(true);
    expect(toasts()).toEqual(told("Kanal nicht erstellt."));
  });

  it("reads the roles again after a member's roles", async () => {
    const observer = new MutationObserver(
      client,
      setMemberRolesOptions(client, me.id, "s1"),
    );
    await observer
      .mutate({ userId: "mira", roleIds: ["r-gone"] })
      .catch(() => null);
    expect(detailStale()).toBe(true);
    expect(toasts()).toEqual(told("Rollen nicht gespeichert."));
  });

  it("leaves the server alone after any other refusal", async () => {
    respond = failure;
    const observer = new MutationObserver(
      client,
      updateChannelOptions(client, "s1"),
    );
    await observer
      .mutate({ id: "spiele", patch: { role_ids: ["r-reg"] } })
      .catch(() => null);
    expect(detailStale()).toBeFalsy();
  });
});

describe("a channel's category, from its dialog (GEL-174)", () => {
  const talk = (id: string, category_id: string | null): Channel => ({
    ...spiele,
    id,
    category_id,
  });
  const order = () =>
    cachedDetail().channels.map((ch) => `${ch.category_id}/${ch.id}`);
  const recategorise = () =>
    new MutationObserver(client, updateChannelOptions(client, "s1"))
      .mutate({ id: "a", patch: { category_id: "cat" } })
      .catch(() => null);

  beforeEach(() =>
    client.setQueryData(keys().detail, {
      ...detail,
      rail_folder: null,
      stats_since: "2026-12-21T00:00:00Z",
      adult: false,
      adult_notice: false,
      accent: null,
      whiteboard: true,
      webhooks: true,
      channels: [talk("a", null), talk("b", null), talk("c", "cat")],
    }),
  );

  it("puts the channel last there, as the server does", async () => {
    respond = () => json(talk("a", "cat"));
    await recategorise();
    expect(order()).toEqual(["null/b", "cat/c", "cat/a"]);
  });

  it("puts it back where it stood after a refusal", async () => {
    respond = failure;
    await recategorise();
    expect(order()).toEqual(["null/a", "null/b", "cat/c"]);
  });
});

describe("an access change during a move in the channel list", () => {
  // The read could answer with the order from between two moves.
  it("waits until the last move is saved", async () => {
    const reply = held();
    respond = () => reply.promise;
    const move = { kind: "channel", id: "spiele" } as const;
    const done = new MutationObserver(
      client,
      moveInListOptions(client, me.id, "s1"),
    ).mutate({
      move: { ...move, to: { category: null, after: null } },
      before: detail,
    });
    await vi.waitFor(() => expect(requests).toHaveLength(1));
    expect(requests[0]).toEqual({
      method: "PUT",
      path: "/api/channels/spiele/position",
      body: { category_id: null, after: null },
    });
    const stale = () => client.getQueryState(keys().detail)?.isInvalidated;
    refetchOnAccessChange(client, me.id, takeStamp()!.generation, "s1");
    expect(stale()).toBe(false);
    reply.resolve(json(null));
    await done;
    expect(stale()).toBe(true);
  });
});
