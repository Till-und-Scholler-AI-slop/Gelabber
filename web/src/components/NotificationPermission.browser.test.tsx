import { afterEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

// The server answers `/push/key` with no key: push is not set up.
vi.mock("../pwa/push.ts", () => ({ syncPush: async () => "no_key" }));
vi.mock("../pwa/permission.ts", async (original) => ({
  ...(await original<typeof import("../pwa/permission.ts")>()),
  useNotificationPermission: () => "granted",
}));

import { useInstallation } from "../pwa/install.ts";
import { usePushResult } from "../pwa/usePushResult.ts";
import { NotificationPermissionStatus } from "./NotificationPermission.tsx";

/** The status with the answer of a sync, as the settings show it. */
function Status() {
  return <NotificationPermissionStatus push={usePushResult("granted")} />;
}

const NOT_SET_UP =
  "Benachrichtigungen bei geschlossenem Gelabber sind auf dieser Instanz nicht eingerichtet.";

afterEach(() => useInstallation.setState({ mobile: false }));

// GEL-219: a desktop browser said nothing at all about it.
it("says push is not set up on this instance, on a desktop browser too", async () => {
  for (const mobile of [false, true]) {
    useInstallation.setState({ mobile });
    const view = await render(<Status />);
    await expect.element(page.getByText(NOT_SET_UP)).toBeVisible();
    await expect
      .element(page.getByText(/solange Gelabber im Hintergrund läuft/))
      .not.toBeInTheDocument();
    await view.unmount();
  }
});
