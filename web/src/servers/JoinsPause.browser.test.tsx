// A pause of joins (GEL-157) in the server's workspace, with the real
// router and the app's stylesheet: the server menu's dialog sends the
// length and whether DMs pause too, the strip over the page says until
// when, "Fortsetzen" ends the pause, and a timed pause ends by the clock.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";

import "../index.css";
import { useSession } from "../auth/store.ts";
import { formatUntil } from "../i18n/format.ts";
import { JoinsPauseBanner } from "./JoinsPause.tsx";
import type { ServerDetail } from "./types.ts";
import { fakeChannel, fakeServerDetail } from "./fixtures.testing.ts";
import { signIn } from "../auth/session.testing.ts";
import { mountWorkspace } from "./workspace.testing.tsx";

const created_at = "2026-12-01T00:00:00Z";

// Lena moderates Jonas's server.
const SERVER = fakeServerDetail({
  id: "s1",
  name: "Wohnzimmer",
  owner_id: "jonas",
  role: "member",
  permissions: ["moderate_members", "send_messages"],
  member_permissions: ["send_messages"],
  channels: [fakeChannel("allgemein")],
});

/** Each write the page sent: method, path and body. */
type Write = { method: string; path: string; body: unknown };
let writes: Write[] = [];
/** What `PUT …/joins-pause` answers. */
let pauseAnswer: unknown = null;

beforeEach(() => {
  writes = [];
  signIn("lena", "Lena", { created_at });
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
      const path = new URL(String(input), location.href).pathname;
      const method = init.method ?? "GET";
      const json = (body: unknown) => Response.json(body);
      if (path !== "/api/servers/s1/joins-pause")
        return Promise.resolve(json([]));
      writes.push({
        method,
        path,
        body: init.body ? JSON.parse(String(init.body)) : null,
      });
      return Promise.resolve(
        method === "PUT"
          ? json(pauseAnswer)
          : new Response(null, { status: 204 }),
      );
    }),
  );
});

afterEach(() => {
  vi.useRealTimers();
  useSession.setState({ status: "unknown", user: null });
  vi.unstubAllGlobals();
});

const mount = (server: ServerDetail) =>
  mountWorkspace(server, JoinsPauseBanner);

const banner = () => page.getByRole("status");
const resume = () => page.getByRole("button", { name: "Fortsetzen" });

/** From the server's menu. The narrow test page lays the list over its
 * button, so it is pressed from the keyboard. */
async function openPause() {
  const name = page.getByRole("button", { name: SERVER.name, exact: true });
  (name.element() as HTMLElement).focus();
  await userEvent.keyboard("{Enter}");
  await page.getByRole("menuitem", { name: "Mehr", exact: true }).click();
  await page.getByRole("menuitem", { name: "Beitritte pausieren" }).click();
}

describe("pausing joins", () => {
  it("sends the length and the DMs, shows the strip, and resumes", async () => {
    const until = new Date(Date.now() + 6 * 3_600_000);
    pauseAnswer = { until: until.toISOString(), dms: true };
    await mount(SERVER);
    expect(banner().query()).toBeNull();

    await openPause();
    const dialog = page.getByRole("dialog", { name: "Beitritte pausieren" });
    await dialog.getByRole("radio", { name: "6 Stunden" }).click();
    await dialog
      .getByRole("checkbox", {
        name: "Auch neue Direktnachrichten zwischen Mitgliedern pausieren, die nicht befreundet sind",
      })
      .click();
    await dialog.getByRole("button", { name: "Pausieren" }).click();

    await expect
      .element(banner())
      .toHaveTextContent(
        `Beitritte und neue Direktnachrichten pausiert bis ${formatUntil(until.toISOString())}`,
      );
    expect(writes).toEqual([
      {
        method: "PUT",
        path: "/api/servers/s1/joins-pause",
        body: { hours: 6, dms: true },
      },
    ]);

    await resume().click();
    await expect.element(banner()).not.toBeInTheDocument();
    expect(writes.at(-1)).toEqual({
      method: "DELETE",
      path: "/api/servers/s1/joins-pause",
      body: null,
    });
  });

  it("sends no end for Bis zum Fortsetzen", async () => {
    pauseAnswer = { until: null, dms: false };
    await mount(SERVER);
    await openPause();
    const dialog = page.getByRole("dialog", { name: "Beitritte pausieren" });
    await dialog.getByRole("radio", { name: "Bis zum Fortsetzen" }).click();
    await dialog.getByRole("button", { name: "Pausieren" }).click();

    await expect
      .element(banner())
      .toHaveTextContent("Beitritte pausiert, bis du sie fortsetzt");
    expect(writes.map((write) => write.body)).toEqual([
      { hours: null, dms: false },
    ]);
  });
});

describe("the strip of a running pause", () => {
  it("shows only while a pause runs, and goes at its end by the clock", async () => {
    vi.useFakeTimers({
      toFake: ["setTimeout", "clearTimeout", "Date"],
      shouldAdvanceTime: true,
    });
    vi.setSystemTime(new Date(2026, 11, 16, 18, 0));
    await mount({
      ...SERVER,
      joins_pause: {
        until: new Date(2026, 11, 16, 19, 0).toISOString(),
        dms: false,
      },
    });
    await expect
      .element(banner())
      .toHaveTextContent("Beitritte pausiert bis 19:00 Uhr");
    await expect.element(resume()).toBeVisible();

    await vi.advanceTimersByTimeAsync(60 * 60_000);
    await expect.element(banner()).not.toBeInTheDocument();
    expect(resume().query()).toBeNull();
    expect(writes).toEqual([]);
  });
});
