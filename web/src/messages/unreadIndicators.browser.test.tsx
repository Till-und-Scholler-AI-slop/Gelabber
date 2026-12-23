// The tab title follows the switch for the unread dot (GEL-204) and names
// the place a page shows (GEL-315), with the hook as the app shell mounts it.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, beforeEach, expect, it } from "vitest";
import { render } from "vitest-browser-react";

import { scopeGeneration } from "../auth/scope.ts";
import { friendKeys } from "../friends/queries.ts";
import { useSession } from "../auth/store.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { readKey, type ReadState } from "./readState.ts";
import {
  channelPlace,
  usePlaceTitle,
  useUnreadIndicators,
} from "./unreadIndicators.ts";

const before = document.title;

beforeEach(() => {
  document.title = "Gelabber";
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
});

afterEach(() => {
  useMediaSettings.getState().patch({ unreadDot: true });
  useSession.setState({ status: "unknown", user: null });
  document.title = before;
});

/** The hook's place in the app, with the account's read state loaded. */
async function mount(rows: ReadState[], page?: ReactNode) {
  const client = new QueryClient();
  client.setQueryData(
    readKey({ userId: "lena", generation: scopeGeneration() }),
    rows,
  );
  function Shell() {
    useUnreadIndicators();
    return <p>Gelabber</p>;
  }
  const tree = (page?: ReactNode) => (
    <QueryClientProvider client={client}>
      <Shell />
      {page}
    </QueryClientProvider>
  );
  const screen = await render(tree(page));
  return { screen, show: (next?: ReactNode) => screen.rerender(tree(next)) };
}

function Channel({ name, server }: { name: string; server: string }) {
  usePlaceTitle(channelPlace(name, server));
  return <h1>{name}</h1>;
}

it("shows the dot for plain unread messages only while its switch is on", async () => {
  useMediaSettings.getState().patch({ unreadDot: false });
  const { screen } = await mount([
    {
      suppress_everyone: false,
      content_hidden: false,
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

const unread: ReadState = {
  suppress_everyone: false,
  content_hidden: false,
  channel_id: "dm",
  server_id: null,
  read_message_id: null,
  read_at: null,
  read_order: null,
  membership_at: "2026-01-01T00:00:00.000Z",
  latest_order: 2,
  unread_count: 2,
  mention_count: 0,
};

it("names the shown channel and its server behind the unread mark", async () => {
  const { show } = await mount(
    [unread],
    <Channel name="allgemein" server="Lerngruppe" />,
  );
  await expect
    .poll(() => document.title)
    .toBe("(2) #allgemein · Lerngruppe – Gelabber");
  // A rename reaches the page, and the page the title.
  await show(<Channel name="hausaufgaben" server="Lerngruppe" />);
  await expect
    .poll(() => document.title)
    .toBe("(2) #hausaufgaben · Lerngruppe – Gelabber");
  // A page that names no place leaves the app's name with its mark.
  await show();
  await expect.poll(() => document.title).toBe("(2) Gelabber");
});

// GEL-242: requests that wait for an answer count as direct messages do.
it("counts the requests that wait in the title", async () => {
  const generation = scopeGeneration();
  const person = (id: string) => ({ id, name: id, avatar_url: null });
  const client = new QueryClient();
  client.setQueryData(readKey({ userId: "lena", generation }), []);
  client.setQueryData(friendKeys.list("lena", generation), {
    friends: [],
    incoming: [{ user: person("ada"), created_at: "2026-01-01T00:00:00Z" }],
    outgoing: [],
  });
  client.setQueryData(friendKeys.requests("lena", generation), [
    {
      id: "r1",
      kind: "dm",
      created_at: "2026-01-01T00:00:00Z",
      peer: person("bo"),
    },
  ]);
  function Shell() {
    useUnreadIndicators();
    return null;
  }
  await render(
    <QueryClientProvider client={client}>
      <Shell />
    </QueryClientProvider>,
  );
  await expect.poll(() => document.title).toBe("(2) Gelabber");
});
