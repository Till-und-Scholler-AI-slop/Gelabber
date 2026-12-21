import { afterEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useConfirm } from "./confirm.ts";
import { ConfirmHost } from "./ConfirmHost.tsx";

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

// GEL-87: a link in "Über mich" asks before it leaves, as one in a message.
afterEach(() => {
  const pending = useConfirm.getState().pending;
  if (pending) useConfirm.getState().answer(pending.id, false);
});

it("asks before a link in Über mich opens another site", async () => {
  const open = vi.spyOn(window, "open").mockReturnValue(null);
  await render(
    <>
      <ProfileCardView
        person={{
          name: "Lena",
          avatar_url: null,
          bio: "Mehr auf [meiner Seite](https://www.example.com/lena)",
        }}
      />
      <ConfirmHost />
    </>,
  );
  const link = page.getByRole("link", { name: "meiner Seite" });
  await expect.element(link).toHaveAttribute("target", "_blank");
  await userEvent.click(link);
  const dialog = page.getByRole("alertdialog", { name: "Gelabber verlassen?" });
  await expect.element(dialog).toBeVisible();
  expect(dialog.element().textContent).toContain(
    "https://www.example.com/lena",
  );
  expect(open).not.toHaveBeenCalled();
  await userEvent.click(dialog.getByRole("button", { name: "Link öffnen" }));
  expect(open).toHaveBeenCalledExactlyOnceWith(
    "https://www.example.com/lena",
    "_blank",
    "noopener,noreferrer",
  );
  open.mockRestore();
});
