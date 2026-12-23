// A click on a server tag (GEL-98) opens the server's listing as Entdecken
// shows it. What the viewer cannot see there, the card does not show either.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { useState } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const server = vi.hoisted(() => ({
  api: vi.fn<(path: string) => Promise<unknown>>(),
}));
vi.mock("../api/client.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../api/client.ts")>()),
  api: server.api,
}));

import { ApiError } from "../api/client.ts";
import { useSession } from "../auth/store.ts";
import type { Listing } from "../discover/types.ts";
import { closeListingCard } from "../people/requests.ts";
import { ListingCardHost } from "./ListingCardHost.tsx";
import { UserProfileDialog } from "./UserProfileDialog.tsx";

const film: Listing = {
  server_id: "s-film",
  name: "Filmclub",
  icon_url: null,
  description: "Jeden Freitag ein Film.",
  language: "de",
  topic: "gaming",
  member_count: 12,
  join_mode: "request",
  request_prompt: null,
  message_required: false,
  member: false,
  request: null,
  retry_at: null,
};
let listing: () => Promise<Listing>;

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u-ada",
      email: "ada@example.com",
      name: "Ada",
      username: "ada",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
  listing = async () => film;
  server.api.mockImplementation(async (path) => {
    switch (path) {
      case "/friends":
        return { friends: [], incoming: [], outgoing: [] };
      case "/directory":
        return {
          enabled: true,
          languages: [{ code: "de", name: "Deutsch", listings: 1 }],
          topics: [{ key: "gaming", listings: 1 }],
        };
      case "/directory/listings/s-film":
        return listing();
      case "/users/u-bob":
        return {
          id: "u-bob",
          name: "Bob",
          username: "bob",
          avatar_url: null,
          created_at: "2026-10-01T00:00:00Z",
          deactivated: false,
          bot: false,
          can_message: true,
          can_friend: false,
          tag: { server_id: "s-film", text: "FILM", emoji: "🎬" },
        };
      default:
        return [];
    }
  });
});
afterEach(() => {
  closeListingCard();
  useSession.setState({ status: "anonymous", user: null });
  server.api.mockReset();
});

function Bob() {
  const [open, setOpen] = useState(true);
  return (
    <>
      <UserProfileDialog
        userId="u-bob"
        known={{ name: "Bob", avatar_url: null }}
        open={open}
        onClose={() => setOpen(false)}
      />
      <ListingCardHost />
    </>
  );
}

/** Bob's profile, whose tag is clicked. */
async function openTag() {
  const root = createRootRoute({ component: Bob });
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({ getParentRoute: () => root, path: "/s/$serverId" }),
    ]),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  await userEvent.click(
    page.getByRole("button", { name: "Server-Tag FILM: Server ansehen" }),
  );
  return router;
}

const card = () => page.getByRole("dialog", { name: "Server im Verzeichnis" });

it("shows the server in place of the profile, with Entdecken's buttons", async () => {
  await openTag();
  await expect
    .element(card().getByRole("heading", { name: "Filmclub" }))
    .toBeVisible();
  await expect
    .element(page.getByRole("dialog", { name: "Profil von Bob" }))
    .not.toBeInTheDocument();
  await expect
    .element(card().getByText("Jeden Freitag ein Film."))
    .toBeVisible();
  await expect
    .element(card().getByText("Deutsch · Gaming · 12 Mitglieder"))
    .toBeVisible();

  await userEvent.click(
    card().getByRole("button", { name: "Beitritt anfragen" }),
  );
  await expect
    .element(page.getByRole("dialog", { name: "Beitritt anfragen" }))
    .toBeVisible();
});

it("leads a member to the server and closes", async () => {
  listing = async () => ({ ...film, member: true });
  const router = await openTag();
  await userEvent.click(card().getByRole("link", { name: "Öffnen" }));
  await expect.poll(() => router.state.location.pathname).toBe("/s/s-film");
  await expect.element(card()).not.toBeInTheDocument();
});

it("says that a server the viewer cannot see is not available", async () => {
  listing = async () => {
    throw new ApiError("not_found", 404, "Not found");
  };
  await openTag();
  await expect
    .element(card().getByText("Dieser Server ist nicht verfügbar."))
    .toBeVisible();
  await expect
    .element(card().getByRole("button", { name: "Erneut versuchen" }))
    .not.toBeInTheDocument();
});
