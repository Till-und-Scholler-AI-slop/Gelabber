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
import {
  afterEach,
  beforeAll,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";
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
import { setDeviceTheme } from "../theme/device.ts";
import { builtinTheme } from "../theme/presets.ts";
import {
  endThemePreview,
  previewTheme,
  useThemePreview,
} from "../theme/preview.ts";
import { ThemeController } from "../theme/ThemeController.tsx";
import { FloatingLivePart } from "../voice/floatingLivePart.ts";
import { popOut } from "../voice/popout.ts";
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

function signIn() {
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
}

/** Lena in the call in sofa, watching Jonas's Live. */
function watchingJonas() {
  signIn();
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
}

describe("the app shell", () => {
  it("shows the watched Live off the call's page, and leads back to it", async () => {
    watchingJonas();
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

  it("keeps a picture's own window open off the call's page (GEL-238)", async () => {
    watchingJonas();
    const frame = document.createElement("iframe");
    document.body.append(frame);
    const opened = frame.contentWindow!;
    opened.close = () => frame.remove();
    vi.stubGlobal("documentPictureInPicture", {
      requestWindow: async () => opened,
    });
    await mount("/s/s1/c/plaudern");
    await expect.element(view()).toBeVisible();
    await popOut({ userId: "jonas", kind: "s" });
    await expect
      .poll(() => opened.document.querySelector("video"))
      .not.toBeNull();
    await expect.element(view()).not.toBeInTheDocument();

    // Signed out: nothing of the account stays open.
    useSession.setState({ status: "anonymous", user: null });
    await expect.poll(() => frame.isConnected).toBe(false);
    vi.unstubAllGlobals();
  });

  it("shows a theme tried on across the pages until signing out (GEL-224)", async () => {
    signIn();
    const router = await mount("/s/s1/c/plaudern");
    await render(<ThemeController />);
    const background = () =>
      getComputedStyle(document.documentElement).getPropertyValue("--lr-bg");
    await expect.poll(background).not.toBe("");
    const before = background();
    const { background: tried } = builtinTheme("nord").colors;
    expect(tried).not.toBe(before);

    previewTheme({ kind: "file", theme: builtinTheme("nord") });
    const bar = page.getByRole("region", { name: "Angezeigtes Theme" });
    await expect.element(bar).toBeVisible();
    await expect.poll(background).toBe(tried);
    await router.navigate({ href: "/s/s1/c/sofa" });
    await expect.element(bar).toBeVisible();
    expect(background()).toBe(tried);

    useSession.setState({ status: "anonymous", user: null });
    await expect.element(bar).not.toBeInTheDocument();
    await expect.poll(background).toBe(before);
    expect(useThemePreview.getState().preview).toBeNull();
  });

  it("drops a theme tried on once it is the one in use (GEL-224)", async () => {
    onTestFinished(() => {
      endThemePreview();
      setDeviceTheme(null);
    });
    signIn();
    await mount("/s/s1/c/plaudern");
    await render(<ThemeController />);
    const background = () =>
      getComputedStyle(document.documentElement).getPropertyValue("--lr-bg");
    setDeviceTheme("dark");
    previewTheme({ kind: "listed", id: "nord" });
    await expect.poll(background).toBe(builtinTheme("nord").colors.background);
    // Chosen in another tab, say; then another theme is.
    setDeviceTheme("nord");
    await expect.poll(() => useThemePreview.getState().preview).toBeNull();
    setDeviceTheme("gruvbox");
    await expect
      .poll(background)
      .toBe(builtinTheme("gruvbox").colors.background);
    await expect
      .element(page.getByRole("region", { name: "Angezeigtes Theme" }))
      .not.toBeInTheDocument();
  });
});
