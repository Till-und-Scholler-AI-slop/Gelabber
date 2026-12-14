import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { useConfirm } from "../components/confirm.ts";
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
  permissions: [],
  position,
  created_at,
});
const member = (user_id: string, role_ids: string[]): Member => ({
  user_id,
  name: user_id,
  avatar_url: null,
  joined_at: created_at,
  role: user_id === "lena" ? "owner" : "member",
  role_ids,
});
// Max holds Moderation: below Admins, above Stammgäste and Gäste.
const SERVER: ServerDetail = {
  id: "s1",
  name: "Wohnzimmer",
  owner_id: "lena",
  created_at,
  role: "member",
  permissions: ["manage_server"],
  member_permissions: [],
  blocked: false,
  categories: [],
  channels: [],
  members: [member("lena", []), member("max", ["r-mod"])],
  roles: [
    role("r-admin", "Admins", 0),
    { ...role("r-mod", "Moderation", 1), permissions: ["manage_server"] },
    role("r-reg", "Stammgäste", 2),
    role("r-guest", "Gäste", 3),
  ],
};

const orders: unknown[] = [];
/** Each `PATCH /api/roles/{id}`: the role id and the body. */
const patches: [string, unknown][] = [];
/** The server the test starts from; a role PATCH answers with its role. */
let detail = SERVER;

beforeEach(() => {
  orders.length = 0;
  patches.length = 0;
  detail = SERVER;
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
      const roleId = /^\/api\/roles\/([^/]+)$/.exec(path)?.[1];
      if (roleId && init.method === "PATCH") {
        const patch = JSON.parse(String(init.body)) as object;
        patches.push([roleId, patch]);
        body = { ...detail.roles.find((r) => r.id === roleId)!, ...patch };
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

/** The editor on `server`, open on the role `initial`, with the dialogs. */
async function renderEditor(server: ServerDetail, initial: string) {
  detail = server;
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(
    serverKeys.detail("max", scopeGeneration(), "s1"),
    server,
  );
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
