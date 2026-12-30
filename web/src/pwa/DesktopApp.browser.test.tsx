import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const clipboard = vi.hoisted(() => ({
  copyText: vi.fn<(text: string) => Promise<boolean>>(async () => true),
}));
vi.mock("../servers/clipboard.ts", () => clipboard);

import { DesktopApp } from "./DesktopApp.tsx";
import { useInstallation } from "./install.ts";

beforeEach(() => {
  clipboard.copyText.mockClear();
  useInstallation.setState({ desktop: "windows" });
});
afterEach(() => {
  useInstallation.setState({ desktop: null });
  document.body.replaceChildren();
});

describe("the desktop app's server step (GEL-274)", () => {
  it("copies this server's address and says Kopiert", async () => {
    await render(<DesktopApp />);
    await userEvent.click(
      page.getByText("Desktop-App", { exact: false }).first(),
    );
    await userEvent.click(page.getByRole("button", { name: "Kopieren" }));
    expect(clipboard.copyText).toHaveBeenCalledExactlyOnceWith(
      window.location.origin,
    );
    await expect.element(page.getByRole("status")).toHaveTextContent("Kopiert");
  });
});
