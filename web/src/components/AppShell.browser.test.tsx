// The app shell keeps a watched Live in view off the call's page (GEL-147):
// the real shell in a router, the page on screen named by the route.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

// The shell's connection to the server: no server in this test.
vi.mock("../ws/useGateway.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../ws/useGateway.ts")>()),
  useGatewaySession: () => {},
  useAuthenticatedSubscriptions: () => {},
}));

import "../index.css";
import { useSession } from "../auth/store.ts";
import { FloatingLivePart } from "../voice/floatingLivePart.ts";
import { IDLE_VOICE, useVoice } from "../voice/voiceStore.ts";
import { AppShell } from "./AppShell.tsx";

const view = () =>
  page.getByRole("region", { name: /in der schwebenden Ansicht$/ });

beforeAll(() => FloatingLivePart.preload());

afterEach(() => {
  useVoice.setState({ ...IDLE_VOICE });
  useSession.setState({ status: "unknown", user: null });
});

async function mount(path: string) {
  const root = createRootRoute({ component: AppShell });
  const router = createRouter({
    routeTree: root.addChildren([
      createRoute({
        getParentRoute: () => root,
        path: "/s/$serverId/c/$channelId",
        component: () => <p>Kanalseite</p>,
      }),
    ]),
    history: createMemoryHistory({ initialEntries: [path] }),
  });
  await router.load();
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  await expect.element(page.getByText("Kanalseite")).toBeVisible();
  return router;
}

describe("the app shell", () => {
  it("shows the watched Live off the call's page, and leads back to it", async () => {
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
    // In the call in sofa, watching Jonas's Live.
    useVoice.setState({
      ...IDLE_VOICE,
      status: "joined",
      connection: "connected",
      serverId: "s1",
      channelId: "sofa",
      channelName: "Sofa",
      sourceWatchSupported: true,
      sourceSubscriptions: { jonas: { s: true } },
      remote: { jonas: { s: new MediaStream() } },
      participants: { jonas: { pubs: ["a", "s"] } },
    });
    const router = await mount("/s/s1/c/plaudern");
    await expect.element(view()).toBeVisible();

    await userEvent.click(
      view().getByRole("button", { name: "Zurück zu Sofa" }),
    );
    await expect
      .poll(() => router.state.location.pathname)
      .toBe("/s/s1/c/sofa");
    // The call's own page: the stage has the picture.
    await expect.element(view()).not.toBeInTheDocument();
  });
});
