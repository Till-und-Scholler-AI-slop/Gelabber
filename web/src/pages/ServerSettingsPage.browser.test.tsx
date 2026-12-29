import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createBrowserHistory,
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
  type RouterHistory,
} from "@tanstack/react-router";
import type { ReactNode } from "react";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// The app's sheet: the rows have their real heights.
import "../index.css";
import { scopeGeneration } from "../auth/scope.ts";
import { useConfirm } from "../components/confirm.ts";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { useSession } from "../auth/session.ts";
import { directoryKeys } from "../discover/queries.ts";
import { useKeptSteps } from "../servers/firstSteps.ts";
import { useLastChannel } from "../servers/lastChannel.ts";
import { serverKeys } from "../servers/queries.ts";
import { useLeaveFromMenu } from "../servers/leave.ts";
import type {
  Channel,
  Member,
  Permission,
  ServerDetail,
  ServerRole,
  UpdateServerInput,
} from "../servers/types.ts";
import { getGateway } from "../ws/client.ts";
import type { ErrFrame } from "../ws/protocol.ts";
import { useRealtimeBridge } from "../ws/useRealtime.ts";
import { ServerSettingsPage } from "./ServerSettingsPage.tsx";
import { recordSettingsOrigin } from "./settingsClose.ts";

const SERVER: ServerDetail = {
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
  name: "Wohnzimmer",
  owner_id: "lena",
  created_at: "2026-09-13T00:00:00Z",
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [],
  members: [],
  roles: [],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};

const LOUNGE = "0190f6b2-0000-7000-8000-0000000000c1";

beforeEach(() => {
  recordSettingsOrigin("/login", "/login");
  useLastChannel.setState({ byUser: {} });
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", name: "Mira", email: "mira@example.test" } as never,
  });
});
afterEach(() => {
  useLastChannel.setState({ byUser: {} });
  useSession.setState({ status: "anonymous", user: null });
  useConfirm.setState({ pending: null });
  vi.unstubAllGlobals();
});

/** The settings page of `server` at `/s/s1/settings`, as u1 sees it, in
 * `layout`. */
async function open(
  server: ServerDetail,
  directory = false,
  history: RouterHistory = createMemoryHistory({
    initialEntries: ["/s/s1/settings"],
  }),
  layout: () => ReactNode = () => <Outlet />,
) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  const generation = scopeGeneration();
  client.setQueryData(serverKeys.detail("u1", generation, "s1"), server);
  client.setQueryData(directoryKeys.status("u1", generation), {
    enabled: directory,
    languages: [],
    topics: [],
  });
  const root = createRootRoute();
  const workspace = createRoute({
    getParentRoute: () => root,
    id: "workspace",
    component: layout,
  });
  const router = createRouter({
    routeTree: root.addChildren([
      workspace.addChildren([
        createRoute({
          getParentRoute: () => workspace,
          path: "/s/$serverId/settings",
          component: ServerSettingsPage,
        }),
        createRoute({
          getParentRoute: () => workspace,
          path: "/s/$serverId/c/$channelId",
          component: () => <p>Kanal</p>,
        }),
        createRoute({
          getParentRoute: () => workspace,
          path: "/",
          component: () => <p>Start</p>,
        }),
      ]),
    ]),
    history,
  });
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
      <ConfirmHost />
    </QueryClientProvider>,
  );
  return router;
}

it("opened without an origin, the page closes to the server's last channel", async () => {
  useLastChannel.getState().remember("u1", "s1", "c9");
  const router = await open(SERVER);

  await page.getByRole("button", { name: "Einstellungen schließen" }).click();
  await expect.poll(() => router.state.location.pathname).toBe("/s/s1/c/c9");
});

it("goes to a section linked to while the page is open (GEL-146)", async () => {
  const router = await open(
    { ...SERVER, permissions: ["moderate_members"] },
    true,
  );
  const heading = page.getByRole("heading", { name: "Verzeichnis" });
  await expect.element(heading).toBeVisible();
  // Twice: the reader may have scrolled on in between.
  for (let time = 0; time < 2; time += 1) {
    await router.navigate({
      to: "/s/$serverId/settings",
      params: { serverId: "s1" },
      hash: "server-settings-verzeichnis",
    });
    await expect.element(heading).toHaveFocus();
    (document.activeElement as HTMLElement).blur();
  }
});

it("filters the members as one types into the search (GEL-166)", async () => {
  const member = (user_id: string, name: string) => ({
    user_id,
    name,
    username: name.toLowerCase(),
    avatar_url: null,
    nickname: null,
    server_avatar_url: null,
    joined_at: "2026-09-13T00:00:00Z",
    deactivated: false,
    bot: false,
    role: "member" as const,
    role_ids: [],
  });
  await open({
    ...SERVER,
    members: [member("u1", "Mira"), member("u2", "Jonas"), member("u3", "Ada")],
  });
  const row = (name: string) =>
    page.getByRole("listitem").filter({ hasText: name });
  const search = page.getByRole("searchbox", { name: "Mitglieder suchen" });

  await search.fill("jo");
  await expect.element(row("Jonas")).toBeVisible();
  await expect.element(row("Mira")).not.toBeInTheDocument();
  await expect.element(row("Ada")).not.toBeInTheDocument();

  await search.fill("niemand");
  await expect
    .element(page.getByText("Keine Mitglieder gefunden"))
    .toBeVisible();
});

