// The tab title follows the switch for the unread dot (GEL-204), with the
// hook as the app shell mounts it.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it } from "vitest";
import { render } from "vitest-browser-react";

import { scopeGeneration } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { readKey, type ReadState } from "./readState.ts";
import { useUnreadIndicators } from "./unreadIndicators.ts";

const before = document.title;

beforeEach(() => {
  document.title = "Gelabber";
  useSession.setState({
    status: "authenticated",
    user: {
      id: "lena",
      email: "lena@example.com",
      name: "Lena",
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
});

afterEach(() => {
  useMediaSettings.getState().patch({ unreadDot: true });
  useSession.setState({ status: "unknown", user: null });
  document.title = before;
});

/** The hook's place in the app, with the account's read state loaded. */
async function mount(rows: ReadState[]) {
  const client = new QueryClient();
  client.setQueryData(
    readKey({ userId: "lena", generation: scopeGeneration() }),
    rows,
  );
  function Shell() {
    useUnreadIndicators();
    return <p>Gelabber</p>;
  }
  return render(
    <QueryClientProvider client={client}>
      <Shell />
    </QueryClientProvider>,
  );
}

it("shows the dot for plain unread messages only while its switch is on", async () => {
  useMediaSettings.getState().patch({ unreadDot: false });
  const screen = await mount([
    {
      channel_id: "allgemein",
      server_id: "s1",
      read_message_id: null,
      read_at: null,
      read_order: null,
      membership_at: "2026-01-01T00:00:00.000Z",
      latest_order: 3,
      unread_count: 3,
      mention_count: 0,
    },
  ]);
  await expect.element(screen.getByText("Gelabber")).toBeVisible();
  expect(document.title).toBe("Gelabber");
  useMediaSettings.getState().patch({ unreadDot: true });
  await expect.poll(() => document.title).toBe("• Gelabber");
  useMediaSettings.getState().patch({ unreadDot: false });
  await expect.poll(() => document.title).toBe("Gelabber");
});
