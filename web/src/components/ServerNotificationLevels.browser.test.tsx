// GEL-210: Settings › Notifications lists the servers with a setting of
// their own, each with the way to its dialog.
import { expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { NotificationSetting } from "../messages/notificationSettings.ts";

const cache = vi.hoisted(() => ({ settings: [] as NotificationSetting[] }));
vi.mock("../messages/notificationSettings.ts", async (original) => ({
  ...(await original<typeof import("../messages/notificationSettings.ts")>()),
  useNotificationSettings: () => ({ data: cache.settings }),
  useMuteClock: () => Date.parse("2026-12-17T10:00:00Z"),
}));
vi.mock("../servers/queries.ts", () => ({
  useServers: () => ({
    data: [
      { id: "s1", name: "Wohnzimmer", default_notify_level: "mentions" },
      { id: "s2", name: "Werkstatt", default_notify_level: "all" },
      { id: "s3", name: "Garten", default_notify_level: "all" },
    ],
  }),
}));

import { WantedSection } from "../pages/settingsSection.ts";
import { useNotificationTarget } from "./notificationTarget.ts";
import { ServerNotificationLevels } from "./ServerNotificationLevels.tsx";

const setting = (
  scope: NotificationSetting["scope"],
  id: string,
  change: Partial<NotificationSetting>,
): NotificationSetting => ({
  scope,
  id,
  level: null,
  muted: false,
  muted_until: null,
  voice: false,
  live: null,
  suppress_everyone: false,
  ...change,
});

it("lists only servers with a setting, with their level, and opens the dialog", async () => {
  cache.settings = [
    setting("server", "s3", { level: "none" }),
    setting("server", "s1", { muted: true }),
    setting("channel", "c1", { level: "none" }),
  ];
  await render(<ServerNotificationLevels />);
  const rows = page.getByRole("listitem");
  await expect.element(rows).toHaveLength(2);
  // In the rail's order.
  await expect
    .element(rows.nth(0))
    .toHaveTextContent(
      "WohnzimmerServer-Standard: Nur @ErwähnungenStumm, bis du es aufhebstÄndern",
    );
  await expect.element(rows.nth(1)).toHaveTextContent("GartenNichtsÄndern");
  await page
    .getByRole("button", { name: "Benachrichtigungen von Garten ändern" })
    .click();
  expect(useNotificationTarget.getState().target).toEqual({
    scope: "server",
    id: "s3",
    name: "Garten",
  });
});

it("says so when no server has a setting", async () => {
  cache.settings = [setting("channel", "c1", { level: "none" })];
  await render(<ServerNotificationLevels />);
  await expect
    .element(page.getByText(/Noch kein Server hat eine eigene Einstellung/))
    .toBeVisible();
});

it("takes the focus when its address is opened (GEL-200)", async () => {
  cache.settings = [];
  await render(
    <WantedSection.Provider value={{ section: "servers" }}>
      <ServerNotificationLevels />
    </WantedSection.Provider>,
  );
  await expect
    .poll(() => document.activeElement?.closest("fieldset"))
    .toBe(page.getByRole("group").element());
});
