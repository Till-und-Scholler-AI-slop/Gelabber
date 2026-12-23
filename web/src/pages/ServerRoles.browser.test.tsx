import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { useConfirm } from "../components/confirm.ts";
import { ALL_PERMISSIONS } from "../servers/permissions.ts";
import { serverKeys, useServer } from "../servers/queries.ts";
import type { Member, ServerDetail, ServerRole } from "../servers/types.ts";
import { applyVoiceJoin, resetVoiceRoster } from "../voice/roster.ts";
import { RolesEditor } from "./ServerRoles.tsx";

const created_at = "2026-12-01T00:00:00Z";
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
  created_at,
});
const member = (user_id: string, role_ids: string[]): Member => ({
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
// Max holds Moderation: below Admins, above Stammgäste and Gäste.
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
  created_at,
  role: "member",
  permissions: ["manage_server"],
  member_permissions: [],
  blocked: false,
  timeout_until: null,
  waiting_until: null,
  joins_pause: null,
  categories: [],
  channels: [],
  members: [member("lena", []), member("max", ["r-mod"])],
  roles: [
    role("r-admin", "Admins", 0),
    { ...role("r-mod", "Moderation", 1), permissions: ["manage_server"] },
    role("r-reg", "Stammgäste", 2),
    role("r-guest", "Gäste", 3),
  ],
  emoji: [],
  welcome: null,
  directory_join_mode: null,
  channel_notices: [],
  forums: true,
  rules: null,
};

const orders: unknown[] = [];
/** Each `PATCH /api/roles/{id}`: the role id and the body. */
const patches: [string, unknown][] = [];
/** Each `PATCH /api/servers/s1`: the body ("Alle Mitglieder"'s flags). */
const serverPatches: unknown[] = [];
/** The server the test starts from; a role PATCH answers with its role. */
let detail = SERVER;
/** Each `POST /api/roles/{id}/duplicate`: the role id and the body. */
const duplicates: [string, unknown][] = [];
/** The bodies of `POST /api/roles/{id}/members`, by role. */
const memberWrites: { role: string; body: unknown }[] = [];
/** The stub server's holders of each role, after the writes so far. */
const holdersOf = new Map<string, string[]>();

beforeEach(() => {
  orders.length = 0;
  patches.length = 0;
  serverPatches.length = 0;
  duplicates.length = 0;
  detail = SERVER;
  memberWrites.length = 0;
  holdersOf.clear();
  useSession.setState({
    status: "authenticated",
    user: { id: "max", name: "Max", email: "max@example.test" } as never,
  });
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
      const path = new URL(String(input), location.href).pathname;
      let body: unknown = { csrf_token: "csrf" };
      if (path === "/api/servers/s1/roles/order") {
        const { role_ids } = JSON.parse(String(init.body)) as {
          role_ids: string[];
        };
        orders.push(role_ids);
        body = role_ids.map((id, position) => ({
          ...SERVER.roles.find((r) => r.id === id)!,
          position,
        }));
      }
      if (path === "/api/servers/s1" && init.method === "PATCH") {
        const patch = JSON.parse(String(init.body)) as object;
        serverPatches.push(patch);
        body = { ...detail, ...patch };
      }
      const roleId = /^\/api\/roles\/([^/]+)$/.exec(path)?.[1];
      if (roleId && init.method === "PATCH") {
        const patch = JSON.parse(String(init.body)) as object;
        patches.push([roleId, patch]);
        body = { ...detail.roles.find((r) => r.id === roleId)!, ...patch };
      }
      const copied = /^\/api\/roles\/([^/]+)\/duplicate$/.exec(path)?.[1];
      if (copied && init.method === "POST") {
        const sent = JSON.parse(String(init.body)) as { name: string };
        duplicates.push([copied, sent]);
        const source = detail.roles.find((r) => r.id === copied)!;
        body = {
          ...source,
          id: "r-copy",
          name: sent.name,
          position: source.position + 1,
        };
      }
      const holders = path.match(/^\/api\/roles\/([^/]+)\/members$/);
      if (holders) {
        const sent = JSON.parse(String(init.body)) as {
          add: string[];
          remove: string[];
        };
        memberWrites.push({ role: holders[1]!, body: sent });
        const before =
          holdersOf.get(holders[1]!) ??
          TEAM.members
            .filter((m) => m.role_ids.includes(holders[1]!))
            .map((m) => m.user_id);
        const after = [...new Set([...before, ...sent.add])]
          .filter((id) => !sent.remove.includes(id))
          .sort();
        holdersOf.set(holders[1]!, after);
        body = { role_id: holders[1], user_ids: after };
      }
      return Promise.resolve(
        new Response(JSON.stringify(body), {
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
});

afterEach(() => {
  useSession.setState({ status: "anonymous", user: null });
  useConfirm.setState({ pending: null });
  resetVoiceRoster();
  vi.unstubAllGlobals();
});

/** The editor on the cached server, so an optimistic write shows. */
function Editor({ initial = "r-guest" }: { initial?: string }) {
  const { data } = useServer("s1");
  return data ? <RolesEditor server={data} initial={initial} /> : null;
}

/** The editor on `server` as `user`, open on the role `initial`, with the
 * dialogs. */
async function renderEditor(
  server: ServerDetail,
  initial: string,
  user = "max",
) {
  detail = server;
  useSession.setState({
    status: "authenticated",
    user: { id: user, name: user, email: `${user}@example.test` } as never,
  });
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(serverKeys.detail(user, scopeGeneration(), "s1"), server);
  await render(
    <QueryClientProvider client={client}>
      <Editor initial={initial} />
      <ConfirmHost />
    </QueryClientProvider>,
  );
}

/** A role's switch, by its label. */
const switchOf = (label: string) =>
  page.getByRole("switch", { name: new RegExp(`^${label}`) });

/** Max may edit Gäste, which may go live; Mira and Tom hold only Gäste, Kai
 * also Stammgäste, which may go live too. */
const LIVE: ServerDetail = {
  ...SERVER,
  members: [
    ...SERVER.members,
    member("mira", ["r-guest"]),
    member("tom", ["r-guest"]),
    member("kai", ["r-guest", "r-reg"]),
  ],
  roles: SERVER.roles.map((r) =>
    r.id === "r-guest" || r.id === "r-reg"
      ? { ...r, permissions: ["go_live"] }
      : r,
  ),
};

const names = () =>
  [...document.querySelectorAll(".roles-editor__name")].map(
    (name) => name.textContent,
  );

it("moves only roles below one's own, sending the whole order", async () => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(
    serverKeys.detail("max", scopeGeneration(), "s1"),
    SERVER,
  );
  await render(
    <QueryClientProvider client={client}>
      <Editor />
    </QueryClientProvider>,
  );

  // Max may not move Admins or his own Moderation, nor past it.
  await expect
    .element(page.getByRole("button", { name: "„Gäste“ nach oben" }))
    .toBeEnabled();
  expect(document.querySelector('[data-move^="r-admin:"]')).toBeNull();
  expect(document.querySelector('[data-move^="r-mod:"]')).toBeNull();
  await expect
    .element(page.getByRole("button", { name: "„Stammgäste“ nach oben" }))
    .toBeDisabled();
  await expect
    .element(page.getByRole("button", { name: "„Gäste“ nach unten" }))
    .toBeDisabled();

  await page.getByRole("button", { name: "„Gäste“ nach oben" }).click();

  expect(names()).toEqual([
    "Inhaber",
    "Admins",
    "Moderation",
    "Gäste",
    "Stammgäste",
    "Alle Mitglieder",
  ]);
  await expect
    .poll(() => orders)
    .toEqual([["r-admin", "r-mod", "r-guest", "r-reg"]]);
  // Gäste cannot go higher now: the focus stays on its row's other arrow.
  await expect
    .element(page.getByRole("button", { name: "„Gäste“ nach unten" }))
    .toHaveFocus();
});

it("asks before switching off a voice right of people in voice", async () => {
  applyVoiceJoin("s1", "mira", "v1");
  applyVoiceJoin("s1", "tom", "v1");
  await renderEditor(LIVE, "r-guest");

  await switchOf("Live gehen").click();
  const dialog = page.getByRole("alertdialog", {
    name: "„Live gehen“ für „Gäste“ abschalten?",
  });
  await expect
    .element(dialog)
    .toHaveAccessibleDescription(
      "2 Personen im Sprachkanal verlieren das Recht und werden sofort getrennt.",
    );
  await dialog.getByRole("button", { name: "Abbrechen" }).click();
  await vi.waitFor(() => expect(useConfirm.getState().pending).toBeNull());
  await expect.element(switchOf("Live gehen")).toBeChecked();

  // Only the confirmed click writes.
  await switchOf("Live gehen").click();
  await dialog.getByRole("button", { name: "Abschalten" }).click();
  await expect.element(switchOf("Live gehen")).not.toBeChecked();
  await expect.poll(() => patches).toEqual([["r-guest", { permissions: [] }]]);
});

it("does not ask when those in voice keep the right or own the server", async () => {
  applyVoiceJoin("s1", "kai", "v1");
  applyVoiceJoin("s1", "lena", "v1");
  await renderEditor(LIVE, "r-guest");

  await switchOf("Live gehen").click();
  await expect.poll(() => patches).toEqual([["r-guest", { permissions: [] }]]);
  expect(useConfirm.getState().pending).toBeNull();
});

it("asks before switching off Server verwalten on one's own role", async () => {
  // Max also holds Gäste; he keeps Server verwalten through Moderation.
  await renderEditor(
    {
      ...SERVER,
      members: [member("lena", []), member("max", ["r-mod", "r-guest"])],
      roles: SERVER.roles.map((r) =>
        r.id === "r-guest" ? { ...r, permissions: ["manage_server"] } : r,
      ),
    },
    "r-guest",
  );

  await switchOf("Server verwalten").click();
  const dialog = page.getByRole("alertdialog", {
    name: "„Server verwalten“ an deiner eigenen Rolle abschalten?",
  });
  await dialog.getByRole("button", { name: "Abschalten" }).click();
  await expect.poll(() => patches).toEqual([["r-guest", { permissions: [] }]]);
});

// GEL-103: Moderation, Gäste and Stammgäste may see channels, "Alle
// Mitglieder" too. Max holds Moderation; Mira and Tom hold only Gäste, Kai
// also Stammgäste.
const SEEING: ServerDetail = {
  ...LIVE,
  member_permissions: ["view_channels"],
  roles: LIVE.roles.map((r) =>
    r.id === "r-guest" || r.id === "r-reg" || r.id === "r-mod"
      ? { ...r, permissions: [...r.permissions, "view_channels"] }
      : r,
  ),
};

it("always asks before switching off Kanäle sehen on Alle Mitglieder", async () => {
  await renderEditor(SEEING, "base");

  await switchOf("Kanäle sehen").click();
  const dialog = page.getByRole("alertdialog", {
    name: "„Kanäle sehen“ ausschalten?",
  });
  await expect
    .element(dialog)
    .toHaveAccessibleDescription(
      "Mitglieder ohne eine Rolle mit „Kanäle sehen“ sehen dann keinen Kanal mehr, auch neue Mitglieder.",
    );
  await dialog.getByRole("button", { name: "Abbrechen" }).click();
  await vi.waitFor(() => expect(useConfirm.getState().pending).toBeNull());
  await expect.element(switchOf("Kanäle sehen")).toBeChecked();
  expect(serverPatches).toEqual([]);

  await switchOf("Kanäle sehen").click();
  await dialog.getByRole("button", { name: "Ausschalten" }).click();
  await expect.poll(() => serverPatches).toEqual([{ member_permissions: [] }]);
});

it("asks on a role only when members would then see no channel", async () => {
  const closed = { ...SEEING, member_permissions: [] };
  await renderEditor(closed, "r-guest");

  await switchOf("Kanäle sehen").click();
  const dialog = page.getByRole("alertdialog", {
    name: "„Kanäle sehen“ ausschalten?",
  });
  // Mira and Tom; Kai keeps it through Stammgäste.
  await expect
    .element(dialog)
    .toHaveAccessibleDescription("2 Mitglieder sehen dann keinen Kanal mehr.");
  await dialog.getByRole("button", { name: "Ausschalten" }).click();
  await expect
    .poll(() => patches)
    .toEqual([["r-guest", { permissions: ["go_live"] }]]);
});

it("does not ask on a role whose holders still see the channels", async () => {
  // Kai, the only one in Stammgäste, keeps it through Gäste.
  await renderEditor({ ...SEEING, member_permissions: [] }, "r-reg");

  await switchOf("Kanäle sehen").click();
  await expect
    .poll(() => patches)
    .toEqual([["r-reg", { permissions: ["go_live"] }]]);
  expect(useConfirm.getState().pending).toBeNull();
});

it("undoes the last switch and the last colour once", async () => {
  await renderEditor(SERVER, "r-reg");

  await switchOf("Server verwalten").click();
  await page.getByRole("button", { name: "Rückgängig" }).click();
  await expect.element(switchOf("Server verwalten")).not.toBeChecked();
  await expect
    .element(page.getByRole("status"))
    .toHaveTextContent("Gespeichert.");
  await expect
    .element(page.getByRole("button", { name: "Rückgängig" }))
    .not.toBeInTheDocument();

  await page.getByRole("radio", { name: "Grün" }).click();
  await page.getByRole("button", { name: "Rückgängig" }).click();
  await expect.element(page.getByRole("radio", { name: "Blau" })).toBeChecked();
  await expect
    .poll(() => patches)
    .toEqual([
      ["r-reg", { permissions: ["manage_server"] }],
      ["r-reg", { permissions: [] }],
      ["r-reg", { color: "green" }],
      ["r-reg", { color: "blue" }],
    ]);
});

// GEL-88. Max holds Moderation (manage_server); Kai holds Stammgäste and
// manages the server only through Helfer; Streamer carries go_live, which
// Max lacks.
const TEAM: ServerDetail = {
  ...SERVER,
  members: [
    member("lena", []),
    { ...member("max", ["r-mod"]), name: "Max" },
    { ...member("ari", ["r-admin"]), name: "Ari" },
    { ...member("kai", ["r-reg", "r-help"]), name: "Kai" },
    { ...member("mira", ["r-guest"]), name: "Mira" },
    { ...member("ada", []), name: "Ada" },
    { ...member("bo", []), name: "Bo Berger" },
  ],
  roles: [
    ...SERVER.roles,
    { ...role("r-help", "Helfer", 4), permissions: ["manage_server"] },
    { ...role("r-live", "Streamer", 5), permissions: ["go_live"] },
  ],
};

async function openTeam(user: string, initial: string) {
  useSession.setState({
    status: "authenticated",
    user: { id: user, name: user, email: `${user}@example.test` } as never,
  });
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(serverKeys.detail(user, scopeGeneration(), "s1"), TEAM);
  await render(
    <QueryClientProvider client={client}>
      <Editor initial={initial} />
    </QueryClientProvider>,
  );
}

const holderNames = () =>
  [...document.querySelectorAll(".role-members__name")].map(
    (name) => name.textContent,
  );

it("adds several members in one request and removes one in another", async () => {
  await openTeam("max", "r-guest");
  await page.getByRole("tab", { name: "Mitglieder (1)" }).click();
  expect(holderNames()).toEqual(["Mira"]);

  await page.getByRole("button", { name: "Mitglieder hinzufügen" }).click();
  const search = page.getByRole("searchbox", { name: "Mitglieder suchen" });
  await search.fill("BER");
  // The owner and who holds the role already are never offered.
  await expect
    .element(page.getByRole("checkbox", { name: "Ada" }))
    .not.toBeInTheDocument();
  await page.getByRole("checkbox", { name: "Bo Berger" }).click();
  await search.fill("");
  await expect
    .element(page.getByRole("checkbox", { name: "Mira" }))
    .not.toBeInTheDocument();
  await expect
    .element(page.getByRole("checkbox", { name: "Lena" }))
    .not.toBeInTheDocument();
  await page.getByRole("checkbox", { name: "Ada" }).click();
  await page.getByRole("button", { name: "2 hinzufügen" }).click();

  await expect
    .poll(() => memberWrites)
    .toEqual([{ role: "r-guest", body: { add: ["bo", "ada"], remove: [] } }]);
  await expect
    .element(page.getByRole("tab", { name: "Mitglieder (3)" }))
    .toBeInTheDocument();
  expect(holderNames()).toEqual(["Mira", "Ada", "Bo Berger"]);

  await page.getByRole("button", { name: "Mira entfernen" }).click();
  await expect.poll(() => memberWrites).toHaveLength(2);
  expect(memberWrites[1]).toEqual({
    role: "r-guest",
    body: { add: [], remove: ["mira"] },
  });
  await expect.poll(holderNames).toEqual(["Ada", "Bo Berger"]);
});

it("locks a role at or above one's own", async () => {
  await openTeam("max", "r-admin");
  await page.getByRole("tab", { name: "Mitglieder (1)" }).click();
  await expect
    .element(page.getByText(/^Diese Rolle steht nicht unter deiner höchsten/))
    .toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Mitglieder hinzufügen" }))
    .toBeDisabled();
  await expect
    .element(page.getByRole("button", { name: "Ari entfernen" }))
    .toBeDisabled();
});

it("disables adding a role with a right one lacks, saying so", async () => {
  await openTeam("max", "r-live");
  await page.getByRole("tab", { name: "Mitglieder (0)" }).click();
  await expect
    .element(page.getByRole("button", { name: "Mitglieder hinzufügen" }))
    .toBeDisabled();
  await expect.element(page.getByText("Hast du selbst nicht")).toBeVisible();
  await expect
    .element(page.getByText("Noch niemand hat diese Rolle."))
    .toBeVisible();
});

it("keeps one's own last Server verwalten", async () => {
  await openTeam("kai", "r-help");
  await page.getByRole("tab", { name: "Mitglieder (1)" }).click();
  await expect
    .element(page.getByRole("button", { name: "Kai entfernen" }))
    .toBeDisabled();
  await expect
    .element(
      page
        .getByRole("listitem")
        .filter({ hasText: "Kai" })
        .getByText(/^Du würdest dir „Server verwalten“ selbst/),
    )
    .toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Mitglieder hinzufügen" }))
    .toBeEnabled();
  expect(memberWrites).toEqual([]);
});

it("lists a role apart in the member list from its switch (GEL-321)", async () => {
  await renderEditor(SERVER, "r-guest");
  const hoist = page.getByRole("switch", {
    name: /In der Mitgliederliste getrennt anzeigen/,
  });
  await expect.element(hoist).not.toBeChecked();
  await hoist.click();
  await expect.element(hoist).toBeChecked();
  // Undone once, like a colour.
  await page.getByRole("button", { name: "Rückgängig" }).click();
  await expect.element(hoist).not.toBeChecked();
  await expect
    .poll(() => patches)
    .toEqual([
      ["r-guest", { hoist: true }],
      ["r-guest", { hoist: false }],
    ]);

  // A role above one's own stays as it is.
  await page.getByRole("button", { name: /^Admins/ }).click();
  await expect.element(hoist).toBeDisabled();
});

it("lets anyone mention a role from its switch (GEL-107)", async () => {
  await renderEditor(SERVER, "r-guest");
  const mentionable = page.getByRole("switch", {
    name: /Jeder darf diese Rolle erwähnen/,
  });
  await expect.element(mentionable).not.toBeChecked();
  await expect
    .element(
      page.getByText(
        "Sonst erreicht @Gäste nur, wer „@everyone und @here“ verwenden darf.",
      ),
    )
    .toBeVisible();
  await mentionable.click();
  await expect.element(mentionable).toBeChecked();
  // Undone once, like a colour.
  await page.getByRole("button", { name: "Rückgängig" }).click();
  await expect.element(mentionable).not.toBeChecked();
  await expect
    .poll(() => patches)
    .toEqual([
      ["r-guest", { mentionable: true }],
      ["r-guest", { mentionable: false }],
    ]);

  // A role above one's own stays as it is.
  await page.getByRole("button", { name: /^Admins/ }).click();
  await expect.element(mentionable).toBeDisabled();
});

it("lets members choose a role without permissions, and then takes none (GEL-163)", async () => {
  await renderEditor(SERVER, "r-guest");
  const option = switchOf("Mitglieder können diese Rolle selbst wählen");
  await expect.element(option).not.toBeChecked();
  await expect.element(switchOf("Server verwalten")).toBeEnabled();
  await option.click();
  await expect.element(option).toBeChecked();
  await expect.element(switchOf("Server verwalten")).toBeDisabled();
  await expect
    .element(
      page.getByText(
        "Mitglieder können diese Rolle selbst wählen. Schalte das zuerst aus, um ihr Rechte zu geben.",
      ),
    )
    .toBeVisible();

  const description = page.getByRole("textbox", { name: "Beschreibung" });
  await description.fill(" Für Spieleabende ");
  await userEvent.keyboard("{Enter}");
  await expect
    .poll(() => patches)
    .toEqual([
      ["r-guest", { self_assignable: true }],
      ["r-guest", { description: "Für Spieleabende" }],
    ]);
});

it("offers no choice of a role with permissions (GEL-163)", async () => {
  await renderEditor(LIVE, "r-guest");
  await expect
    .element(switchOf("Mitglieder können diese Rolle selbst wählen"))
    .toBeDisabled();
  await expect
    .element(page.getByText("Nur für Rollen ohne Rechte"))
    .toBeVisible();
});

it("duplicates a role below itself and opens the copy (GEL-323)", async () => {
  await renderEditor(SERVER, "r-reg");
  // Four roles: no filter field yet.
  await expect
    .element(page.getByRole("searchbox", { name: "Rollen filtern" }))
    .not.toBeInTheDocument();

  await page.getByRole("button", { name: "Rolle duplizieren" }).click();

  await expect
    .element(page.getByRole("heading", { name: "Stammgäste (Kopie)" }))
    .toBeInTheDocument();
  expect(duplicates).toEqual([["r-reg", { name: "Stammgäste (Kopie)" }]]);
  expect(names()).toEqual([
    "Inhaber",
    "Admins",
    "Moderation",
    "Stammgäste",
    "Stammgäste (Kopie)",
    "Gäste",
    "Alle Mitglieder",
  ]);
  await expect
    .element(page.getByRole("textbox", { name: "Name" }))
    .toHaveFocus();
});

it("does not duplicate a role above one's own or with a right one lacks", async () => {
  await openTeam("max", "r-admin");
  await expect
    .element(page.getByRole("button", { name: "Rolle duplizieren" }))
    .toBeDisabled();

  await page.getByRole("button", { name: /^Streamer/ }).click();
  await expect
    .element(page.getByRole("button", { name: "Rolle duplizieren" }))
    .toBeDisabled();
  await expect.element(page.getByText(/^Duplizieren geht nicht/)).toBeVisible();
  expect(duplicates).toEqual([]);
});

it("leaves a role without a colour and its dot (GEL-323)", async () => {
  await renderEditor(SERVER, "r-reg");
  await page.getByRole("radio", { name: "Keine Farbe" }).click();
  await expect
    .element(page.getByRole("radio", { name: "Keine Farbe" }))
    .toBeChecked();
  await expect.poll(() => patches).toEqual([["r-reg", { color: "none" }]]);
  const row = page.getByRole("button", { name: /^Stammgäste/ }).element();
  expect(row.querySelector(".role-dot")?.className).toBe(
    "role-dot role-dot--none",
  );
});

it("draws a role in a gradient of two colours and back (GEL-82)", async () => {
  await renderEditor(SERVER, "r-reg");
  await page.getByRole("radio", { name: "Verlauf" }).click();
  const second = page.getByRole("radiogroup", { name: "Zweite Farbe" });
  // It starts at the palette's colour after the first, blue.
  await expect
    .element(second.getByRole("radio", { name: "Grün" }))
    .toBeChecked();
  // The first colour is not offered again.
  await expect
    .element(second.getByRole("radio", { name: "Blau" }))
    .not.toBeInTheDocument();
  await second.getByRole("radio", { name: "Violett" }).click();
  await expect
    .element(second.getByRole("radio", { name: "Violett" }))
    .toBeChecked();
  // The first colour taking the second's place ends the gradient.
  const first = page.getByRole("radiogroup", { name: "Farbe", exact: true });
  await first.getByRole("radio", { name: "Violett" }).click();
  await expect
    .element(page.getByRole("radio", { name: "Einfarbig" }))
    .toBeChecked();
  await expect
    .poll(() => patches)
    .toEqual([
      ["r-reg", { color2: "green" }],
      ["r-reg", { color2: "violet" }],
      ["r-reg", { color: "violet", color2: "" }],
    ]);
  // A role without a colour has no gradient to offer.
  await first.getByRole("radio", { name: "Keine Farbe" }).click();
  await expect
    .element(page.getByRole("radio", { name: "Verlauf" }))
    .not.toBeInTheDocument();
});

it("clears the gradient with the colour, and undoes both (GEL-82)", async () => {
  await renderEditor(
    {
      ...SERVER,
      roles: SERVER.roles.map((r) =>
        r.id === "r-reg" ? { ...r, color2: "teal" as const } : r,
      ),
    },
    "r-reg",
  );
  await page.getByRole("radio", { name: "Keine Farbe" }).click();
  await page.getByRole("button", { name: "Rückgängig" }).click();
  await expect
    .element(page.getByRole("radio", { name: "Verlauf" }))
    .toBeChecked();
  await expect
    .poll(() => patches)
    .toEqual([
      ["r-reg", { color: "none", color2: "" }],
      ["r-reg", { color: "blue", color2: "teal" }],
    ]);
});

it("gives a role a standard emoji as its icon and takes it away (GEL-82)", async () => {
  await renderEditor(SERVER, "r-reg");
  await page.getByRole("button", { name: "Symbol wählen" }).click();
  const picker = page.getByRole("dialog", { name: "Rollensymbol" });
  await picker
    .getByRole("button", { name: "grinsendes Gesicht", exact: true })
    .click();
  await expect.element(picker).not.toBeInTheDocument();
  await expect
    .element(page.getByRole("img", { name: "Stammgäste" }).first())
    .toHaveTextContent("😀");
  await page.getByRole("button", { name: "Symbol entfernen" }).click();
  await expect
    .element(page.getByRole("button", { name: "Symbol entfernen" }))
    .not.toBeInTheDocument();
  await expect
    .poll(() => patches)
    .toEqual([
      ["r-reg", { icon: "😀" }],
      ["r-reg", { icon: "" }],
    ]);
});

it("filters ten roles by name, with no moving meanwhile (GEL-323)", async () => {
  const more = ["Spieler", "Gästebuch", "DJs", "Bots", "Presse", "Alumni"];
  await renderEditor(
    {
      ...SERVER,
      roles: [
        ...SERVER.roles,
        ...more.map((name, i) => role(`r-${i}`, name, 4 + i)),
      ],
    },
    "r-reg",
  );
  await expect
    .element(page.getByRole("button", { name: "„Gäste“ nach oben" }))
    .toBeInTheDocument();

  const filter = page.getByRole("searchbox", { name: "Rollen filtern" });
  await filter.fill("GAST");
  await expect
    .poll(names)
    .toEqual([
      "Inhaber",
      "Stammgäste",
      "Gäste",
      "Gästebuch",
      "Alle Mitglieder",
    ]);
  expect(document.querySelector("[data-move]")).toBeNull();

  await filter.fill("xyz");
  await expect
    .element(page.getByText("Keine Rolle passt zu „xyz“"))
    .toBeVisible();
  expect(names()).toEqual(["Inhaber", "Alle Mitglieder"]);
});

// The Administrator switch (GEL-319).

/** Lena owns the server; Gäste may send files. */
const OWNED: ServerDetail = {
  ...SERVER,
  role: "owner",
  permissions: ALL_PERMISSIONS,
  roles: SERVER.roles.map((r) =>
    r.id === "r-guest" ? { ...r, permissions: ["send_files"] } : r,
  ),
};

it("offers Administrator on custom roles only, never on Alle Mitglieder", async () => {
  await renderEditor(OWNED, "r-guest", "lena");
  await expect.element(switchOf("Administrator")).toBeEnabled();
  await page.getByRole("button", { name: /^Alle Mitglieder/ }).click();
  await expect.element(switchOf("Dateien senden")).toBeInTheDocument();
  await expect.element(switchOf("Administrator")).not.toBeInTheDocument();
});

it("asks the owner before switching Administrator on, not before off", async () => {
  await renderEditor(OWNED, "r-guest", "lena");
  const dialog = page.getByRole("alertdialog", {
    name: "„Gäste“ zum Administrator machen?",
  });

  // Cancel: nothing is sent and the switch stays off.
  await switchOf("Administrator").click();
  await expect.element(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Abbrechen" }).click();
  await expect.element(dialog).not.toBeInTheDocument();
  await expect.element(switchOf("Administrator")).not.toBeChecked();
  expect(patches).toEqual([]);

  // Confirm: the stored flags go along, and the others read as included.
  await switchOf("Administrator").click();
  await dialog.getByRole("button", { name: "Administrator geben" }).click();
  await expect.element(switchOf("Administrator")).toBeChecked();
  await expect
    .poll(() => patches)
    .toEqual([["r-guest", { permissions: ["administrator", "send_files"] }]]);
  const manage = switchOf("Kanäle verwalten");
  await expect.element(manage).toBeChecked();
  await expect.element(manage).toBeDisabled();
  await expect
    .element(page.getByText("in „Administrator“ enthalten").first())
    .toBeVisible();

  // Off: no question, and Dateien senden is still the role's own flag.
  await switchOf("Administrator").click();
  await expect
    .poll(() => patches.at(-1))
    .toEqual(["r-guest", { permissions: ["send_files"] }]);
  await expect.element(dialog).not.toBeInTheDocument();
  await expect.element(manage).not.toBeChecked();
  await expect.element(manage).toBeEnabled();
  await expect.element(switchOf("Dateien senden")).toBeChecked();
});

it("keeps Administrator the owner's to switch, and shows what it includes", async () => {
  // Max manages the server above Gäste, which already is an administrator role.
  await renderEditor(
    {
      ...SERVER,
      roles: SERVER.roles.map((r) =>
        r.id === "r-guest" ? { ...r, permissions: ["administrator"] } : r,
      ),
    },
    "r-guest",
  );
  await expect.element(switchOf("Administrator")).toBeChecked();
  await expect.element(switchOf("Administrator")).toBeDisabled();
  await expect.element(page.getByText("Nur der Inhaber")).toBeVisible();
  await expect.element(switchOf("Dateien senden")).toBeChecked();
  await expect.element(switchOf("Dateien senden")).toBeDisabled();
  expect(patches).toEqual([]);
});
