// GEL-318: a message request shows what there is to decide on, the whole
// row opens it, "Annehmen" leads into the conversation and "Ablehnen" in
// the conversation back to the list.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
  useParams,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/store.ts";
import { useToasts } from "../components/toasts.ts";
import { acceptRequest, declineRequest, listRequests } from "../dms/api.ts";
import type { DirectMessage, MessageRequest } from "../dms/types.ts";

vi.mock("../dms/api.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../dms/api.ts")>()),
  listRequests: vi.fn(),
  acceptRequest: vi.fn(),
  declineRequest: vi.fn(),
}));

import { RequestBar, RequestsPage } from "./RequestsPage.tsx";

const ada = { id: "ada", name: "Ada", avatar_url: null };
const sent = new Date();
sent.setHours(9, 41, 0, 0);

function request(more: Partial<MessageRequest> = {}): MessageRequest {
  return {
    id: "d1",
    kind: "dm",
    created_at: sent.toISOString(),
    peer: ada,
    request: { incoming: true, remaining: 1 },
    first_message: {
      id: "m1",
      author_id: ada.id,
      excerpt: "Hallo **Lena**, kennst du mich noch?",
      kind: "text",
      created_at: sent.toISOString(),
    },
    shared_servers: [
      { id: "s1", name: "Atelier" },
      { id: "s2", name: "Club" },
    ],
    shared_server_count: 4,
    ...more,
  };
}

/** An opened request: its answer bar. */
function Conversation() {
  const { channelId = "" } = useParams({ strict: false });
  return (
    <RequestBar
      channelId={channelId}
      peerId={ada.id}
      peerName={ada.name}
      incoming
      remaining={1}
    />
  );
}

/** The requests list and the conversation, routed as in the app. */
async function renderAt(address: string) {
  const root = createRootRoute();
  const list = createRoute({
    getParentRoute: () => root,
    path: "/d/requests",
    component: RequestsPage,
  });
  const conversation = createRoute({
    getParentRoute: () => root,
    path: "/d/$channelId",
    component: Conversation,
  });
  const router = createRouter({
    routeTree: root.addChildren([list, conversation]),
    history: createMemoryHistory({ initialEntries: [address] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  return router;
}

const row = () => page.getByRole("listitem");

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: {
      id: "lena",
      email: "lena@example.com",
      name: "Lena",
      username: "lena",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
  useToasts.setState({ toasts: [] });
  vi.mocked(listRequests).mockResolvedValue([request()]);
  vi.mocked(acceptRequest).mockReset();
  vi.mocked(declineRequest).mockReset();
});
afterEach(() => {
  useSession.setState({ status: "unknown", user: null });
  useToasts.setState({ toasts: [] });
});

/** The text of the `index`th row, once the list shows. */
async function rowText(index = 0): Promise<string> {
  await expect.element(row().nth(index)).toBeVisible();
  return row().nth(index).element().textContent ?? "";
}

describe("a request in the list", () => {
  it("shows the start of the first message, its time and the shared servers", async () => {
    await renderAt("/d/requests");
    const text = await rowText();
    expect(text).toContain("Ada");
    expect(text).toContain("Hallo Lena, kennst du mich noch?");
    expect(text).toContain("09:41");
    expect(text).toContain("über Atelier, Club und 2 weitere");
  });

  it("names one more server, or the servers alone", async () => {
    vi.mocked(listRequests).mockResolvedValue([
      request({ shared_server_count: 3 }),
      request({
        id: "d2",
        peer: { id: "bob", name: "Bob", avatar_url: null },
        shared_servers: [{ id: "s1", name: "Atelier" }],
        shared_server_count: 1,
      }),
    ]);
    await renderAt("/d/requests");
    expect(await rowText(0)).toContain("über Atelier, Club und einen weiteren");
    const alone = await rowText(1);
    expect(alone).toContain("über Atelier");
    expect(alone).not.toContain("weitere");
  });

  it("shows the name alone without messages or from an older server", async () => {
    vi.mocked(listRequests).mockResolvedValue([
      request({
        first_message: undefined,
        shared_servers: undefined,
        shared_server_count: undefined,
      }),
    ]);
    await renderAt("/d/requests");
    expect(await rowText()).toBe("AAdaAnsehenAnnehmenAblehnen");
    expect(row().element().querySelector("time")).toBeNull();
  });

  it("opens the conversation wherever the row is clicked, and with Ansehen", async () => {
    const router = await renderAt("/d/requests");
    // Over the message's text: the link's area takes the click there.
    await expect.element(row()).toBeVisible();
    const text = page.getByText("Hallo Lena", { exact: false }).element();
    const box = text.getBoundingClientRect();
    const at = row().element().getBoundingClientRect();
    await row().click({
      position: { x: box.left - at.left + 4, y: box.top - at.top + 4 },
    });
    await expect.poll(() => router.state.location.pathname).toBe("/d/d1");

    await router.navigate({ to: "/d/requests" });
    await page.getByRole("link", { name: "Ansehen: Ada" }).click();
    await expect.poll(() => router.state.location.pathname).toBe("/d/d1");
  });

  it("opens the conversation once accepted, and stays when that fails", async () => {
    const accepted: DirectMessage = { ...request(), request: undefined };
    vi.mocked(acceptRequest).mockRejectedValueOnce(new Error("offline"));
    const router = await renderAt("/d/requests");
    await page.getByRole("button", { name: "Annehmen" }).click();
    await expect.poll(() => useToasts.getState().toasts.length).toBe(1);
    expect(router.state.location.pathname).toBe("/d/requests");

    vi.mocked(acceptRequest).mockResolvedValueOnce(accepted);
    await page.getByRole("button", { name: "Annehmen" }).click();
    await expect.poll(() => router.state.location.pathname).toBe("/d/d1");
  });
});

describe("declining in the conversation", () => {
  it("goes back to the list and says so", async () => {
    vi.mocked(declineRequest).mockResolvedValueOnce(undefined);
    vi.mocked(listRequests).mockResolvedValue([]);
    const router = await renderAt("/d/d1");
    await page.getByRole("button", { name: "Ablehnen" }).click();
    await expect.poll(() => router.state.location.pathname).toBe("/d/requests");
    expect(useToasts.getState().toasts.map((toast) => toast.message)).toEqual([
      "Anfrage abgelehnt.",
    ]);
    await expect
      .element(page.getByText("Keine Nachrichtenanfragen."))
      .toBeVisible();
  });
});
