// The join requests in the server settings (GEL-146): who asked, asking
// back, declining all that are on screen, and the history.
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

import { useSession } from "../auth/session.ts";
import { ConfirmHost } from "../components/ConfirmHost.tsx";
import { useConfirm } from "../components/confirm.ts";
import type { ServerDetail } from "../servers/types.ts";
import { JoinRequestQueue } from "./JoinRequests.tsx";

const SERVER = {
  id: "s1",
  name: "Modellbau-Keller",
  role: "owner",
  permissions: [],
} as unknown as ServerDetail;
const request = (user_id: string, name: string) => ({
  user_id,
  name,
  avatar_url: null,
  message: `Hallo von ${name}`,
  created_at: "2026-12-20T10:00:00Z",
});
const kai = request("kai", "Kai");
const lena = request("lena", "Lena");

let sent: { path: string; method: string; body: unknown }[] = [];
let answers: Record<string, unknown> = {};

beforeEach(() => {
  sent = [];
  answers = {
    "GET /api/auth/session": { csrf_token: "csrf" },
    "GET /api/servers/s1/join-requests": [kai, lena],
  };
  useSession.setState({
    status: "authenticated",
    user: { id: "ada", name: "Ada", email: "ada@example.test" } as never,
  });
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
      const url = new URL(String(input), location.href);
      const method = init.method ?? "GET";
      const path = url.pathname + url.search;
      const body = init.body ? JSON.parse(String(init.body)) : undefined;
      sent.push({ path, method, body });
      const answer = answers[`${method} ${path}`];
      return Promise.resolve(
        Response.json(answer ?? { error: "not_found" }, {
          status: answer === undefined ? 404 : 200,
        }),
      );
    }),
  );
});
afterEach(() => {
  useSession.setState({ status: "anonymous", user: null });
  useConfirm.setState({ pending: null });
  vi.unstubAllGlobals();
});

async function show() {
  const root = createRootRoute();
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/",
        component: () => <JoinRequestQueue server={SERVER} />,
      }),
      createRoute({
        getParentRoute: () => root,
        path: "/d/$channelId",
        component: () => <p>Direktnachricht</p>,
      }),
    ]),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  await render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
      <ConfirmHost />
    </QueryClientProvider>,
  );
  return router;
}

const posts = () =>
  sent
    .filter(({ method }) => method === "POST")
    .map(({ path, body }) => ({ path, body }));

it("opens the profile of who asked, with how old the account is", async () => {
  answers["GET /api/users/kai"] = {
    id: "kai",
    name: "Kai",
    username: "kai",
    avatar_url: null,
    created_at: "2026-03-04T10:00:00Z",
  };
  await show();
  await page.getByRole("button", { name: /^Kai.*Hallo von Kai$/ }).click();
  const profile = page.getByRole("dialog");
  await profile.getByRole("button", { name: "Mehr" }).click();
  await profile.getByRole("button", { name: "Ganzes Profil" }).click();
  await expect.element(profile.getByText("Konto erstellt")).toBeVisible();
  await expect.element(profile.getByText("04.03.2026")).toBeVisible();
});

it("says through whose invite someone asks (GEL-153)", async () => {
  const code = "k7xm2pqrstuv";
  answers["GET /api/servers/s1/join-requests"] = [
    { ...kai, invite: { code, by: { id: "mira", name: "Mira" } } },
    { ...lena, invite: { code, by: null } },
    { ...request("tom", "Tom"), invite: null },
  ];
  await show();
  const rows = page.getByRole("listitem");
  // On a line of its own, which the row's buttons do not cut short.
  await expect
    .element(rows.nth(0).getByText("über Einladung von Mira", { exact: true }))
    .toBeVisible();
  await expect
    .element(rows.nth(1).getByText("über eine Einladung", { exact: true }))
    .toBeVisible();
  await expect.element(rows.nth(2)).not.toMatchTextContent("Einladung");
});

it("asks back in a direct message", async () => {
  answers["POST /api/dms"] = {
    id: "dm-1",
    kind: "dm",
    created_at: "2026-12-21T10:00:00Z",
    peer: { id: "kai", name: "Kai", avatar_url: null },
  };
  const router = await show();
  await page.getByRole("button", { name: "Weitere Aktionen für Kai" }).click();
  await page.getByRole("menuitem", { name: "Rückfrage stellen" }).click();
  await expect.poll(() => router.state.location.pathname).toBe("/d/dm-1");
  expect(posts()).toEqual([{ path: "/api/dms", body: { user_id: "kai" } }]);
});

it("declines the requests on screen, once confirmed", async () => {
  answers["POST /api/servers/s1/join-requests/decline-all"] = { declined: 3 };
  answers["GET /api/servers/s1/join-requests"] = [
    kai,
    lena,
    request("uwe", "Uwe"),
  ];
  await show();
  await page.getByRole("button", { name: "Alle ablehnen" }).click();
  const question = page.getByRole("alertdialog", {
    name: "3 Anfragen ablehnen?",
  });
  await question.getByRole("button", { name: "Abbrechen" }).click();
  await expect.element(question).not.toBeInTheDocument();
  expect(posts()).toEqual([]);

  await page.getByRole("button", { name: "Alle ablehnen" }).click();
  await expect.element(question).toBeVisible();
  // One that comes in while the question is open is not in the call, and
  // stays.
  answers["GET /api/servers/s1/join-requests"] = [request("tom", "Tom")];
  await question.getByRole("button", { name: "Alle ablehnen" }).click();
  await expect.element(page.getByText("Hallo von Tom")).toBeVisible();
  await expect.element(page.getByText("Hallo von Kai")).not.toBeInTheDocument();
  expect(posts()).toEqual([
    {
      path: "/api/servers/s1/join-requests/decline-all",
      body: { user_ids: ["kai", "lena", "uwe"] },
    },
  ]);
});

it("shows who decided in the history, page by page", async () => {
  const entry = (id: number, name: string, over: object) => ({
    id,
    user: { id: name.toLowerCase(), name, avatar_url: null },
    decision: "accepted",
    by: { id: "ada", name: "Ada", avatar_url: null },
    decided_at: "2026-12-20T10:00:00Z",
    ...over,
  });
  answers["GET /api/servers/s1/join-requests/history"] = {
    entries: [entry(9, "Mira", {}), entry(8, "Uwe", { decision: "declined" })],
    next: 8,
  };
  answers["GET /api/servers/s1/join-requests/history?before=8"] = {
    entries: [entry(3, "Tom", { decision: "declined", by: null })],
    next: null,
  };
  await show();
  await page.getByRole("radio", { name: "Frühere Anfragen" }).click();
  const row = (name: string, outcome: RegExp) =>
    page.getByRole("listitem").filter({ hasText: name }).getByText(outcome);
  await expect.element(row("Mira", /^Angenommen von Ada vor/)).toBeVisible();
  await expect.element(row("Uwe", /^Abgelehnt von Ada vor/)).toBeVisible();
  await page.getByRole("button", { name: "Mehr laden" }).click();
  // Who decided is gone.
  await expect.element(row("Tom", /^Abgelehnt vor/)).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Mehr laden" }))
    .not.toBeInTheDocument();
});
