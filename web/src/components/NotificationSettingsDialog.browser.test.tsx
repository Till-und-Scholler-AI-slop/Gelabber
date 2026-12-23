// GEL-207: what a server's notification dialog saves when the member
// ignores @everyone and @here, and when a channel goes back to the server's
// setting.
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import type { NotificationSetting } from "../messages/notificationSettings.ts";
import type { ServerDetail } from "../servers/types.ts";

vi.mock("@tanstack/react-router", () => ({
  Link: ({ children }: { children?: ReactNode }) => (
    <a href="#settings">{children}</a>
  ),
}));
const cache = vi.hoisted(() => ({
  settings: [] as NotificationSetting[],
  change: vi.fn(async () => ({})),
}));
vi.mock("../messages/notificationSettings.ts", async (original) => ({
  ...(await original<typeof import("../messages/notificationSettings.ts")>()),
  useNotificationSettings: () => ({ data: cache.settings }),
  useChangeNotificationSetting: () => cache.change,
  useMuteClock: () => Date.parse("2026-12-17T10:00:00Z"),
}));
vi.mock("../messages/notificationPrivacy.ts", async (original) => ({
  ...(await original<typeof import("../messages/notificationPrivacy.ts")>()),
  useNotificationPrivacy: () => ({ data: undefined }),
}));
vi.mock("../messages/readState.ts", () => ({
  useReadState: () => ({ data: [] }),
  useMarkManyRead: () => vi.fn(),
}));
vi.mock("../servers/queries.ts", () => ({
  useServers: () => ({ data: [{ id: "s1", default_notify_level: "all" }] }),
  useRawServer: () => ({
    data: {
      id: "s1",
      categories: [],
      channels: [
        { id: "c1", name: "allgemein", category_id: null, kind: "text" },
        { id: "c2", name: "spiele", category_id: null, kind: "text" },
      ],
      members: [],
      roles: [],
      emoji: [],
      welcome: null,
      directory_join_mode: null,
      channel_notices: [],
      forums: true,
      rules: null,
    } as unknown as ServerDetail,
  }),
}));

import { NotificationSettingsForm } from "./NotificationSettingsDialog.tsx";

const setting = (
  scope: "server" | "channel",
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

describe("a server's notification dialog", () => {
  it("ignores @everyone and @here and keeps the rest, and resets a channel", async () => {
    // Muted until turned back on, on "Nur @Erwähnungen", with the voice
    // push on; #spiele has a level of its own and is muted.
    cache.settings = [
      setting("server", "s1", { level: "mentions", muted: true, voice: true }),
      setting("channel", "c2", { level: "none", muted: true }),
    ];
    await render(
      <NotificationSettingsForm
        target={{ scope: "server", id: "s1", name: "Wohnzimmer" }}
        onDone={() => {}}
      />,
    );

    await page
      .getByRole("switch", { name: /^@everyone und @here ignorieren/ })
      .click();
    expect(cache.change).toHaveBeenCalledOnce();
    // Voice is left out: the server keeps it as it is.
    expect(cache.change).toHaveBeenLastCalledWith("server", "s1", {
      level: "mentions",
      muted: true,
      suppress_everyone: true,
    });

    await page.getByRole("button", { name: "#spiele zurücksetzen" }).click();
    expect(cache.change).toHaveBeenCalledTimes(2);
    expect(cache.change).toHaveBeenLastCalledWith("channel", "c2", {
      level: null,
      muted: false,
    });
  });
});
