// GEL-279: below each name the DM list shows the start of the last message,
// or the peer's status, and beside it when the message was written.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/store.ts";
import type { DirectMessage, LastMessage } from "../dms/types.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { DmRow } from "./DmSidebar.tsx";
import "../index.css";

const ME = "u-ada";

const dm = (
  name: string,
  last?: Partial<LastMessage>,
  status_text?: string,
): DirectMessage => ({
  id: `dm-${name}`,
  kind: "dm",
  callable: true,
  created_at: "2025-01-01T00:00:00Z",
  peer: {
    id: `u-${name}`,
    name,
    avatar_url: null,
    ...(status_text ? { status_text } : {}),
  },
  ...(last
    ? {
        last_message: {
          id: `m-${name}`,
          author_id: `u-${name}`,
          excerpt: "",
          kind: "text",
          // Midday in an earlier year: "12.11.25" in any time zone near UTC.
          created_at: "2025-11-12T12:00:00Z",
          ...last,
        },
      }
    : {}),
});

const ROWS = [
  dm("Jonas", { excerpt: "**Bis** morgen" }),
  dm("Mia", { author_id: ME, excerpt: "Hallo Mia" }, "Beschäftigt"),
  dm("Lea", { kind: "image" }),
  dm("Tom", undefined, "Im Urlaub"),
  dm("Kim"),
];

/** The rows in the sidebar's width, in a router. */
async function renderRows() {
  const root = createRootRoute({
    component: () => (
      <div style={{ width: 240 }}>
        {ROWS.map((row) => (
          <DmRow key={row.id} dm={row} active={false} />
        ))}
      </div>
    ),
  });
  const conversation = createRoute({
    getParentRoute: () => root,
    path: "/d/$channelId",
  });
  const router = createRouter({
    routeTree: root.addChildren([conversation]),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
}

const link = (name: string) =>
  page.getByRole("link", { name: new RegExp(`\\b${name}\\b`) });
const preview = (name: string) =>
  link(name).element().querySelector(".dm-row-preview")?.textContent ?? null;
const time = (name: string) =>
  link(name).element().querySelector("time")?.textContent ?? null;

describe("a conversation's second line", () => {
  beforeEach(() => {
    useSession.setState({
      status: "authenticated",
      user: {
        id: ME,
        email: "ada@example.com",
        name: "Ada",
        username: "ada",
        username_chosen: true,
        avatar_url: null,
        created_at: "2026-01-01T00:00:00.000Z",
        locale: "de",
      },
    });
  });
  afterEach(() => {
    useInterfacePreferences.getState().patch({ dmPreview: true });
    useSession.setState({ status: "anonymous", user: null });
  });

  it("shows the last message, the time, the kind and the status", async () => {
    await renderRows();
    await expect.element(link("Jonas")).toBeVisible();
    expect(preview("Jonas")).toBe("Bis morgen");
    expect(time("Jonas")).toBe("12.11.25");
    expect(preview("Mia")).toBe("Du: Hallo Mia");
    expect(preview("Lea")).toBe("Bild");
    expect(preview("Tom")).toBe("Im Urlaub");
    expect(time("Tom")).toBeNull();
    expect(preview("Kim")).toBeNull();
    // Rows with one line and with two are as high.
    const heights = ROWS.map(
      (row) => link(row.peer.name).element().getBoundingClientRect().height,
    );
    expect(new Set(heights).size).toBe(1);
    // Both lines fit in the row.
    const row = link("Jonas").element().getBoundingClientRect();
    const text = link("Jonas")
      .element()
      .querySelector(".dm-row-text")!
      .getBoundingClientRect();
    expect(text.top).toBeGreaterThanOrEqual(row.top);
    expect(text.bottom).toBeLessThanOrEqual(row.bottom);
    // The second line ends with "…" rather than wrapping.
    const line = link("Jonas").element().querySelector(".dm-row-preview")!;
    expect(getComputedStyle(line).whiteSpace).toBe("nowrap");
    expect(getComputedStyle(line).textOverflow).toBe("ellipsis");
  });

  it("shows the status instead of messages once the preview is off", async () => {
    useInterfacePreferences.getState().patch({ dmPreview: false });
    await renderRows();
    await expect.element(link("Jonas")).toBeVisible();
    expect(preview("Jonas")).toBeNull();
    expect(preview("Mia")).toBe("Beschäftigt");
    expect(preview("Lea")).toBeNull();
    expect(preview("Tom")).toBe("Im Urlaub");
    // The time stays.
    expect(time("Jonas")).toBe("12.11.25");
  });
});
