import { expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

const clipboard = vi.hoisted(() => ({
  copyText: vi.fn(() => Promise.resolve(true)),
}));
vi.mock("../servers/clipboard.ts", () => clipboard);

import { ProfileCardView } from "./ProfileCard.tsx";

// GEL-269
it("shows @lena, copies lena and says so", async () => {
  await render(
    <ProfileCardView
      person={{ name: "Lena", username: "lena", avatar_url: null }}
    />,
  );
  await expect.element(page.getByText("@lena")).toBeVisible();
  await page.getByRole("button", { name: "Benutzernamen kopieren" }).click();
  expect(clipboard.copyText).toHaveBeenCalledExactlyOnceWith("lena");
  await expect.element(page.getByRole("status")).toHaveTextContent("Kopiert");
});

it("has nothing to copy in the preview of a form", async () => {
  await render(
    <ProfileCardView
      preview
      person={{ name: "Lena", username: "lena", avatar_url: null }}
    />,
  );
  await expect.element(page.getByText("@lena")).toBeVisible();
  expect(page.getByRole("button").query()).toBeNull();
});
