import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { directoryKeys } from "../discover/queries.ts";
import { useLastChannel } from "../servers/lastChannel.ts";
import { serverKeys } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import { ServerSettingsPage } from "./ServerSettingsPage.tsx";
import { recordSettingsOrigin } from "./settingsClose.ts";

const SERVER: ServerDetail = {
  id: "s1",
  name: "Wohnzimmer",
  owner_id: "lena",
  created_at: "2026-09-13T00:00:00Z",
  role: "member",
  permissions: [],
  member_permissions: [],
  blocked: false,
  categories: [],
  channels: [],
  members: [],
  roles: [],
};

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
  vi.unstubAllGlobals();
});

/** The settings page of `server` at `/s/s1/settings`, as u1 sees it. */
async function open(server: ServerDetail) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  const generation = scopeGeneration();
  client.setQueryData(serverKeys.detail("u1", generation, "s1"), server);
  client.setQueryData(directoryKeys.status("u1", generation), {
    enabled: false,
    languages: [],
  });
  const root = createRootRoute();
  const workspace = createRoute({
    getParentRoute: () => root,
    id: "workspace",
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
      ]),
    ]),
    history: createMemoryHistory({ initialEntries: ["/s/s1/settings"] }),
  });
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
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

it("filters the members as one types into the search (GEL-166)", async () => {
  const member = (user_id: string, name: string) => ({
    user_id,
    name,
    avatar_url: null,
    joined_at: "2026-09-13T00:00:00Z",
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
      if (path === "/api/servers/s1/invites") body = [];
      if (path === "/api/servers/s1/safety")
        if (init.method === "PUT") {
          const sent: unknown = JSON.parse(String(init.body));
          puts.push(sent);
          [status, body] = answer(sent);
        } else
          body = {
            mention_limit: 20,
            blocked_name_words: ["spam"],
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
    { mention_limit: 30, blocked_name_words: ["spam", "bot"] },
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
    });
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