/** Each `PUT /api/servers/s1/safety` body; `answer` says what it gets. */
function stubSafety(answer: (body: unknown) => [number, unknown]) {
  const puts: unknown[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
      const path = new URL(String(input), location.href).pathname;
      let status = 200;
      let body: unknown = { csrf_token: "csrf" };
      if (/\/(invites|bots|webhooks)$/.test(path)) body = [];
      if (path === "/api/servers/s1/safety")
        if (init.method === "PUT") {
          const sent: unknown = JSON.parse(String(init.body));
          puts.push(sent);
          [status, body] = answer(sent);
        } else
          body = {
            mention_limit: 20,
            blocked_name_words: ["spam"],
            wait_minutes: null,
            min_account_age_days: 7,
            flagged_members: [],
          };
      return Promise.resolve(
        new Response(JSON.stringify(body), {
          status,
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
  return puts;
}

const safety = () => page.getByRole("region", { name: "Sicherheit" });
const limitField = () =>
  safety().getByRole("textbox", { name: "Erwähnungen pro Nachricht" });
const wordsField = () =>
  safety().getByRole("textbox", { name: "Gesperrte Wörter in Namen" });

it("saves the limit and the words as the server stores them (GEL-154)", async () => {
  const puts = stubSafety((sent) => [
    200,
    { ...(sent as object), flagged_members: [] },
  ]);
  await open({ ...SERVER, permissions: ["manage_server"] });

  await expect.element(limitField()).toHaveValue("20");
  await expect.element(wordsField()).toHaveValue("spam");
  await limitField().fill("30");
  await wordsField().fill(" Spam \n\nBOT\nspam");
  await safety().getByRole("button", { name: "Speichern" }).click();

  await expect.element(safety().getByText("Gespeichert.")).toBeVisible();
  expect(puts).toEqual([
    {
      mention_limit: 30,
      blocked_name_words: ["spam", "bot"],
      wait_minutes: null,
      min_account_age_days: 7,
    },
  ]);
  await expect.element(wordsField()).toHaveValue("spam\nbot");
  // Empty is no limit.
  await limitField().fill("");
  await safety().getByRole("button", { name: "Speichern" }).click();
  await expect
    .poll(() => puts.at(-1))
    .toEqual({
      mention_limit: null,
      blocked_name_words: ["spam", "bot"],
      wait_minutes: null,
      min_account_age_days: 7,
    });
});

it("saves the default notifications at once, Alle Nachrichten as all (GEL-203)", async () => {
  const patches: unknown[] = [];
  const manager = {
    ...SERVER,
    permissions: ["manage_server" as const],
    default_notify_level: "mentions" as const,
  };
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
      const path = new URL(String(input), location.href).pathname;
      let body: unknown = { csrf_token: "csrf" };
      if (/\/(invites|bots|webhooks)$/.test(path)) body = [];
      if (path === "/api/servers/s1/safety")
        body = {
          mention_limit: null,
          blocked_name_words: [],
          wait_minutes: null,
          min_account_age_days: null,
          flagged_members: [],
        };
      if (path === "/api/servers/s1" && init.method === "PATCH") {
        const sent = JSON.parse(String(init.body)) as object;
        patches.push(sent);
        body = { ...manager, ...sent };
      }
      return Promise.resolve(
        new Response(JSON.stringify(body), {
          status: 200,
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
  await open(manager);
  const choice = page.getByRole("group", {
    name: "Standard-Benachrichtigungen",
  });
  const all = choice.getByRole("radio", { name: "Alle Nachrichten" });

  await expect
    .element(choice.getByRole("radio", { name: "Nur @Erwähnungen" }))
    .toBeChecked();
  await expect
    .element(choice)
    .toHaveAccessibleDescription(
      "Für Mitglieder ohne eigene Einstellung für diesen Server: Push, Zähler und Hinweise folgen dieser Stufe.",
    );
  await all.click();

  await expect.element(all).toBeChecked();
  await expect.poll(() => patches).toEqual([{ default_notify_level: "all" }]);
});

describe("the server's accent colour (GEL-232)", () => {
  const manager = {
    ...SERVER,
    permissions: ["manage_server" as const],
    accent: null as string | null,
  };
  const hex = () =>
    page.getByRole("textbox", { name: "Server-Akzentfarbe Hexwert" });
  const remove = () => page.getByRole("button", { name: "Farbe entfernen" });

  /** Each `PATCH` body; the server then holds the colour. */
  function stubPatches() {
    const patches: unknown[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
        const path = new URL(String(input), location.href).pathname;
        let body: unknown = { csrf_token: "csrf" };
        if (/\/(invites|bots|webhooks)$/.test(path)) body = [];
        if (path === "/api/servers/s1/safety")
          body = {
            mention_limit: null,
            blocked_name_words: [],
            wait_minutes: null,
            min_account_age_days: null,
            flagged_members: [],
          };
        if (path === "/api/servers/s1" && init.method === "PATCH") {
          const sent = JSON.parse(String(init.body)) as { accent: string };
          patches.push(sent);
          body = { ...manager, accent: sent.accent || null };
        }
        return Promise.resolve(
          new Response(JSON.stringify(body), {
            status: 200,
            headers: { "Content-Type": "application/json" },
          }),
        );
      }),
    );
    return patches;
  }

  it("is saved, and removed again", async () => {
    const patches = stubPatches();
    await open(manager);
    await expect.element(remove()).not.toBeInTheDocument();
    await hex().fill("#3AA89F");
    await userEvent.keyboard("{Enter}");
    await expect.element(remove()).toBeVisible();
    // Left, the field shows the colour as it is saved.
    await userEvent.tab();
    expect(patches).toEqual([{ accent: "#3aa89f" }]);
    await expect.element(hex()).toHaveValue("#3aa89f");
    await remove().click();
    await expect.element(remove()).not.toBeInTheDocument();
    expect(patches.at(-1)).toEqual({ accent: "" });
  });
});

// GEL-157: new members wait, and young accounts with them.
it("saves the waiting period and the account age, Aus as null (GEL-157)", async () => {
  const puts = stubSafety((sent) => [
    200,
    { ...(sent as object), flagged_members: [] },
  ]);
  await open({ ...SERVER, permissions: ["manage_server"] });
  const wait = () =>
    safety().getByRole("combobox", { name: "Wartezeit für neue Mitglieder" });
  const age = () =>
    safety().getByRole("combobox", { name: "Konto muss älter sein als" });

  await expect.element(wait()).toHaveDisplayValue("Aus");
  await expect.element(age()).toHaveDisplayValue("7 Tage");
  await wait().selectOptions("10 Minuten");
  await age().selectOptions("Aus");
  await safety().getByRole("button", { name: "Speichern" }).click();

  await expect.element(safety().getByText("Gespeichert.")).toBeVisible();
  expect(puts).toEqual([
    {
      mention_limit: 20,
      blocked_name_words: ["spam"],
      wait_minutes: 10,
      min_account_age_days: null,
    },
  ]);
  await expect.element(wait()).toHaveDisplayValue("10 Minuten");
  await expect.element(age()).toHaveDisplayValue("Aus");
});

it("shows what keeps the safety settings from saving under the field (GEL-154)", async () => {
  const puts = stubSafety(() => [
    422,
    {
      error: "validation_failed",
      message: "invalid",
      fields: { blocked_name_words: "too_many" },
    },
  ]);
  await open({ ...SERVER, permissions: ["manage_server"] });
  await expect.element(limitField()).toHaveValue("20");

  // Out of range: said before anything is sent.
  await limitField().fill("3");
  await safety().getByRole("button", { name: "Speichern" }).click();
  await expect
    .element(limitField())
    .toHaveAccessibleDescription(
      "Gib eine Zahl von 5 bis 100 ein oder lass das Feld leer.",
    );
  expect(puts).toEqual([]);

  // The server's refusal, under the field it names.
  await limitField().fill("5");
  await safety().getByRole("button", { name: "Speichern" }).click();
  await expect
    .element(wordsField())
    .toHaveAccessibleDescription("Höchstens 100 Wörter.");
  expect(puts).toHaveLength(1);
});

// GEL-121: several members at once, a requester's account, and what a ban
// does not stop.

type Call = { method: string; path: string; body: unknown };
const SAFETY = {
  mention_limit: null,
  blocked_name_words: [],
  flagged_members: [],
};

/** Answers each request by `route` (status and body); a list read the
 * route leaves out is empty. Returns every write the page sent. */
function stubApi(route: (call: Call) => [number, unknown] | undefined) {
  const writes: Call[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
      const path = new URL(String(input), location.href).pathname;
      const method = init.method ?? "GET";
      // A picture (a Blob) stays as it was sent.
      const body: unknown =
        typeof init.body === "string" ? JSON.parse(init.body) : init.body;
      const call = { method, path, body };
      if (method !== "GET") writes.push(call);
      const [status, answer] =
        route(call) ??
        (method !== "GET"
          ? [200, { csrf_token: "csrf" }]
          : path === "/api/servers/s1/safety"
            ? [200, SAFETY]
            : path === "/api/servers/s1/flags"
              ? [200, { total: 0, flags: [] }]
              : /\/(bans|invites|join-requests|joins|bots|webhooks)$/.test(path)
                ? [200, []]
                : [200, { csrf_token: "csrf" }]);
      return Promise.resolve(
        status === 204
          ? new Response(null, { status })
          : new Response(JSON.stringify(answer), {
              status,
              headers: { "Content-Type": "application/json" },
            }),
      );
    }),
  );
  return writes;
}

const role = (id: string, name: string, position: number): ServerRole => ({
  id,
  server_id: "s1",
  name,
  color: "blue",
  color2: null,
  icon: null,
  permissions: [],
  position,
  hoist: false,
  mentionable: false,
  self_assignable: false,
  description: null,
  created_at: "2026-09-13T00:00:00Z",
});
const person = (user_id: string, name: string, role_ids: string[] = []) =>
  ({
    user_id,
    name,
    username: name.toLowerCase(),
    avatar_url: null,
    nickname: null,
    server_avatar_url: null,
    joined_at: "2026-09-13T00:00:00Z",
    deactivated: false,
    bot: false,
    role: user_id === "lena" ? "owner" : "member",
    role_ids,
  }) satisfies Member;

/** u1 (Mira) holds `permissions` by the top role; Tom holds it too, so
 * ranks as high as she does. */
function moderated(permissions: Permission[]): ServerDetail {
  return {
    ...SERVER,
    permissions,
    roles: [
      { ...role("r-mod", "Moderation", 0), permissions },
      role("r-reg", "Stammgäste", 1),
    ],
    members: [
      person("lena", "Lena"),
      person("u1", "Mira", ["r-mod"]),
      person("u2", "Jonas"),
      person("u3", "Ada", ["r-reg"]),
      person("u4", "Tom", ["r-mod"]),
    ],
  };
}

const members = () => page.getByRole("region", { name: /^Mitglieder/ });
const checkbox = (name: string) =>
  members().getByRole("checkbox", { name: `${name} auswählen` });
const bar = () => page.getByRole("group", { name: "Ausgewählte Mitglieder" });

it("offers a checkbox only on members ranked below the caller (GEL-121)", async () => {
  stubApi(() => undefined);
  await open(moderated(["moderate_members"]));

  await expect.element(checkbox("Jonas")).toBeVisible();
  await expect.element(checkbox("Ada")).toBeVisible();
  for (const name of ["Lena", "Mira", "Tom"])
    await expect.element(checkbox(name)).not.toBeInTheDocument();
  await expect.element(bar()).not.toBeInTheDocument();

  await checkbox("Jonas").click();
  await expect.element(bar().getByText("1 ausgewählt")).toBeVisible();
  // Without manage_server there is no role to give.
  await expect
    .element(bar().getByRole("button", { name: "Rollen zuweisen" }))
    .not.toBeInTheDocument();
  await bar().getByRole("button", { name: "Auswahl aufheben" }).click();
  await expect.element(bar()).not.toBeInTheDocument();
  await expect.element(checkbox("Jonas")).not.toBeChecked();
});

it("bans the selected in one request and names whom the server refused (GEL-121)", async () => {
  const writes = stubApi(({ method, path }) =>
    method === "POST" && path === "/api/servers/s1/bans"
      ? [200, { banned: ["u2"], refused: ["u3"] }]
      : undefined,
  );
  await open(moderated(["moderate_members"]));

  await checkbox("Jonas").click();
  await checkbox("Ada").click();
  await expect.element(bar().getByText("2 ausgewählt")).toBeVisible();
  await bar().getByRole("button", { name: "Sperren" }).click();

  const dialog = page.getByRole("alertdialog", {
    name: "2 Mitglieder sperren",
  });
  await expect.element(dialog.getByText("Jonas")).toBeVisible();
  await expect.element(dialog.getByText("Ada")).toBeVisible();
  await dialog
    .getByRole("textbox", { name: "Grund (optional)" })
    .fill(" Spam ");
  await dialog.getByRole("radio", { name: "Letzte Stunde" }).click();
  await dialog.getByRole("button", { name: "Sperren" }).click();

  await expect
    .element(members().getByText("Nicht möglich bei: Ada"))
    .toBeVisible();
  expect(writes.filter((call) => call.path === "/api/servers/s1/bans")).toEqual(
    [
      {
        method: "POST",
        path: "/api/servers/s1/bans",
        body: {
          user_ids: ["u2", "u3"],
          reason: "Spam",
          delete_messages_seconds: 3600,
        },
      },
    ],
  );
  // The banned left the list; the selection is gone.
  await expect
    .element(members().getByRole("listitem").filter({ hasText: "Jonas" }))
    .not.toBeInTheDocument();
  await expect.element(bar()).not.toBeInTheDocument();
  await expect.element(checkbox("Ada")).not.toBeChecked();
});

it("removes the selected in one request, a reason only when typed (GEL-121)", async () => {
  const writes = stubApi(({ method, path }) =>
    method === "POST" && path === "/api/servers/s1/kicks"
      ? [200, { kicked: ["u2"], refused: [] }]
      : undefined,
  );
  await open(moderated(["moderate_members"]));

  await checkbox("Jonas").click();
  await bar().getByRole("button", { name: "Entfernen" }).click();
  const dialog = page.getByRole("alertdialog", {
    name: "1 Mitglied entfernen",
  });
  await expect.element(dialog.getByRole("radiogroup")).not.toBeInTheDocument();
  await dialog.getByRole("button", { name: "Entfernen" }).click();

  await expect
    .element(members().getByRole("listitem").filter({ hasText: "Jonas" }))
    .not.toBeInTheDocument();
  await expect.element(checkbox("Ada")).not.toBeChecked();
  await expect.element(bar()).not.toBeInTheDocument();
  expect(
    writes.filter((call) => call.path === "/api/servers/s1/kicks"),
  ).toEqual([
    {
      method: "POST",
      path: "/api/servers/s1/kicks",
      body: { user_ids: ["u2"] },
    },
  ]);
  await expect
    .element(members().getByText(/Nicht möglich bei/))
    .not.toBeInTheDocument();
});

it("gives the selected one role the caller may assign (GEL-121)", async () => {
  const server = moderated(["moderate_members", "manage_server"]);
  const writes = stubApi(({ method, path }) => {
    if (method === "POST" && path === "/api/roles/r-reg/members")
      return [200, { role_id: "r-reg", user_ids: ["u2", "u3"] }];
    // A role change reads the server list again.
    if (path === "/api/servers") return [200, [server]];
    return undefined;
  });
  await open(server);

  await checkbox("Jonas").click();
  await checkbox("Ada").click();
  await bar().getByRole("button", { name: "Rollen zuweisen" }).click();
  const dialog = page.getByRole("dialog", { name: "Rollen zuweisen" });
  const choice = dialog.getByRole("combobox", { name: "Rolle" });
  // Moderation is Mira's own rank: not hers to give.
  await expect.element(choice).toHaveValue("r-reg");
  await expect
    .element(choice.getByRole("option", { name: "Moderation" }))
    .not.toBeInTheDocument();
  await dialog.getByRole("button", { name: "Zuweisen" }).click();

  // Both stay members, and neither stays selected.
  await expect.element(checkbox("Jonas")).not.toBeChecked();
  await expect.element(checkbox("Ada")).not.toBeChecked();
  await expect.element(bar()).not.toBeInTheDocument();
  expect(writes.filter((call) => call.path.startsWith("/api/roles/"))).toEqual([
    {
      method: "POST",
      path: "/api/roles/r-reg/members",
      body: { add: ["u2", "u3"], remove: [] },
    },
  ]);
});

it("bans the account behind a join request and takes the request off the queue (GEL-121)", async () => {
  let requests = [
    {
      user_id: "kai",
      name: "Kai",
      avatar_url: null,
      message: "",
      created_at: "2026-09-13T00:00:00Z",
    },
  ];
  const writes = stubApi(({ method, path }) => {
    if (path === "/api/servers/s1/join-requests") return [200, requests];
    if (method === "POST" && path === "/api/servers/s1/ban") {
      // The server deletes the request with the ban.
      requests = [];
      return [204, null];
    }
    return undefined;
  });
  await open(moderated(["moderate_members"]), true);

  const queue = page.getByRole("list", { name: "Beitrittsanfragen" });
  await queue.getByRole("button", { name: "Sperren" }).click();
  const dialog = page.getByRole("alertdialog", { name: "Kai sperren?" });
  await expect
    .element(dialog.getByRole("radiogroup", { name: "Nachrichten löschen" }))
    .toBeVisible();
  await dialog.getByRole("button", { name: "Sperren" }).click();

  await expect.element(page.getByText("Keine offenen Anfragen.")).toBeVisible();
  expect(writes.filter((call) => call.path.endsWith("/ban"))).toEqual([
    {
      method: "POST",
      path: "/api/servers/s1/ban",
      body: { user_id: "kai", delete_messages_seconds: 0 },
    },
  ]);
});

const BAN = {
  user_id: "u9",
  name: "Bea",
  avatar_url: null,
  banned_by: "u1",
  banned_at: "2026-09-13T00:00:00Z",
  banned_by_name: "Mira",
  reason: null,
};
const bansRegion = () => page.getByRole("region", { name: "Gesperrte Konten" });
const revokeAll = () =>
  bansRegion().getByRole("button", {
    name: "Alle aktiven Einladungslinks widerrufen",
  });

it("says what a ban does not stop, and revokes every live invite link after asking (GEL-121)", async () => {
  const live = ["abc", "def"];
  const writes = stubApi(({ method, path }) => {
    if (path === "/api/servers/s1/bans") return [200, [BAN]];
    if (method === "GET" && path === "/api/servers/s1/invites")
      return [
        200,
        live.map((code) => ({
          code,
          server_id: "s1",
          creator_id: "u1",
          creator_name: "Mira",
          creator_avatar_url: null,
          role_ids: [],
          admits_directly: false,
          created_at: "2026-09-13T00:00:00Z",
          expires_at: null,
          max_uses: null,
          uses: 0,
        })),
      ];
    if (method === "DELETE") return [204, null];
    return undefined;
  });
  await open(moderated(["moderate_members", "manage_server"]));

  await expect
    .element(
      bansRegion().getByText(
        "Eine Sperre gilt für das Konto. Gelabber speichert dafür keine IP-Adressen oder Gerätedaten. Mit einem zweiten Konto kann jemand über einen noch gültigen Einladungslink wieder beitreten.",
      ),
    )
    .toBeVisible();
  await revokeAll().click();
  const question = page.getByRole("alertdialog", {
    name: "Alle aktiven Einladungslinks widerrufen?",
  });
  await expect
    .element(
      question.getByText(
        "Wer einen dieser Links hat, kann damit nicht mehr beitreten.",
      ),
    )
    .toBeVisible();
  await question.getByRole("button", { name: "Widerrufen" }).click();

  await expect
    .element(bansRegion().getByText("2 Einladungslinks widerrufen"))
    .toBeVisible();
  expect(writes.filter((call) => call.method === "DELETE")).toEqual([
    { method: "DELETE", path: "/api/invites/abc", body: undefined },
    { method: "DELETE", path: "/api/invites/def", body: undefined },
  ]);

  live.length = 0;
  await revokeAll().click();
  await page
    .getByRole("alertdialog", {
      name: "Alle aktiven Einladungslinks widerrufen?",
    })
    .getByRole("button", { name: "Widerrufen" })
    .click();
  await expect
    .element(bansRegion().getByText("Keine aktiven Einladungslinks"))
    .toBeVisible();
});

it("offers no invite revocation without manage_server (GEL-121)", async () => {
  stubApi(({ path }) =>
    path === "/api/servers/s1/bans" ? [200, [BAN]] : undefined,
  );
  await open(moderated(["moderate_members"]));
  await expect.element(bansRegion().getByText("Bea")).toBeVisible();
  await expect.element(revokeAll()).not.toBeInTheDocument();
});

it("offers no invite revocation while nobody is banned (GEL-121)", async () => {
  stubApi(() => undefined);
  await open(moderated(["moderate_members", "manage_server"]));
  await expect
    .element(bansRegion().getByText("Niemand ist gesperrt."))
    .toBeVisible();
  await expect.element(revokeAll()).not.toBeInTheDocument();
});

it("sets the AFK channel and the time at once (GEL-198)", async () => {
  const voice = (id: string, name: string, kind = "voice") =>
    ({ id, name, kind }) as Channel;
  const server: ServerDetail = {
    ...SERVER,
    role: "owner",
    channels: [
      voice("c1", "allgemein", "text"),
      voice("c2", "Sofa"),
      voice("c3", "Pause"),
    ],
    afk_channel_id: null,
    afk_timeout_s: 900,
    system_channel_id: null,
  };
  const sent: unknown[] = [];
  vi.stubGlobal("fetch", async (_url: string, init?: RequestInit) => {
    if (init?.method !== "PATCH") return new Response("{}", { status: 404 });
    const body = JSON.parse(String(init.body)) as Partial<ServerDetail>;
    sent.push(body);
    Object.assign(server, body);
    return Response.json(server);
  });
  await open(server);
  const channel = page.getByLabelText("AFK-Kanal");
  const time = page.getByLabelText("Zeit bis AFK");
  const names = [...channel.element().querySelectorAll("option")].map(
    (option) => option.textContent,
  );
  expect(names).toEqual(["Keiner", "Sofa", "Pause"]);
  await expect.element(time).toBeDisabled();
  await expect.element(time).toHaveValue("900");

  await channel.selectOptions("Pause");
  await expect.element(time).toBeEnabled();
  await time.selectOptions("5 Minuten");
  await expect
    .poll(() => sent)
    .toEqual([{ afk_channel_id: "c3" }, { afk_timeout_s: 300 }]);
});

it("switches the welcome messages on and off and picks their channel (GEL-138)", async () => {
  const text = (id: string, name: string, limited = false) =>
    ({ id, name, kind: "text", limited }) as Channel;
  const server: ServerDetail = {
    ...SERVER,
    role: "owner",
    channels: [
      text("c1", "team", true),
      text("c2", "allgemein"),
      { ...text("c3", "Sofa"), kind: "voice" },
    ],
  };
  const sent: unknown[] = [];
  vi.stubGlobal("fetch", async (_url: string, init?: RequestInit) => {
    if (init?.method !== "PATCH") return new Response("{}", { status: 404 });
    const body = JSON.parse(String(init.body)) as { system_channel_id: string };
    sent.push(body.system_channel_id);
    server.system_channel_id = body.system_channel_id || null;
    return Response.json(server);
  });
  await open(server);
  const lines = page.getByRole("switch", { name: /^Willkommensnachrichten/ });
  const channel = page.getByLabelText("Kanal für Willkommensnachrichten");
  const note = page.getByText("Neue Mitglieder sehen die Zeile nicht", {
    exact: false,
  });
  await expect.element(lines).not.toBeChecked();
  await expect.element(channel).not.toBeInTheDocument();

  // On with the first channel that new members see.
  await lines.click();
  await expect.element(channel).toHaveValue("c2");
  const names = [...channel.element().querySelectorAll("option")].map(
    (option) => option.textContent,
  );
  expect(names).toEqual(["team", "allgemein"]);
  await expect.element(note).not.toBeInTheDocument();

  await channel.selectOptions("team");
  await expect.element(note).toBeVisible();
  await lines.click();
  await expect.element(channel).not.toBeInTheDocument();
  await expect.poll(() => sent).toEqual(["c2", "c1", ""]);
});

it("writes the welcome text with a preview, saves and removes it (GEL-156)", async () => {
  const server: ServerDetail = {
    ...SERVER,
    role: "owner",
    channels: [
      {
        id: LOUNGE,
        name: "lounge",
        kind: "text",
        category_id: null,
      } as Channel,
    ],
  };
  const sent: string[] = [];
  stubApi(({ method, path, body }) => {
    if (method !== "PATCH" || path !== "/api/servers/s1") return undefined;
    const { welcome_text } = body as { welcome_text: string };
    sent.push(welcome_text);
    server.welcome = welcome_text
      ? { text: welcome_text, updated_at: `2026-12-22T10:00:0${sent.length}Z` }
      : null;
    return [200, server];
  });
  await open({ ...server });
  const form = page.getByRole("region", { name: "Allgemein" });
  const field = form.getByRole("combobox", { name: "Willkommenstext" });
  // After the name's, before the accent colour's.
  const save = form.getByRole("button", { name: "Speichern" }).nth(1);
  await field.fill("**Hallo** @Tom, schau in #lounge");
  const preview = () => document.querySelector(".server-text__preview");
  await expect
    .poll(() => preview()?.querySelector("strong")?.textContent)
    .toBe("Hallo");
  expect(preview()?.textContent).toContain("@Tom, schau in");
  await expect.element(form.getByText(/^\d+ \/ 2000 Zeichen$/)).toBeVisible();

  await save.click();
  await expect
    .poll(() => sent)
    .toEqual([`**Hallo** @Tom, schau in <#${LOUNGE}>`]);
  await expect.element(field).toHaveValue("**Hallo** @Tom, schau in #lounge");
  await expect
    .element(page.getByRole("button", { name: "Zurücksetzen" }))
    .not.toBeInTheDocument();

  await field.fill("");
  await save.click();
  await expect.poll(() => sent.at(-1)).toBe("");
  await expect.poll(preview).toBeNull();
});

it("does not send a welcome text over 2000 characters (GEL-156)", async () => {
  const sent: unknown[] = [];
  stubApi(({ method, body }) => {
    if (method === "PATCH") sent.push(body);
    return undefined;
  });
  await open({ ...SERVER, permissions: ["manage_server"] });
  const form = page.getByRole("region", { name: "Allgemein" });
  const field = form.getByRole("combobox", { name: "Willkommenstext" });
  await field.fill("a".repeat(2001));
  await expect.element(field).toHaveAttribute("aria-invalid", "true");
  await expect.element(form.getByText("2001 / 2000 Zeichen")).toBeVisible();
  await form.getByRole("button", { name: "Speichern" }).nth(1).click();
  await expect.element(field).toHaveFocus();
  expect(sent).toEqual([]);

  await page.getByRole("button", { name: "Zurücksetzen" }).click();
  await expect.element(field).toHaveValue("");
});

describe("the rules in the settings (GEL-160)", () => {
  const rules = page.getByRole("region", { name: "Regeln" });
  const field = rules.getByRole("combobox", { name: "Regeln" });
  const required = rules.getByRole("switch", {
    name: /^Mitglieder müssen die Regeln akzeptieren/,
  });
  const askAgain = rules.getByRole("button", { name: "Alle erneut fragen" });

  it("are written, required at first, and no longer once switched off", async () => {
    const server: ServerDetail = { ...SERVER, role: "owner", rules: null };
    const sent: unknown[] = [];
    stubApi(({ method, path, body }) => {
      if (method !== "PATCH" || path !== "/api/servers/s1") return undefined;
      sent.push(body);
      const { rules_text, rules_required } = body as UpdateServerInput;
      server.rules = {
        text: rules_text ?? server.rules!.text,
        required: rules_required ?? true,
        version: 1,
      };
      return [200, server];
    });
    await open({ ...server });
    await expect.element(required).not.toBeInTheDocument();
    await field.fill("**Seid nett**");
    await expect
      .element(rules.getByText(/^\d+ \/ 4000 Zeichen$/))
      .toBeVisible();
    await rules.getByRole("button", { name: "Speichern" }).click();
    await expect.element(required).toBeChecked();
    await expect.element(askAgain).toBeVisible();

    await required.click();
    await expect.element(required).not.toBeChecked();
    await expect.element(askAgain).not.toBeInTheDocument();
    await expect
      .poll(() => sent)
      .toEqual([{ rules_text: "**Seid nett**" }, { rules_required: false }]);
  });

  it("ask everyone again only for the owner, and only after a question", async () => {
    const written = { text: "Seid nett", required: true, version: 1 };
    const writes = stubApi(({ path }) =>
      path === "/api/servers/s1/rules/ask-again"
        ? [200, { ...written, version: 2 }]
        : undefined,
    );
    await open({ ...SERVER, role: "owner", rules: written });
    const question = page.getByRole("alertdialog", {
      name: "Alle erneut fragen?",
    });
    await askAgain.click();
    await question.getByRole("button", { name: "Abbrechen" }).click();
    await expect.element(question).not.toBeInTheDocument();
    expect(writes).toEqual([]);

    await askAgain.click();
    await question.getByRole("button", { name: "Alle erneut fragen" }).click();
    await expect.element(rules.getByText("Alle werden gefragt.")).toBeVisible();
    expect(writes.map(({ path }) => path)).toEqual([
      "/api/servers/s1/rules/ask-again",
    ]);
  });

  it("offer whoever manages the server no way to ask again", async () => {
    stubApi(() => undefined);
    await open({
      ...SERVER,
      permissions: ["manage_server"],
      rules: { text: "Seid nett", required: true, version: 1 },
    });
    await expect.element(required).toBeChecked();
    await expect.element(askAgain).not.toBeInTheDocument();
  });
});

it("uploads a picked server image only once its crop is applied (GEL-328)", async () => {
  const writes = stubApi(({ method, path }) =>
    method === "PUT" && path === "/api/servers/s1/icon"
      ? [200, { ...SERVER, icon_url: "/media/icons/s1.webp" }]
      : undefined,
  );
  await open({ ...SERVER, role: "owner", permissions: ["manage_server"] });
  const canvas = new OffscreenCanvas(400, 300);
  canvas.getContext("2d")!.fillRect(0, 0, 400, 300);
  await userEvent.upload(
    page.getByLabelText("Serverbild auswählen"),
    new File([await canvas.convertToBlob()], "bild.png", { type: "image/png" }),
  );
  const dialog = page.getByRole("dialog", { name: "Bild zuschneiden" });
  await expect.element(dialog).toBeVisible();
  const icon = () => writes.filter(({ path }) => path.endsWith("/icon"));
  expect(icon()).toEqual([]);

  await dialog.getByRole("button", { name: "Anwenden" }).click();
  await expect.poll(() => icon().length).toBe(1);
  const image = await createImageBitmap(icon()[0]!.body as Blob);
  expect([image.width, image.height]).toEqual([256, 256]);
});

it("uploads a banner cropped to 3:1, shows it and removes it (GEL-130)", async () => {
  const manager = { ...SERVER, permissions: ["manage_server" as const] };
  const canvas = new OffscreenCanvas(400, 300);
  canvas.getContext("2d")!.fillRect(0, 0, 400, 300);
  const picture = await canvas.convertToBlob();
  const stored = URL.createObjectURL(picture);
  onTestFinished(() => URL.revokeObjectURL(stored));
  const writes = stubApi(({ method, path }) =>
    path === "/api/servers/s1/banner"
      ? [200, { ...manager, banner_url: method === "PUT" ? stored : null }]
      : undefined,
  );
  await open(manager);
  const banner = page.getByRole("group", { name: "Banner" });
  await expect
    .element(banner.getByText("Wer einen Einladungslink hat", { exact: false }))
    .toBeVisible();
  const remove = banner.getByRole("button", { name: "Entfernen" });
  await expect.element(remove).not.toBeInTheDocument();

  await userEvent.upload(
    page.getByLabelText("Banner auswählen"),
    new File([picture], "bild.png", { type: "image/png" }),
  );
  await page
    .getByRole("dialog", { name: "Bild zuschneiden" })
    .getByRole("button", { name: "Anwenden" })
    .click();
  await expect.element(remove).toBeVisible();
  const image = await createImageBitmap(writes[0]!.body as Blob);
  expect([image.width, image.height]).toEqual([960, 320]);
  expect(banner.element().querySelector("img")!.src).toBe(stored);

  await remove.click();
  await expect.poll(() => banner.element().querySelector("img")).toBeNull();
  await expect.element(remove).not.toBeInTheDocument();
  expect(writes.map(({ method }) => method)).toEqual(["PUT", "DELETE"]);
});

const descriptionField = () =>
  page
    .getByRole("region", { name: "Allgemein" })
    .getByRole("textbox", { name: "Beschreibung" });
// The first of two: the other saves the welcome text (GEL-156).
const saveGeneral = () =>
  page
    .getByRole("region", { name: "Allgemein" })
    .getByRole("button", { name: "Speichern" })
    .first()
    .click();

it("saves the description alone, in one line (GEL-130)", async () => {
  const manager = {
    ...SERVER,
    description: "Filme.",
    permissions: ["manage_server" as const],
  };
  const writes = stubApi(({ method, path, body }) =>
    method === "PATCH" && path === "/api/servers/s1"
      ? [200, { ...manager, ...(body as object) }]
      : undefined,
  );
  await open(manager);
  await expect.element(descriptionField()).toHaveValue("Filme.");
  await descriptionField().fill("Jeden Freitag\nein Film.");
  await expect
    .element(descriptionField())
    .toHaveValue("Jeden Freitag ein Film.");
  await saveGeneral();
  await expect
    .element(page.getByRole("button", { name: "Zurücksetzen" }))
    .not.toBeInTheDocument();
  expect(writes.map(({ body }) => body)).toEqual([
    { description: "Jeden Freitag ein Film." },
  ]);

  await descriptionField().fill("a".repeat(301));
  await saveGeneral();
  await expect
    .element(descriptionField())
    .toHaveAccessibleDescription(/Die Beschreibung ist zu lang\./);
  expect(writes).toHaveLength(1);
  await page.getByRole("button", { name: "Zurücksetzen" }).click();
  await expect
    .element(descriptionField())
    .toHaveValue("Jeden Freitag ein Film.");
});

it("says why a listed server keeps its description (GEL-130)", async () => {
  const manager = {
    ...SERVER,
    description: "Filme.",
    permissions: ["manage_server" as const],
  };
  stubApi(({ method }) =>
    method === "PATCH"
      ? [
          422,
          {
            error: "validation_failed",
            message: "",
            fields: { description: "required" },
          },
        ]
      : undefined,
  );
  await open(manager);
  await descriptionField().fill("");
  await saveGeneral();
  await expect
    .element(descriptionField())
    .toHaveAccessibleDescription(
      /Im Verzeichnis braucht der Server eine Beschreibung\./,
    );
  await expect.element(descriptionField()).toHaveValue("");
});

it("ticks the owner's first step once the settings were open (GEL-115)", async () => {
  useKeptSteps.setState({ byUser: {} });
  await open({
    ...SERVER,
    role: "owner",
    owner_id: "u1",
    created_at: new Date().toISOString(),
  });
  await expect
    .poll(() => useKeptSteps.getState().byUser.u1?.s1?.openedSettings)
    .toBe(true);
});

// GEL-134: unsaved forms, and the server's name before it is gone.

const nameField = () =>
  page
    .getByRole("region", { name: "Allgemein" })
    .getByRole("textbox", { name: "Servername" });
const question = () =>
  page.getByRole("alertdialog", { name: "Änderungen verwerfen?" });
const closeSettings = () =>
  page.getByRole("button", { name: "Einstellungen schließen" }).click();

it("asks before it leaves with an unsaved name", async () => {
  stubApi(() => undefined);
  useLastChannel.getState().remember("u1", "s1", "c9");
  const router = await open({ ...SERVER, permissions: ["manage_server"] });
  await nameField().fill("Küche");

  await closeSettings();
  await question().getByRole("button", { name: "Abbrechen" }).click();
  await expect.element(question()).not.toBeInTheDocument();
  expect(router.state.location.pathname).toBe("/s/s1/settings");
  await expect.element(nameField()).toHaveValue("Küche");

  await closeSettings();
  await question().getByRole("button", { name: "Verwerfen" }).click();
  await expect.poll(() => router.state.location.pathname).toBe("/s/s1/c/c9");
});

it("asks once for several unsaved forms", async () => {
  stubSafety(() => [200, {}]);
  useLastChannel.getState().remember("u1", "s1", "c9");
  const router = await open({ ...SERVER, permissions: ["manage_server"] });
  await expect.element(limitField()).toHaveValue("20");
  await nameField().fill("Küche");
  await limitField().fill("30");

  await closeSettings();
  await question().getByRole("button", { name: "Verwerfen" }).click();
  await expect.poll(() => router.state.location.pathname).toBe("/s/s1/c/c9");
  await expect.element(question()).not.toBeInTheDocument();
});

it("has the browser ask before the tab closes on an unsaved name", async () => {
  stubApi(() => undefined);
  // A tab of its own, so the test's own page stays where it is.
  const frame = document.createElement("iframe");
  const loaded = new Promise((resolve) => (frame.onload = resolve));
  frame.src = "/inter-license.txt";
  document.body.append(frame);
  await loaded;
  const tab = frame.contentWindow!;
  tab.history.replaceState(null, "", "/s/s1/settings");
  const history = createBrowserHistory({ window: tab });
  const closing = () => {
    const event = new Event("beforeunload", { cancelable: true });
    tab.dispatchEvent(event);
    return event.defaultPrevented;
  };
  try {
    await open({ ...SERVER, permissions: ["manage_server"] }, false, history);
    await expect.element(nameField()).toHaveValue("Wohnzimmer");
    expect(closing()).toBe(false);
    await nameField().fill("Küche");
    await expect.poll(closing).toBe(true);
    await page.getByRole("button", { name: "Zurücksetzen" }).click();
    await expect.poll(closing).toBe(false);
  } finally {
    history.destroy();
    frame.remove();
  }
});

it("resets a form to the saved values, and then leaves without a question", async () => {
  stubSafety(() => [200, {}]);
  useLastChannel.getState().remember("u1", "s1", "c9");
  const router = await open({ ...SERVER, permissions: ["manage_server"] });
  const reset = page.getByRole("button", { name: "Zurücksetzen" });
  await expect.element(limitField()).toHaveValue("20");
  await expect.element(reset).not.toBeInTheDocument();

  await nameField().fill("Küche");
  await reset.click();
  await expect.element(nameField()).toHaveValue("Wohnzimmer");
  await limitField().fill("3");
  await reset.click();
  await expect.element(limitField()).toHaveValue("20");
  await expect.element(reset).not.toBeInTheDocument();

  await closeSettings();
  await expect.poll(() => router.state.location.pathname).toBe("/s/s1/c/c9");
});

it("has nothing unsaved once the name is saved", async () => {
  const manager = { ...SERVER, permissions: ["manage_server" as const] };
  stubApi(({ method, path, body }) =>
    method === "PATCH" && path === "/api/servers/s1"
      ? [200, { ...manager, ...(body as object) }]
      : undefined,
  );
  useLastChannel.getState().remember("u1", "s1", "c9");
  const router = await open(manager);
  await nameField().fill("Küche");
  await page
    .getByRole("region", { name: "Allgemein" })
    .getByRole("button", { name: "Speichern" })
    .first()
    .click();
  await expect
    .element(page.getByRole("button", { name: "Zurücksetzen" }))
    .not.toBeInTheDocument();
  await expect.element(nameField()).toHaveValue("Küche");

  await closeSettings();
  await expect.poll(() => router.state.location.pathname).toBe("/s/s1/c/c9");
});

const owned = (): ServerDetail => ({
  ...moderated([]),
  role: "owner",
  owner_id: "u1",
});
const confirmName = () =>
  page.getByRole("textbox", { name: "Name des Servers zur Bestätigung" });

/** Home, without a question about the unsaved name on the way. */
async function goesHome(router: Awaited<ReturnType<typeof open>>) {
  await expect.element(page.getByText("Start")).toBeVisible();
  expect(router.state.location.pathname).toBe("/");
  await expect.element(question()).not.toBeInTheDocument();
}

/** The page with an unsaved name, and the gateway's word to it. */
async function openWithGateway() {
  stubApi(() => undefined);
  const listeners: ((err: ErrFrame) => void)[] = [];
  const onErr = vi
    .spyOn(getGateway(), "onErr")
    .mockImplementation((listener) => {
      listeners.push(listener);
      return () => undefined;
    });
  onTestFinished(() => onErr.mockRestore());
  const router = await open(
    { ...SERVER, permissions: ["manage_server"] },
    false,
    undefined,
    () => {
      useRealtimeBridge("s1");
      return <Outlet />;
    },
  );
  await nameField().fill("Küche");
  return {
    router,
    say: (e: string) => listeners.at(-1)!({ op: "err", e, s: "s1" }),
  };
}

it.each(["kicked", "banned", "server_blocked"])(
  "goes home from an unsaved name when the gateway says %s",
  async (e) => {
    const { router, say } = await openWithGateway();
    say(e);
    await goesHome(router);
  },
);

it("takes an open question along when the user is removed", async () => {
  const { router, say } = await openWithGateway();
  await closeSettings();
  await expect.element(question()).toBeVisible();
  say("kicked");
  await goesHome(router);
});

it("asks only whether to leave the server, from its menu", async () => {
  stubApi(() => [204, null]);
  const router = await open(
    { ...SERVER, permissions: ["manage_server"] },
    false,
    undefined,
    () => {
      const leave = useLeaveFromMenu();
      return (
        <>
          <button type="button" onClick={() => void leave(SERVER)}>
            Menü: Server verlassen
          </button>
          <Outlet />
        </>
      );
    },
  );
  await nameField().fill("Küche");

  await page.getByRole("button", { name: "Menü: Server verlassen" }).click();
  await page
    .getByRole("alertdialog", { name: "Server „Wohnzimmer“ verlassen?" })
    .getByRole("button", { name: "Verlassen" })
    .click();
  await goesHome(router);
});

it("deletes the server only once its exact name is typed", async () => {
  const writes = stubApi(({ method }) =>
    method === "DELETE" ? [204, null] : undefined,
  );
  const router = await open(owned());
  // Unsaved edits go with the server: no second question.
  await nameField().fill("Küche");
  await page.getByRole("button", { name: "Server löschen" }).click();
  const dialog = page.getByRole("dialog", {
    name: "Server „Wohnzimmer“ endgültig löschen?",
  });
  const submit = dialog.getByRole("button", { name: "Server löschen" });
  await expect.element(submit).toBeDisabled();
  await confirmName().fill("wohnzimmer");
  await expect.element(submit).toBeDisabled();
  await confirmName().fill(" Wohnzimmer ");
  await submit.click();

  await expect
    .poll(() => writes.filter((call) => call.method === "DELETE"))
    .toEqual([expect.objectContaining({ path: "/api/servers/s1" })]);
  await expect.poll(() => router.state.location.pathname).toBe("/");
});

it("hands the server to the member searched for, once its name is typed", async () => {
  const writes = stubApi(({ path }) =>
    path.endsWith("/transfer") ? [204, null] : undefined,
  );
  await open(owned());
  await page.getByRole("button", { name: "Übergeben…" }).click();
  const dialog = page.getByRole("dialog", { name: "Server übergeben" });
  const submit = dialog.getByRole("button", { name: "Übergeben" });
  // The name alone does not do: nobody is chosen yet.
  await confirmName().fill("Wohnzimmer");
  await expect.element(submit).toBeDisabled();

  await dialog
    .getByRole("combobox", { name: "Neuen Inhaber suchen" })
    .fill("jon");
  await expect
    .element(dialog.getByRole("option", { name: /Tom/ }))
    .not.toBeInTheDocument();
  await dialog.getByRole("option", { name: /Jonas/ }).click();
  await expect.element(dialog.getByText("@jonas")).toBeVisible();
  await submit.click();

  await expect
    .poll(() => writes.map(({ path, body }) => ({ path, body })))
    .toContainEqual({
      path: "/api/servers/s1/transfer",
      body: { user_id: "u2" },
    });
});

describe("the members of a big server", () => {
  const COUNT = 2000;
  const name = (n: number) => `Mitglied ${String(n).padStart(4, "0")}`;
  const ROLE: ServerRole = {
    id: "r1",
    name: "Eine Rolle mit einem langen Namen",
    color: "blue",
    position: 1,
    permissions: [],
  } as never;
  /** Every third holds the role, so its row wraps on a phone. */
  const people = (count: number): Member[] =>
    Array.from({ length: count }, (_, i) => ({
      user_id: `m${i + 1}`,
      name: name(i + 1),
      username: `m${i + 1}`,
      avatar_url: null,
      nickname: null,
      server_avatar_url: null,
      joined_at: "2026-09-13T00:00:00Z",
      deactivated: false,
      bot: false,
      role: "member" as const,
      role_ids: i % 3 === 0 ? [ROLE.id] : [],
    }));
  const checkbox = (n: number) =>
    page.getByRole("checkbox", { name: `${name(n)} auswählen` });
  const scroller = () => document.querySelector(".settings-scroll")!;
  const section = () => page.getByRole("region", { name: /^Mitglieder/ });
  const drawn = () =>
    section()
      .getByRole("listitem")
      .elements()
      .filter((row) => row.classList.contains("server-settings-row"));

  async function openBig(
    count = COUNT,
    // The other sections stay as they are while they load.
    answer: (path: string) => Promise<Response> = () => new Promise(() => {}),
  ) {
    vi.stubGlobal(
      "fetch",
      vi.fn((input: RequestInfo | URL) =>
        answer(new URL(String(input), location.href).pathname),
      ),
    );
    await open(
      {
        ...SERVER,
        owner_id: "u1",
        role: "owner",
        permissions: ["moderate_members"],
        roles: [ROLE],
        members: people(count),
      },
      false,
      undefined,
      () => (
        <div style={{ display: "flex", height: 600 }}>
          <Outlet />
        </div>
      ),
    );
    await expect.element(checkbox(1)).toBeInTheDocument();
  }

  /** Scrolls the page until the row of member `n` is in it. */
  async function scrollTo(n: number) {
    const list = section().element().querySelector(".server-settings-list")!;
    await expect
      .poll(() => {
        if (checkbox(n).query()) return true;
        const box = list.getBoundingClientRect();
        scroller().scrollBy({
          top:
            box.top +
            ((n - 0.5) / COUNT) * box.height -
            scroller().getBoundingClientRect().top -
            300,
        });
        return false;
      })
      .toBe(true);
  }

  it("draws the rows near the view only, from the first to the last", async () => {
    await openBig();
    expect(drawn().length).toBeLessThan(60);
    for (const n of [1000, COUNT]) {
      await scrollTo(n);
      await expect.element(checkbox(n)).toBeVisible();
      expect(drawn().length).toBeLessThan(60);
      const row = checkbox(n).element().closest("li")!;
      expect(row.getAttribute("aria-posinset")).toBe(String(n));
      expect(row.getAttribute("aria-setsize")).toBe(String(COUNT));
    }
  });

  it("draws every row of a server of up to 500", async () => {
    await openBig(500);
    expect(drawn()).toHaveLength(500);
  });

  it("keeps the selection of members out of view", async () => {
    await openBig();
    await checkbox(2).click();
    await scrollTo(1500);
    await checkbox(1500).click();
    await expect.element(page.getByText("2 ausgewählt")).toBeInTheDocument();
    await scrollTo(1000);
    // The row focused last stays, the one before it is gone.
    await expect.element(checkbox(2)).not.toBeInTheDocument();
    await scrollTo(2);
    await expect.element(checkbox(2)).toBeChecked();
  });

  it("finds a member far down", async () => {
    await openBig();
    await page
      .getByRole("searchbox", { name: "Mitglieder suchen" })
      .fill(name(1777));
    await expect.element(checkbox(1777)).toBeVisible();
    expect(drawn()).toHaveLength(1);
  });

  it("goes on by Tab from the focused row after it left the view", async () => {
    await openBig();
    await checkbox(5).click();
    await scrollTo(1000);
    expect(document.activeElement).toBe(checkbox(5).element());
    // Out of the row, past its date and its menu, or back.
    const reach = async (n: number, options?: { shift: boolean }) => {
      for (let i = 0; i < 4; i += 1) {
        await userEvent.tab(options);
        if (document.activeElement === checkbox(n).query()) break;
      }
      expect(document.activeElement).toBe(checkbox(n).element());
    };
    await reach(6);
    await reach(7);
    await expect.element(checkbox(7)).toBeInViewport();
    await reach(6, { shift: true });
    await reach(5, { shift: true });
    await reach(4, { shift: true });
  });

  it("is left and entered by Tab at its first and last member", async () => {
    await openBig();
    const lastFilter = section().getByRole("button", {
      name: "Inaktive Mitglieder entfernen…",
    });
    await scrollTo(1000);
    (lastFilter.element() as HTMLElement).focus({ preventScroll: true });
    await userEvent.tab();
    expect(document.activeElement).toBe(checkbox(1).element());
    // From the section below back into the list.
    (
      page
        .getByRole("heading", { name: "Gesperrte Konten" })
        .element() as HTMLElement
    ).focus({ preventScroll: true });
    await userEvent.tab({ shift: true });
    expect(
      document.activeElement!.closest("li")!.getAttribute("aria-posinset"),
    ).toBe(String(COUNT));
  });

  it("keeps a row's open menu while the page scrolls", async () => {
    await openBig();
    await section()
      .getByRole("button", { name: `Rollen für ${name(3)}` })
      .click();
    const menu = page.getByRole("dialog", { name: `Rollen für ${name(3)}` });
    await expect.element(menu).toBeVisible();
    scroller().scrollBy({ top: 40_000 });
    await expect.element(checkbox(3)).not.toBeInViewport();
    await expect.element(menu).toBeInTheDocument();
  });

  it("jumps to the section below the list and stays there", async () => {
    await openBig();
    const link = page
      .getByRole("navigation", { name: "Abschnitte" })
      .getByRole("link", { name: "Sperren" });
    await link.click();
    const heading = page.getByRole("heading", { name: "Gesperrte Konten" });
    await expect.element(heading).toHaveFocus();
    // The last rows are drawn above it now.
    await expect.element(checkbox(COUNT)).toBeInTheDocument();
    await expect.element(heading).toBeInViewport();
    await expect.element(link).toHaveAttribute("aria-current", "location");
  });

  it("holds the rows in view while wrapped ones above are measured", async () => {
    await page.viewport(390, 700);
    onTestFinished(() => page.viewport(1280, 800));
    await openBig();
    await scrollTo(1000);
    const heights = new Set(
      drawn().map((row) => row.getBoundingClientRect().height),
    );
    expect(heights.size).toBeGreaterThan(1);
    const top = (row: Element) => row.getBoundingClientRect().top;
    for (let step = 0; step < 15; step += 1) {
      const edge = top(scroller()) + 100;
      const row = drawn().find((each) => top(each) > edge)!;
      const before = top(row);
      const scrolled = new Promise((resolve) =>
        scroller().addEventListener("scroll", resolve, { once: true }),
      );
      scroller().scrollBy({ top: -100 });
      await scrolled;
      // The rows that came in above are measured before the next paint.
      for (let frame = 0; frame < 3; frame += 1)
        await new Promise(requestAnimationFrame);
      expect(Math.abs(top(row) - before - 100)).toBeLessThan(3);
    }
  });

  // In the section, and among its rows.
  for (const [where, down] of [
    ["at the heading", 0],
    ["far down the list", 5000],
  ] as const)
    it(`stays in place ${where} when a section above loads late`, async () => {
      let answer: (response: Response) => void = () => {};
      await openBig(COUNT, (path) =>
        path.endsWith("/invites")
          ? new Promise((resolve) => (answer = resolve))
          : new Promise(() => {}),
      );
      await page
        .getByRole("navigation", { name: "Abschnitte" })
        .getByRole("link", { name: "Mitglieder" })
        .click();
      const heading = page.getByRole("heading", { name: /^Mitglieder \(/ });
      await expect.element(heading).toHaveFocus();
      scroller().scrollBy({ top: down });
      const edge = scroller().getBoundingClientRect().top + 100;
      const top = (row: Element) => row.getBoundingClientRect().top;
      await expect
        .poll(() => drawn().some((row) => top(row) > edge && top(row) < 600))
        .toBe(true);
      const place = drawn()
        .find((each) => top(each) > edge)!
        .getAttribute("aria-posinset");
      const now = () =>
        top(document.querySelector(`[aria-posinset="${place}"]`)!);
      const before = now();
      const height = scroller().scrollHeight;
      answer(
        new Response(
          JSON.stringify(
            Array.from({ length: 20 }, (_, i) => ({
              code: `code${i}`,
              created_at: "2026-09-13T00:00:00Z",
              server_id: "s1",
              created_by: "u1",
              creator_name: "Mira",
              creator_avatar_url: null,
              role_ids: [],
              expires_at: null,
              max_uses: null,
              uses: 0,
            })),
          ),
          { status: 200, headers: { "Content-Type": "application/json" } },
        ),
      );
      await expect
        .poll(() => scroller().scrollHeight)
        .toBeGreaterThan(height + 300);
      await expect.poll(() => Math.abs(now() - before)).toBeLessThan(3);
    });
});
