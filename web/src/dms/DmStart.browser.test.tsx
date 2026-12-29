// The start of a DM (GEL-289) in the real message pane: how the viewer
// stands to the person, the fitting action, and the 👋 of an empty
// conversation that the viewer may write in.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/store.ts";
import { MessagePane } from "../components/MessagePane.tsx";
import "../components/chat.css";
import type { FriendList } from "../friends/types.ts";
import { resetPendingMessages } from "../messages/pending.ts";
import type { Message } from "../messages/types.ts";
import { DmStart } from "./DmStart.tsx";
import type { DirectMessage } from "./types.ts";

const bea = { id: "u2", name: "Bea", username: "bea", avatar_url: null };
const NOBODY: FriendList = { friends: [], incoming: [], outgoing: [] };

let history: Message[] = [];
let friends: FriendList | null = NOBODY;
let blocks: { id: string }[] = [];
let calls: { method: string; path: string; body: unknown }[] = [];

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u1",
      email: "ada@example.com",
      name: "Ada",
      username: "ada",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init?: RequestInit) => {
      const url = new URL(String(input), location.href);
      const method = init?.method ?? "GET";
      if (method !== "GET") {
        calls.push({
          method,
          path: url.pathname,
          body: init?.body ? JSON.parse(String(init.body)) : undefined,
        });
        // A send stays in flight: its row stays pending.
        return new Promise<Response>(() => {});
      }
      if (url.pathname === "/api/friends" && friends === null)
        return new Promise<Response>(() => {});
      const body =
        url.pathname === "/api/channels/d1/messages"
          ? { messages: history, has_more: false }
          : url.pathname === "/api/friends"
            ? friends
            : url.pathname === "/api/users/me/blocks"
              ? blocks
              : [];
      return Promise.resolve(
        new Response(JSON.stringify(body), {
          headers: { "Content-Type": "application/json" },
        }),
      );
    }),
  );
});

