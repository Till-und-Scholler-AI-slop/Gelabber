import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { cleanup, render } from "vitest-browser-react";

// From the session module, as the app has it before its first request:
// voice/diagnostics.ts imports it late, and a request on the wire when the
// API client takes its session from it reads as stale (GEL-630).
import { useSession } from "../auth/session.ts";
import "../components/ui/ui.css";
import "../index.css";
import type { OperatorInbox } from "./inbox.ts";
import {
  OperatorConversationEntry,
  OperatorConversationPage,
} from "./OperatorConversation.tsx";

type Request = { method: string; path: string };

const fixture = vi.hoisted(() => ({
  requests: [] as Request[],
  inbox: null as unknown as OperatorInbox,
  refuses: false,
}));

const message = (
  id: string,
  content: string,
  read: boolean,
  created_at = "2026-12-16T10:00:00Z",
) => ({ id, content, created_at, read });

beforeEach(() => {
  fixture.requests = [];
  fixture.refuses = false;
  fixture.inbox = {
    instance: "gelabber.example",
    contact: null,
    unread: 0,
    messages: [],
  };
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
  // The page is in front: what it shows is read.
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init: RequestInit = {}) => {
      const request = {
        method: init.method ?? "GET",
        path: new URL(String(input), location.origin).pathname,
      };
      fixture.requests.push(request);
      if (request.method === "PUT") {
        if (fixture.refuses)
          return new Response(JSON.stringify({ error: "internal" }), {
            status: 500,
            headers: { "Content-Type": "application/json" },
          });
        fixture.inbox = {
          ...fixture.inbox,
          unread: 0,
          messages: fixture.inbox.messages.map((row) => ({
            ...row,
            read: true,
          })),
        };
        return new Response(null, { status: 204 });
      }
      return new Response(JSON.stringify(fixture.inbox), {
        headers: { "Content-Type": "application/json" },
      });
    }),
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  useSession.setState({ status: "unknown", user: null });
});

/** The direct messages' list at `/d` with the entry, and the page. */
async function renderAt(address: string) {
  const root = createRootRoute({ component: () => <Outlet /> });
  const list = createRoute({
    getParentRoute: () => root,
    path: "/d",
    component: () => (
      <aside aria-label="Direktnachrichten">
        <OperatorConversationEntry />
      </aside>
    ),
  });
  const conversation = createRoute({
    getParentRoute: () => root,
    path: "/d/operator",
    component: OperatorConversationPage,
  });
  const router = createRouter({
    routeTree: root.addChildren([list, conversation]),
    history: createMemoryHistory({ initialEntries: [address] }),
  });
  await render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  return router;
}

const reads = () =>
  fixture.requests.filter(
    (request) => request.path === "/api/me/operator-messages",
  );
const marks = () =>
  fixture.requests.filter(
    (request) =>
      request.method === "PUT" &&
      request.path === "/api/me/operator-messages/read",
  );

// GEL-191: the operators' messages arrive in a conversation of their own.
describe("the operators' entry above the direct messages", () => {
  it("shows nothing while the account has no official message", async () => {
    await renderAt("/d");
    await vi.waitFor(() => expect(reads()).toHaveLength(1));
    expect(
      page
        .getByRole("link", { name: /gelabber\.example \(Operator\)/ })
        .query(),
    ).toBeNull();
  });

  it("is titled by the instance, marked official, and counts the unread", async () => {
    fixture.inbox = {
      ...fixture.inbox,
      unread: 2,
      messages: [
        message("m1", "Erste", true, "2026-12-14T10:00:00Z"),
        message("m2", "Zweite", false, "2026-12-15T10:00:00Z"),
        message("m3", "Dritte", false),
      ],
    };
    await renderAt("/d");
    const entry = page.getByRole("link", {
      name: /gelabber\.example \(Operator\)/,
    });
    await expect.element(entry).toBeVisible();
    await expect.element(entry.getByText("Offiziell")).toBeVisible();
    await expect
      .element(
        entry.getByRole("img", { name: "2 ungelesene Benachrichtigungen" }),
      )
      .toHaveTextContent("2");
    expect(entry.element().getAttribute("href")).toBe("/d/operator");
  });

  it("drops the count once everything is read", async () => {
    fixture.inbox = {
      ...fixture.inbox,
      messages: [message("m1", "Erste", true)],
    };
    await renderAt("/d");
    const entry = page.getByRole("link", {
      name: /gelabber\.example \(Operator\)/,
    });
    await expect.element(entry.getByText("Offiziell")).toBeVisible();
    expect(entry.getByRole("img").query()).toBeNull();
  });
});

