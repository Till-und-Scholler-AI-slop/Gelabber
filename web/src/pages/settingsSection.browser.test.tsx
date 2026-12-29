// A settings area opened at a section by its address (GEL-210), on the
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
import { WantedSection } from "./settingsSection.ts";
import { SignInRows } from "./SecurityArea.tsx";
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

const LATE: ReadonlySet<string> = new Set([
  "password",
  "passkeys",
  "two-factor",
  "servers",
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
    user: { id: "u1", email: "ada@example.com", name: "Ada" } as never,
  });
  useLastSettingsArea.setState({ byUser: {} });
  // As once the server answered.
  useDisplaySettings.setState({ known: true });
  await SettingsAreaPart.preload();
});

describe("a settings section by its address", () => {
  it.each([
    ["/settings/audio#input", "Eingabe"],
    ["/settings/audio#output", "Ausgabe"],
    ["/settings/audio#diagnostics", "Diagnose"],
    ["/settings/security#devices", "Angemeldete Geräte"],
  ])("%s gives its heading the focus, in view", async (address, name) => {
    await open(address);
    const heading = page.getByRole("heading", { name, exact: true });
    await expect.element(heading).toHaveFocus();
    expect(inView(heading.element())).toBe(true);
  });

  // GEL-200: what the quick switcher lists is on its page.
  it.each(
    settingsFound(true).flatMap(({ place: { area, section } }) =>
      // Those that wait for the server have tests of their own.
      section && !LATE.has(section) ? [[area, section]] : [],
    ),
  )("%s#%s is on its page and takes the focus", async (area, section) => {
    await open(`/settings/${area}#${section}`);
    await expect.poll(() => document.activeElement?.id).toBe(section);
    expect(inView(document.activeElement!)).toBe(true);
  });

  it("opens there again when it is asked for again", async () => {
    const router = await open("/settings/audio#output");
    const heading = page.getByRole("heading", { name: "Ausgabe" });
    await expect.element(heading).toHaveFocus();
    window.dispatchEvent(new WheelEvent("wheel"));
    document.querySelector(".settings-scroll")!.scrollTo({ top: 0 });
    (document.activeElement as HTMLElement).blur();
    expect(inView(heading.element())).toBe(false);
    await router.navigate({
      to: "/settings/$area",
      params: { area: "audio" },
      hash: "output",
      state: { sectionAsked: 1 },
    } as never);
    await expect.element(heading).toHaveFocus();
    expect(inView(heading.element())).toBe(true);
  });

  it("unfolds the voice processing", async () => {
    await open("/settings/audio#voice-processing");
    await expect
      .poll(() => document.activeElement?.id)
      .toBe("voice-processing");
    const summary = document.activeElement!;
    expect(summary.closest("details")!.open).toBe(true);
    expect(inView(summary)).toBe(true);
  });

  it("gives the area's own heading the focus without a section", async () => {
    await open("/settings/audio");
    await expect
      .element(page.getByRole("heading", { name: "Audio", level: 2 }))
      .toHaveFocus();
  });

  it("follows a second address on the same page", async () => {
    const router = await open("/settings/audio#input");
    await expect
      .element(page.getByRole("heading", { name: "Eingabe" }))
      .toHaveFocus();
    await router.navigate({
      to: "/settings/audio",
      hash: "diagnostics",
    } as never);
    await expect
      .element(page.getByRole("heading", { name: "Diagnose" }))
      .toHaveFocus();
  });

  it("keeps the heading in view while more loads above it, until the reader scrolls", async () => {
    await open("/settings/audio#diagnostics");
    const heading = page.getByRole("heading", { name: "Diagnose" });
    await expect.element(heading).toHaveFocus();
    const grow = () => {
      const late = document.createElement("div");
      late.style.height = "900px";
      // Not anchored by the browser, as in Safari.
      document.querySelector<HTMLElement>(
        ".settings-scroll",
      )!.style.overflowAnchor = "none";
      document.querySelector(".settings-area-heading")!.after(late);
    };
    grow();
    await expect.poll(() => inView(heading.element())).toBe(true);
    window.dispatchEvent(new WheelEvent("wheel"));
    grow();
    await new Promise((done) => requestAnimationFrame(() => setTimeout(done)));
    expect(inView(heading.element())).toBe(false);
  });

  it("opens what messages show once the server answered (GEL-244)", async () => {
    useDisplaySettings.setState({ known: false });
    await open("/settings/appearance#messages");
    await expect
      .element(page.getByRole("heading", { name: "Darstellung", level: 2 }))
      .toHaveFocus();
    useDisplaySettings.setState({ known: true });
    await expect.poll(() => document.activeElement?.id).toBe("messages");
    expect(inView(document.activeElement!)).toBe(true);
  });

  it("opens the sign-in rows once they are there", async () => {
    const methods = {
      password: true,
      providers: [],
      passkeys: { available: true, registered: [] },
      two_factor: { available: true, since: null, recovery_codes_left: 0 },
    };
    for (const [section, name] of [
      ["password", "Passwort"],
      ["passkeys", "Passkeys"],
      ["two-factor", "Authenticator-App"],
    ]) {
      const screen = await render(
        <QueryClientProvider client={client()}>
          <WantedSection.Provider value={{ section: section! }}>
            <SignInRows userId="u1" methods={methods as never} />
          </WantedSection.Provider>
        </QueryClientProvider>,
      );
      await expect
        .element(page.getByRole("heading", { name, exact: true }))
        .toHaveFocus();
      await screen.unmount();
    }
  });

  it("remembers the area for the account", async () => {
    await open("/settings/security");
    await expect
      .poll(() => useLastSettingsArea.getState().byUser)
      .toEqual({ u1: "security" });
  });
});

// GEL-810: its layout goes by the area's class name.
it("the profile's form keeps its width beside the preview on a wide window", async () => {
  await page.viewport(1200, 900);
  useSession.setState((state) => ({
    user: { ...state.user!, username: "ada", avatar_url: null },
  }));
  await open("/settings/profile");
  const form = page.getByRole("form", { name: "Profil bearbeiten" });
  await expect.element(form).toBeVisible();
  const preview = page.getByRole("group", {
    name: "Vorschau deiner Profilkarte",
  });
  const at = (element: Element) => element.getBoundingClientRect();
  expect(at(preview.element()).left).toBeGreaterThan(at(form.element()).right);
  expect(at(form.element()).width).toBe(560);
  // The friend code below them, as wide as the form.
  const code = at(document.querySelector(".friend-code")!);
  expect(code.width).toBe(560);
  expect(
    code.top - at(document.querySelector(".profile-card-editor")!).bottom,
  ).toBe(40);
});