afterEach(() => {
  history = [];
  friends = NOBODY;
  blocks = [];
  calls = [];
  resetPendingMessages();
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

const onProfile = vi.fn();

function renderDm(dm: Partial<DirectMessage> = {}) {
  const shown: DirectMessage = {
    id: "d1",
    kind: "dm",
    callable: true,
    created_at: "2026-01-01T00:00:00Z",
    peer: { id: bea.id, name: bea.name, avatar_url: null },
    ...dm,
  };
  return render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <div style={{ height: 640, display: "flex", flexDirection: "column" }}>
        <MessagePane
          title={<h1>Bea</h1>}
          channelId="d1"
          channelName="Bea"
          path="/d/d1"
          canSend
          canReact
          mention="@"
          peer={shown.peer}
          start={(empty) => (
            <DmStart dm={shown} empty={empty} onProfile={onProfile} />
          )}
        />
      </div>
    </QueryClientProvider>,
  );
}

const start = () =>
  page.getByText("Anfang der Unterhaltung.").element().parentElement!;
const buttons = () =>
  [...start().querySelectorAll("button")].map((b) => b.textContent);
const button = (name: string) => page.getByRole("button", { name });
const wave = () => button("👋 Winken");

const message: Message = {
  id: "m1",
  channel_id: "d1",
  author: { id: "u2", name: "Bea", avatar_url: null },
  content: "Hallo",
  created_at: "2026-11-27T08:00:00.000Z",
  edited_at: null,
  attachments: [],
  reactions: [],
  mentions: [],
  mention_everyone: false,
  revision: 1,
};

describe("the relation", () => {
  it("offers a friend request to someone unrelated", async () => {
    await renderDm();
    await button("Freund hinzufügen").click();
    expect(calls).toEqual([
      {
        method: "POST",
        path: "/api/friends/requests",
        body: { user_id: "u2" },
      },
    ]);
    await expect.element(button("Profil")).toBeVisible();
    await expect.element(button("Blockieren")).toBeVisible();
  });

  it("says since when friends are friends, with no friendship action", async () => {
    // Not their anniversary, which has a line of its own.
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2027, 2, 15, 9));
    friends = {
      ...NOBODY,
      friends: [{ user: bea, since: "2025-03-14T12:00:00Z" }],
    };
    await renderDm();
    await expect
      .element(page.getByText("Ihr seid seit 14. März 2025 befreundet."))
      .toBeVisible();
    expect(start().textContent).not.toContain("Heute vor");
    expect(buttons()).toEqual(["Profil", "Blockieren", "👋 Winken"]);
  });

  it("names the years on the anniversary, above the relation", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2027, 2, 14, 9));
    friends = {
      ...NOBODY,
      friends: [{ user: bea, since: new Date(2025, 2, 14, 20).toISOString() }],
    };
    await renderDm();
    const years = page.getByText(
      "Heute vor 2 Jahren habt ihr euch angefreundet.",
    );
    await expect.element(years).toBeVisible();
    expect(
      years.element().nextElementSibling?.textContent?.startsWith("Ihr seid"),
    ).toBe(true);
  });

  it("says a year for the first anniversary", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 2, 14, 9));
    friends = {
      ...NOBODY,
      friends: [{ user: bea, since: new Date(2025, 2, 14, 20).toISOString() }],
    };
    await renderDm();
    await expect
      .element(
        page.getByText("Heute vor einem Jahr habt ihr euch angefreundet."),
      )
      .toBeVisible();
  });

  it("answers their friend request", async () => {
    friends = {
      ...NOBODY,
      incoming: [{ user: bea, created_at: "2026-12-01T00:00:00Z" }],
    };
    await renderDm();
    await expect
      .element(page.getByText("Bea möchte mit dir befreundet sein."))
      .toBeVisible();
    await button("Annehmen").click();
    expect(calls.map((c) => c.path)).toEqual([
      "/api/friends/requests/u2/accept",
    ]);
    await expect.element(button("Ablehnen")).toBeVisible();
  });

  it("declines their friend request", async () => {
    friends = {
      ...NOBODY,
      incoming: [{ user: bea, created_at: "2026-12-01T00:00:00Z" }],
    };
    await renderDm();
    await button("Ablehnen").click();
    expect(calls.map((c) => c.path)).toEqual([
      "/api/friends/requests/u2/decline",
    ]);
  });

  it("withdraws the viewer's own request", async () => {
    friends = {
      ...NOBODY,
      outgoing: [{ user: bea, created_at: "2026-12-01T00:00:00Z" }],
    };
    await renderDm();
    await expect.element(page.getByText("Anfrage gesendet.")).toBeVisible();
    await button("Zurückziehen").click();
    expect(calls).toEqual([
      { method: "DELETE", path: "/api/friends/requests/u2", body: undefined },
    ]);
  });

  it("says who is blocked and offers to unblock, once", async () => {
    blocks = [{ id: "u2" }];
    await renderDm({ blocked: true });
    await expect
      .element(page.getByText("Du hast Bea blockiert."))
      .toBeVisible();
    await expect.element(button("Blockierung aufheben")).toBeVisible();
    expect(buttons()).toEqual(["Profil", "Blockierung aufheben"]);
  });

  it("offers nothing but Profil and Blockieren before the friend list loads", async () => {
    friends = null;
    await renderDm();
    await expect.element(button("Blockieren")).toBeVisible();
    expect(buttons()).toEqual(["Profil", "Blockieren", "👋 Winken"]);
  });

  it("opens the profile", async () => {
    await renderDm();
    await button("Profil").click();
    expect(onProfile).toHaveBeenCalledOnce();
  });

  it("stays as it was for a deleted account", async () => {
    await renderDm({
      peer: { id: "u2", name: "", avatar_url: null, deleted: true },
    });
    await expect
      .element(page.getByText("Anfang der Unterhaltung."))
      .toBeVisible();
    expect(buttons()).toEqual([]);
    expect(start().querySelectorAll("p")).toHaveLength(1);
  });
});

describe("the greeting", () => {
  it("sends one 👋 on a double click, and is gone once it is sent", async () => {
    await renderDm();
    await expect.element(wave()).toBeEnabled();
    const greet = wave().element() as HTMLButtonElement;
    greet.click();
    greet.click();
    await expect.element(page.getByText("👋", { exact: true })).toBeVisible();
    await expect.element(wave()).not.toBeInTheDocument();
    expect(calls).toEqual([
      {
        method: "POST",
        path: "/api/channels/d1/messages",
        body: expect.objectContaining({ content: "👋" }),
      },
    ]);
  });

  it("is not there once the conversation has a message", async () => {
    history = [message];
    await renderDm();
    await expect.element(page.getByText("Hallo")).toBeVisible();
    await expect.element(button("Profil")).toBeVisible();
    expect(start().textContent).not.toContain("Winken");
  });

  it("is there in the viewer's own request with messages left", async () => {
    await renderDm({ request: { incoming: false, remaining: 3 } });
    await expect.element(wave()).toBeVisible();
  });

  it("is not there where the viewer may not write", async () => {
    for (const dm of [
      { request: { incoming: true, remaining: 3 } },
      { request: { incoming: false, remaining: 0 } },
      { blocked: true },
    ]) {
      const { unmount } = await renderDm(dm);
      await expect.element(button("Profil")).toBeVisible();
      expect(start().textContent, JSON.stringify(dm)).not.toContain("Winken");
      await unmount();
    }
  });
});
