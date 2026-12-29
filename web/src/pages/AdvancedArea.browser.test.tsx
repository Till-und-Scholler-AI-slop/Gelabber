import { afterEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

const clipboard = vi.hoisted(() => ({
  copyText: vi.fn(() => Promise.resolve(true)),
}));
vi.mock("../servers/clipboard.ts", () => clipboard);

import { useSession } from "../auth/store.ts";
import { AdvancedArea } from "./AdvancedArea.tsx";
import { signIn } from "../auth/session.testing.ts";

const ID = "0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60";

afterEach(() => useSession.setState({ status: "unknown", user: null }));

// GEL-269
it("shows the account's id for support and copies it", async () => {
  signIn(ID, "Ada", { created_at: "2026-01-01T00:00:00Z" });
  await render(<AdvancedArea />);
  await expect.element(page.getByText(ID)).toBeVisible();
  await page.getByRole("button", { name: "Konto-ID kopieren" }).click();
  expect(clipboard.copyText).toHaveBeenCalledExactlyOnceWith(ID);
});