describe("the operators' conversation", () => {
  it("shows the note and the messages, oldest first, without a composer", async () => {
    fixture.inbox = {
      ...fixture.inbox,
      messages: [
        message("m1", "Wartung **heute**", true, "2026-12-14T10:00:00Z"),
        message("m2", "Alles wieder da.", true),
      ],
    };
    await renderAt("/d/operator");
    await expect
      .element(
        page.getByRole("heading", {
          level: 1,
          name: "gelabber.example (Operator)",
        }),
      )
      .toBeVisible();
    await expect.element(page.getByText("Offiziell")).toBeVisible();
    await expect
      .element(
        page.getByText(
          "Nachrichten der Betreiber dieser Instanz. Antworten ist hier nicht möglich.",
        ),
      )
      .toBeVisible();
    const items = page
      .getByRole("list", { name: "Nachrichten der Betreiber" })
      .getByRole("listitem");
    expect(items.all()).toHaveLength(2);
    expect(items.first().element().textContent).toContain("Wartung heute");
    // Markdown, as in messages.
    expect(items.first().getByText("heute").element().tagName).toBe("STRONG");
    expect(
      items.first().element().querySelector("time")?.getAttribute("datetime"),
    ).toBe("2026-12-14T10:00:00Z");
    expect(items.last().element().textContent).toContain("Alles wieder da.");
    // Nobody answers here.
    expect(page.getByRole("textbox").query()).toBeNull();
    expect(
      page.getByRole("link", { name: "Per E-Mail antworten" }).query(),
    ).toBeNull();
    expect(
      page.getByRole("link", { name: "Betreiber kontaktieren" }).query(),
    ).toBeNull();
  });

  it("offers to reply by email when the operators give an address", async () => {
    fixture.inbox = {
      ...fixture.inbox,
      contact: "mailto:betrieb@gelabber.example",
      messages: [message("m1", "Hallo", true)],
    };
    await renderAt("/d/operator");
    const reply = page.getByRole("link", { name: "Per E-Mail antworten" });
    await expect.element(reply).toBeVisible();
    expect(reply.element().getAttribute("href")).toBe(
      "mailto:betrieb@gelabber.example",
    );
  });

  it("links the operators' contact page when they give one", async () => {
    fixture.inbox = {
      ...fixture.inbox,
      contact: "https://gelabber.example/kontakt",
      messages: [message("m1", "Hallo", true)],
    };
    await renderAt("/d/operator");
    const contact = page.getByRole("link", { name: "Betreiber kontaktieren" });
    await expect.element(contact).toBeVisible();
    expect(contact.element().getAttribute("href")).toBe(
      "https://gelabber.example/kontakt",
    );
    expect(
      page.getByRole("link", { name: "Per E-Mail antworten" }).query(),
    ).toBeNull();
  });

  it("marks the messages read when it opens", async () => {
    fixture.inbox = {
      ...fixture.inbox,
      unread: 1,
      messages: [message("m1", "Hallo", false)],
    };
    await renderAt("/d/operator");
    await vi.waitFor(() => expect(marks()).toHaveLength(1));
    // Read again afterwards, and not marked a second time.
    await vi.waitFor(() => expect(reads()).toHaveLength(2));
    expect(marks()).toHaveLength(1);
  });

  // GEL-806
  it("asks a server that refuses again only when the window comes back", async () => {
    fixture.inbox = {
      ...fixture.inbox,
      unread: 1,
      messages: [message("m1", "Hallo", false)],
    };
    fixture.refuses = true;
    await renderAt("/d/operator");
    await vi.waitFor(() => expect(reads()).toHaveLength(2));
    // Long enough for the refusal to be drawn and answered.
    for (let frame = 0; frame < 10; frame += 1)
      await new Promise((resolve) => requestAnimationFrame(resolve));
    expect(marks()).toHaveLength(1);

    fixture.refuses = false;
    window.dispatchEvent(new Event("focus"));
    await vi.waitFor(() => expect(fixture.inbox.unread).toBe(0));
    expect(marks()).toHaveLength(2);
  });

  it("marks nothing when everything is read already", async () => {
    fixture.inbox = {
      ...fixture.inbox,
      messages: [message("m1", "Hallo", true)],
    };
    await renderAt("/d/operator");
    await expect.element(page.getByText("Hallo")).toBeVisible();
    expect(marks()).toEqual([]);
  });
});
