// What a profile lists as shared (GEL-102): a server opens where the viewer
// left off, a friend opens their own profile, and either closes this one.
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

import { useSession } from "../auth/store.ts";
import type { PublicProfile } from "../auth/types.ts";
import { closeProfile } from "../people/requests.ts";
import { useLastChannel } from "../servers/lastChannel.ts";
import { ProfileHost, UserProfileDialog } from "./UserProfileDialog.tsx";
import { signIn } from "../auth/session.testing.ts";

const card = (
  id: string,
  name: string,
  shared: Partial<PublicProfile> = {},
): PublicProfile => ({
  id,
  name,
  username: name.toLowerCase(),
  avatar_url: null,
  created_at: "2026-10-01T00:00:00Z",
  deactivated: false,
  bot: false,
  can_message: true,
  can_friend: false,
  friends_since: null,
  mutual_servers: { items: [], more: 0 },
  mutual_friends: { items: [], more: 0 },
  operator: false,
  server_profile: null,
  ...shared,
});
const cara = {
  id: "u-cara",
  name: "Cara",
  username: "cara",
  avatar_url: null,
};
const CARDS: Record<string, PublicProfile> = {
  "/users/u-bob": card("u-bob", "Bob", {
    mutual_servers: {
      items: [
        { id: "s-wohn", name: "Wohnzimmer", icon_url: null },
        { id: "s-werk", name: "Werkbank", icon_url: null },
      ],
      more: 0,
    },
    mutual_friends: { items: [cara], more: 0 },
  }),
  "/users/u-cara": card("u-cara", "Cara"),
};

beforeEach(() => {
  signIn("u-ada", "Ada");
  useLastChannel.setState({ byUser: { "u-ada": { "s-wohn": "c-sofa" } } });
  server.api.mockImplementation(async (path) => {
    if (path === "/friends")
      return {
        friends: [{ user: cara, since: "2026-11-05T12:00:00Z", status: "i" }],
        incoming: [],
        outgoing: [],
      };
    return CARDS[path] ?? [];
  });
});
afterEach(() => {
  closeProfile();
  useLastChannel.setState({ byUser: {} });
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
      <ProfileHost />
    </>
  );
}

async function renderBob() {
  const root = createRootRoute({ component: Bob });
  const router = createRouter({
    routeTree: root.addChildren(
      ["/s/$serverId", "/s/$serverId/c/$channelId"].map((path) =>
        createRoute({ getParentRoute: () => root, path }),
      ),
    ),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  return router;
}

const profile = (name: string) =>
  page.getByRole("dialog", { name: `Profil von ${name}` });

it.each([
  ["Wohnzimmer", "/s/s-wohn/c/c-sofa"],
  ["Werkbank", "/s/s-werk"],
])("opens %s and closes the profile", async (name, path) => {
  const router = await renderBob();
  await userEvent.click(profile("Bob").getByRole("link", { name }));
  await expect.poll(() => router.state.location.pathname).toBe(path);
  await expect.element(profile("Bob")).not.toBeInTheDocument();
});

it("opens a shared friend's own profile in place of this one", async () => {
  await renderBob();
  await userEvent.click(
    profile("Bob").getByRole("button", { name: "Cara", exact: true }),
  );
  await expect.element(profile("Cara")).toBeVisible();
  await expect
    .element(profile("Cara").getByLabelText("Abwesend"))
    .toBeInTheDocument();
  await expect.element(profile("Bob")).not.toBeInTheDocument();
  await userEvent.keyboard("{Escape}");
  await expect.element(profile("Cara")).not.toBeInTheDocument();
});

it("keeps the main button off until it is known what a stranger allows", async () => {
  let answer = () => {};
  const read = new Promise<void>((resolve) => (answer = resolve));
  const known = server.api.getMockImplementation()!;
  server.api.mockImplementation(async (path) => {
    if (path !== "/users/u-bob") return known(path);
    await read;
    return card("u-bob", "Bob", { can_message: false, can_friend: true });
  });
  await renderBob();
  const message = profile("Bob").getByRole("button", { name: "Nachricht" });
  await expect.element(message).toBeDisabled();
  answer();
  await expect
    .element(profile("Bob").getByRole("button", { name: "Freund hinzufügen" }))
    .toBeEnabled();
  await expect.element(message).not.toBeInTheDocument();
});
