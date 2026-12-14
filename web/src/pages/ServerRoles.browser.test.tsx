import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { serverKeys, useServer } from "../servers/queries.ts";
import type { Member, ServerDetail, ServerRole } from "../servers/types.ts";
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

beforeEach(() => {
  orders.length = 0;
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
  vi.unstubAllGlobals();
});

/** The editor on the cached server, so an optimistic write shows. */
function Editor() {
  const { data } = useServer("s1");
  return data ? <RolesEditor server={data} initial="r-guest" /> : null;
}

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
