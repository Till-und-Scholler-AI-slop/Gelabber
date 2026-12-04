import { afterEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useMediaSettings } from "../voice/settings.ts";
import { MessageAlertSettings } from "./MessageAlertSettings.tsx";

// No push service in a test browser.
vi.mock("../pwa/push.ts", () => ({ syncPush: async () => "off" }));

afterEach(() => useMediaSettings.getState().patch({ unreadDot: true }));

it("turns the dot for unread messages off and on again (GEL-204)", async () => {
  await render(<MessageAlertSettings />);
  const dot = page.getByRole("switch", {
    name: /^Punkt für ungelesene Nachrichten anzeigen/,
  });
  await expect.element(dot).toBeChecked();
  await userEvent.click(dot);
  await expect.element(dot).not.toBeChecked();
  expect(useMediaSettings.getState().unreadDot).toBe(false);
  await userEvent.click(dot);
  await expect.element(dot).toBeChecked();
  expect(useMediaSettings.getState().unreadDot).toBe(true);
});
