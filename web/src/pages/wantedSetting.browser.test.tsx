// A settings page opened at a setting by its address (GEL-210), on the
// real page with the real router.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { beforeEach, describe, expect, it } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/store.ts";
import "../index.css";
import { useDisplaySettings } from "../messages/displaySettings.ts";
import { useLastSettingsArea } from "./lastSettingsArea.ts";
import { SettingsAreaPart } from "./settingsAreaPart.ts";
import { settingsFound } from "./settingsSearch.ts";
import { UserSettingsPage } from "./UserSettingsPage.tsx";

const client = () =>
  new QueryClient({
    defaultOptions: { queries: { enabled: false, retry: false } },
  });

async function open(address: string) {
  const root = createRootRoute();
  const workspace = createRoute({
    getParentRoute: () => root,
    id: "workspace",
    component: Outlet,
  });
  const router = createRouter({
    routeTree: root.addChildren([
      workspace.addChildren([
        createRoute({
          getParentRoute: () => workspace,
          path: "/settings/$area",
          component: UserSettingsPage,
        }),
      ]),
    ]),
    history: createMemoryHistory({ initialEntries: [address] }),
  });
  await render(
    <QueryClientProvider client={client()}>
      <div style={{ height: 500, display: "flex" }}>
        <RouterProvider router={router as never} />
      </div>
    </QueryClientProvider>,
  );
  return router;
}

/** Those that wait for the server, or for a device or browser that has them. */
const LATE: ReadonlySet<string> = new Set([
  "password",
  "passkeys",
  "two-factor",
  "uploads",
  "export",
  "push",
  "servers",
  "tag",
  "away",
  "hdr",
  "default-reaction",
  "upload-saver",
  "install",
]);

/** Whether the element's top is inside the scroller's view. */
function inView(element: Element): boolean {
  const scroller = element.closest(".settings-scroll")!.getBoundingClientRect();
  const top = element.getBoundingClientRect().top;
  return top >= scroller.top - 1 && top < scroller.bottom;
}

beforeEach(async () => {
  await page.viewport(1280, 600);
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u1",
      email: "ada@example.com",
      name: "Ada",
      username: "ada",
      avatar_url: null,
    } as never,
  });
  useLastSettingsArea.setState({ byUser: {} });
  // As once the server answered.
  useDisplaySettings.setState({ known: true });
  await SettingsAreaPart.preload();
});

const asked = () =>
  document.activeElement?.getAttribute("data-setting") ?? null;

describe("a setting by its address", () => {
  // GEL-200: what the search and the quick switcher list is on its page.
  it.each(
    settingsFound(true).flatMap(({ place: { area, section } }) =>
      section && !LATE.has(section) ? [[area, section]] : [],
    ),
  )("%s#%s is on its page and takes the focus", async (area, section) => {
    await open(`/settings/${area}#${section}`);
    await expect.poll(asked).toBe(section);
    await expect.poll(() => inView(document.activeElement!)).toBe(true);
  });

  it("opens there again when it is asked for again", async () => {
    const router = await open("/settings/media#video-quality");
    await expect.poll(asked).toBe("video-quality");
    const row = document.activeElement as HTMLElement;
    window.dispatchEvent(new WheelEvent("wheel"));
    document.querySelector(".settings-scroll")!.scrollTo({ top: 0 });
    row.blur();
    expect(inView(row)).toBe(false);
    await router.navigate({
      to: "/settings/$area",
      params: { area: "media" },
      hash: "video-quality",
      state: { sectionAsked: 1 },
    } as never);
    await expect.poll(asked).toBe("video-quality");
    expect(inView(row)).toBe(true);
  });

  it("unfolds what hides it", async () => {
    await open("/settings/media#codec");
    await expect.poll(asked).toBe("codec");
    expect(document.activeElement!.closest("details")!.open).toBe(true);
  });

  it("gives the page's own heading the focus without a setting", async () => {
    await open("/settings/media");
    await expect
      .element(page.getByRole("heading", { name: "Ton & Video", level: 1 }))
      .toHaveFocus();
  });

  it("follows a second address on the same page", async () => {
    const router = await open("/settings/media#input");
    await expect.poll(asked).toBe("input");
    await router.navigate({ to: "/settings/media", hash: "output" } as never);
    await expect.poll(asked).toBe("output");
  });

  it("stays in view while more loads above it, until the reader scrolls", async () => {
    await open("/settings/media#video-quality");
    await expect.poll(asked).toBe("video-quality");
    const row = document.activeElement!;
    const grow = () => {
      const late = document.createElement("div");
      late.style.flex = "0 0 900px";
      // Not anchored by the browser, as in Safari.
      document.querySelector<HTMLElement>(
        ".settings-scroll",
      )!.style.overflowAnchor = "none";
      document.querySelector(".settings-area")!.prepend(late);
    };
    grow();
    await expect.poll(() => inView(row)).toBe(true);
    window.dispatchEvent(new WheelEvent("wheel"));
    grow();
    await new Promise((done) => requestAnimationFrame(() => setTimeout(done)));
    expect(inView(row)).toBe(false);
  });

  it("waits for a setting the server has to answer for (GEL-244)", async () => {
    useDisplaySettings.setState({ known: false });
    await open("/settings/appearance#gifs");
    await expect
      .element(page.getByRole("heading", { name: "Darstellung", level: 1 }))
      .toHaveFocus();
    useDisplaySettings.setState({ known: true });
    await expect.poll(asked).toBe("gifs");
    expect(inView(document.activeElement!)).toBe(true);
  });

  it("remembers the page for the account", async () => {
    await open("/settings/security");
    await expect
      .poll(() => useLastSettingsArea.getState().byUser)
      .toEqual({ u1: "security" });
  });
});
