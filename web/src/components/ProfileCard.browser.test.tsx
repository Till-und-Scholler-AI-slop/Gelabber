import { afterEach, describe, expect, it, vi } from "vitest";
import { commands, page, userEvent } from "vitest/browser";
import { cleanup, render } from "vitest-browser-react";

import { useConfirm } from "./confirm.ts";
import { ConfirmHost } from "./ConfirmHost.tsx";

const clipboard = vi.hoisted(() => ({
  copyText: vi.fn(() => Promise.resolve(true)),
}));
vi.mock("../servers/clipboard.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../servers/clipboard.ts")>()),
  ...clipboard,
}));

import { testGif } from "../auth/testImages.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import "./chat.css";
import { Modal } from "./Modal.tsx";
import { ProfileCardView } from "./ProfileCard.tsx";

// GEL-269
it("shows @lena, copies lena and says so", async () => {
  await render(
    <ProfileCardView
      id="u1"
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
      id="u1"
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
        id="u1"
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

const GIF = [...testGif({ frames: 3 })];

// GEL-332
describe("the picture on a profile card", () => {
  const UPLOADED =
    "/api/avatars/0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60/7c9e6679-7425-40de-944b-e07fc1f90ae7";
  const enlarge = page.getByRole("button", {
    name: "Profilbild von Lena vergrößern",
  });

  // A closed viewer takes its history entry back a moment later, which
  // would close the next test's.
  afterEach(async () => {
    await cleanup();
    await vi.waitFor(() => expect(history.state?.lightbox).toBeFalsy());
  });

  it("opens an uploaded picture at its stored size; Esc goes back to it", async () => {
    await render(
      <ProfileCardView
        id="u1"
        person={{ name: "Lena", avatar_url: UPLOADED }}
        presence="o"
      />,
    );
    await enlarge.click();
    const viewer = page.getByRole("dialog", { name: "Profilbild von Lena" });
    await expect.element(viewer).toBeVisible();
    await expect
      .element(viewer.getByRole("img", { name: "Profilbild von Lena" }))
      .toHaveStyle({ width: "256px", height: "256px" });

    await userEvent.keyboard("{Escape}");
    await expect.element(viewer).not.toBeInTheDocument();
    await expect.element(enlarge).toHaveFocus();
  });

  it("closes only the viewer on Esc inside a profile dialog", async () => {
    const onClose = vi.fn();
    await render(
      <Modal open title="Lena" onClose={onClose}>
        <ProfileCardView
          id="u1"
          person={{ name: "Lena", avatar_url: UPLOADED }}
        />
      </Modal>,
    );
    await enlarge.click();
    const viewer = page.getByRole("dialog", { name: "Profilbild von Lena" });
    await expect.element(viewer).toBeVisible();

    await userEvent.keyboard("{Escape}");
    await expect.element(viewer).not.toBeInTheDocument();
    await expect.element(enlarge).toHaveFocus();
    expect(onClose).not.toHaveBeenCalled();
    await expect
      .element(page.getByRole("dialog", { name: "Lena" }))
      .toBeVisible();
  });

  // GEL-330
  describe("an animated one", () => {
    // The file name of an animated upload is a version-8 UUID.
    const ANIMATED =
      "/api/avatars/0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60/7c9e6679-7425-80de-944b-e07fc1f90ae7";
    const PLAYING = `${ANIMATED}/animated`;
    const onCard = page.getByRole("img", { name: "Profilbild von Lena" });
    const viewer = page.getByRole("dialog", { name: "Profilbild von Lena" });
    const inViewer = viewer.getByRole("img", { name: "Profilbild von Lena" });
    afterEach(() => {
      useInterfacePreferences.getState().patch({ motion: "system" });
    });

    it("plays on the open card and in the viewer", async () => {
      await commands.serveImages({ [ANIMATED]: GIF, [PLAYING]: GIF });
      await render(
        <ProfileCardView
          id="u1"
          person={{ name: "Lena", avatar_url: ANIMATED }}
          presence="o"
        />,
      );
      await expect.element(onCard).toHaveAttribute("src", PLAYING);
      await enlarge.click();
      await expect.element(inViewer).toHaveAttribute("src", PLAYING);
    });

    it("stays still everywhere with less motion", async () => {
      useInterfacePreferences.getState().patch({ motion: "reduce" });
      await commands.serveImages({ [ANIMATED]: GIF, [PLAYING]: GIF });
      await render(
        <ProfileCardView
          id="u1"
          person={{ name: "Lena", avatar_url: ANIMATED }}
        />,
      );
      await expect.element(onCard).toHaveAttribute("src", ANIMATED);
      await enlarge.click();
      await expect.element(inViewer).toHaveAttribute("src", ANIMATED);
      expect(
        (await commands.servedImages()).map((request) => request.url),
      ).not.toContain(PLAYING);
    });
  });

  it("does not open initials, a link to another site or the form's preview", async () => {
    const screen = await render(
      <ProfileCardView id="u1" person={{ name: "Lena", avatar_url: null }} />,
    );
    await expect.element(page.getByText("Lena")).toBeVisible();
    expect(page.getByRole("button").query()).toBeNull();

    await screen.rerender(
      <ProfileCardView
        id="u1"
        person={{ name: "Lena", avatar_url: "https://cdn.example/lena.png" }}
      />,
    );
    expect(page.getByRole("button").query()).toBeNull();

    await screen.rerender(
      <ProfileCardView
        id="u1"
        preview
        person={{ name: "Lena", avatar_url: UPLOADED }}
      />,
    );
    expect(page.getByRole("button").query()).toBeNull();
  });
});
