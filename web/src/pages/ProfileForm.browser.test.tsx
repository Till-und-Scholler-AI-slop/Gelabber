import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ApiError } from "../api/client.ts";
import {
  chooseRecentAvatar,
  uploadAvatar,
  uploadBanner,
} from "../auth/session.ts";
import { useSession } from "../auth/store.ts";
import type { ProfilePatch, User } from "../auth/types.ts";
import { testGif } from "../auth/testImages.ts";

/** The signed-in user as the session store holds it; writes replace it. */
const session = vi.hoisted(() => ({
  user: undefined as User | undefined,
  render: undefined as ((user: User) => void) | undefined,
  patches: [] as ProfilePatch[],
  /** What the next write fails with, if anything. */
  refusal: undefined as Error | undefined,
}));
vi.mock("../auth/session.ts", () => ({
  claimProfileWrite: () => () => {},
  useProfileWrites: (select: (state: { pending: number }) => unknown) =>
    select({ pending: 0 }),
  updateProfile: async (patch: ProfilePatch) => {
    session.patches.push(patch);
    if (session.refusal) throw session.refusal;
    const updated = { ...session.user!, ...patch } as User;
    if (patch.avatar_url === "") updated.avatar_url = null;
    session.user = updated;
    session.render?.(updated);
    return updated;
  },
  uploadAvatar: vi.fn(),
  uploadBanner: vi.fn(),
  chooseRecentAvatar: vi.fn(),
}));
// The real avatar falls back to initials once its picture fails to load,
// and the test server has none: this one keeps its address on screen.
vi.mock("../components/Avatar.tsx", () => ({
  Avatar: ({ name, url }: { name: string; url: string | null }) =>
    url ? <img src={url} alt={name} /> : <span>{name}</span>,
}));
vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  useBlocker: () => undefined,
}));

import { ProfileForm } from "./ProfileForm.tsx";

const ADA: User = {
  id: "0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60",
  email: "ada@example.com",
  name: "Ada",
  username: "ada",
  username_chosen: true,
  avatar_url: null,
  created_at: "2026-01-01T00:00:00Z",
  locale: "de",
};

function Harness() {
  const [user, setUser] = useState(session.user!);
  useEffect(() => {
    session.render = setUser;
  }, []);
  return <ProfileForm user={user} />;
}

async function renderForm(user: User) {
  session.user = user;
  session.patches = [];
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <Harness />
    </QueryClientProvider>,
  );
  return {
    preview: page.getByRole("group", { name: "Vorschau deiner Profilkarte" }),
    form: page.getByRole("form", { name: "Profil bearbeiten" }),
  };
}

/** The API's list of earlier pictures (GEL-332), and every call to it;
 * `missing`: a v0.28 server, which has no such route. */
const recent = vi.hoisted(() => ({
  missing: false,
  list: [] as { file: string; url: string; replaced_at: string }[],
  calls: [] as string[],
}));

beforeEach(() => {
  session.render = undefined;
  session.refusal = undefined;
  vi.mocked(uploadAvatar).mockReset();
  vi.mocked(uploadBanner).mockReset();
  vi.mocked(chooseRecentAvatar).mockReset();
  recent.missing = false;
  recent.list = [];
  recent.calls = [];
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init?: RequestInit) => {
      const key = `${init?.method ?? "GET"} ${String(input)}`;
      recent.calls.push(key);
      if (key === "GET /api/me/avatars") {
        return Promise.resolve(
          recent.missing
            ? Response.json(
                { error: "not_found", message: "Not found" },
                { status: 404 },
              )
            : Response.json(recent.list),
        );
      }
      if (key === `GET /api/users/${ADA.id}`)
        return Promise.resolve(Response.json({ id: ADA.id, operator: true }));
      const removed = /^DELETE \/api\/me\/avatars\/(.+)$/.exec(key);
      if (removed) {
        recent.list = recent.list.filter((item) => item.file !== removed[1]);
        return Promise.resolve(new Response(null, { status: 204 }));
      }
      throw new Error(`unexpected request ${key}`);
    }),
  );
});
afterEach(() => vi.unstubAllGlobals());

/** A `width`×`height` PNG in a file. */
async function picture(width: number, height: number) {
  const canvas = new OffscreenCanvas(width, height);
  canvas.getContext("2d")!.fillRect(0, 0, width, height);
  return new File([await canvas.convertToBlob()], "bild.png", {
    type: "image/png",
  });
}

/** The size of an uploaded picture. */
async function sizeOf(blob: Blob) {
  const image = await createImageBitmap(blob);
  return [image.width, image.height];
}

const cropDialog = page.getByRole("dialog", { name: "Bild zuschneiden" });

/** Fires a drag event of `files` (and `html`, as a drag out of a web page
 * carries) at `block`; true when the block took it. */
function drag(
  block: Element,
  type: "dragenter" | "dragover" | "drop",
  files: File[],
  html?: string,
) {
  const dataTransfer = new DataTransfer();
  for (const file of files) dataTransfer.items.add(file);
  if (html) dataTransfer.setData("text/html", html);
  const event = new DragEvent(type, {
    bubbles: true,
    cancelable: true,
    dataTransfer,
  });
  block.dispatchEvent(event);
  return event.defaultPrevented;
}

describe("profile settings", () => {
  it("edits name and card on one page, and the preview follows the typing", async () => {
    const { preview, form } = await renderForm(ADA);
    await expect
      .element(form.getByRole("textbox", { name: "Name" }))
      .toHaveValue("Ada");
    await expect
      .element(form.getByRole("textbox", { name: "Pronomen" }))
      .toBeVisible();

    await userEvent.fill(form.getByRole("textbox", { name: "Name" }), "Grace");
    await expect
      .element(preview.getByRole("heading", { name: "Grace" }))
      .toBeVisible();
    // Text waits for the save bar; one Speichern saves name and card.
    expect(session.patches).toEqual([]);
    await userEvent.fill(
      form.getByRole("textbox", { name: "Pronomen" }),
      "sie/ihr",
    );
    await userEvent.click(form.getByRole("button", { name: "Speichern" }));
    await expect.element(form.getByText("Gespeichert.")).toBeVisible();
    expect(session.patches).toEqual([{ name: "Grace", pronouns: "sie/ihr" }]);
  });

  it("removes a linked picture at once, like an uploaded one", async () => {
    const { form } = await renderForm({
      ...ADA,
      avatar_url: "https://cdn.example/ada.png",
    });
    await userEvent.click(form.getByRole("button", { name: "Entfernen" }));
    await expect
      .element(form.getByText("Profilbild gespeichert."))
      .toBeVisible();
    expect(session.patches).toEqual([{ avatar_url: "" }]);
    await expect
      .element(form.getByRole("textbox", { name: "Avatar-URL" }))
      .toHaveValue("");
    // Nothing is left to save.
    await expect
      .element(form.getByText("Ungespeicherte Änderungen"))
      .not.toBeInTheDocument();
  });

  // GEL-269
  it("saves a changed username, and says at the field when it was one too many", async () => {
    const { preview, form } = await renderForm(ADA);
    const username = form.getByRole("textbox", { name: "Benutzername" });
    await userEvent.fill(username, "@Ada.L");
    await expect.element(preview.getByText("@ada.l")).toBeVisible();
    await userEvent.click(form.getByRole("button", { name: "Speichern" }));
    await expect.element(form.getByText("Gespeichert.")).toBeVisible();
    await expect.element(username).toHaveValue("ada.l");

    session.refusal = new ApiError(
      "username_change_limit",
      409,
      "",
      {},
      3 * 86_400,
    );
    await userEvent.fill(username, "ada.m");
    await userEvent.click(form.getByRole("button", { name: "Speichern" }));
    await expect
      .element(username)
      .toHaveAccessibleDescription(
        "Du hast deinen Benutzernamen schon zweimal in 7 Tagen geändert. Wieder möglich in 3 Tagen.",
      );
    expect(session.patches).toEqual([
      { username: "ada.l" },
      { username: "ada.m" },
    ]);
  });

  // GEL-87
  it("puts a picked emoji at the caret in Über mich and goes on typing after it", async () => {
    const { form } = await renderForm(ADA);
    const bio = form.getByRole("textbox", { name: "Über mich" });
    await userEvent.click(bio);
    await userEvent.keyboard("ab{ArrowLeft}");
    await userEvent.click(form.getByRole("button", { name: "Emoji einfügen" }));
    const picker = page.getByRole("dialog", { name: "Emoji einfügen" });
    await userEvent.click(
      picker.getByRole("button", { name: "grinsendes Gesicht", exact: true }),
    );
    await expect.element(picker).not.toBeInTheDocument();
    await expect.element(bio).toHaveValue("a😀b");
    await expect.element(bio).toHaveFocus();
    await expect.element(form.getByText("3 / 300 Zeichen")).toBeVisible();
    await userEvent.keyboard("c");
    await expect.element(bio).toHaveValue("a😀cb");
  });

  it("saves the effect, the card's frame and its tint, which needs an accent colour (GEL-335)", async () => {
    const { form } = await renderForm({
      ...ADA,
      profile_effect: "fireworks" as never,
      card_frame: "line",
    });
    const effects = form.getByRole("group", { name: "Effekt" });
    // One of a newer server shows as none.
    await expect
      .element(effects.getByRole("radio", { name: "Keiner" }))
      .toBeChecked();
    await userEvent.click(effects.getByText("Konfetti"));
    await userEvent.click(
      form.getByRole("group", { name: "Kartenrahmen" }).getByText("Verlauf"),
    );
    const tint = form.getByRole("switch", { name: /Karte einfärben/ });
    await expect
      .element(tint)
      .toHaveAccessibleName(/Wirkt erst, wenn du oben eine Akzentfarbe/);
    await userEvent.click(tint);
    await userEvent.click(form.getByRole("button", { name: "Speichern" }));
    await expect.element(form.getByText("Gespeichert.")).toBeVisible();
    expect(session.patches).toEqual([
      {
        profile_effect: "confetti",
        card_frame: "gradient",
        card_tinted: true,
      },
    ]);
  });

  it("saves the name's font and colour, shown in the preview (GEL-82)", async () => {
    const { preview, form } = await renderForm({
      ...ADA,
      name_font: "light",
      name_color: "teal",
    });
    await expect
      .element(form.getByRole("radio", { name: "Leicht" }))
      .toBeChecked();
    await expect
      .element(form.getByRole("radio", { name: "Türkis" }))
      .toBeChecked();
    await expect
      .element(
        form.getByText("Auf Servern gilt die Farbe deiner höchsten Rolle."),
      )
      .toBeVisible();

    await userEvent.click(form.getByRole("radio", { name: "Kursiv" }));
    await userEvent.click(form.getByRole("radio", { name: "Keine" }));
    const name = preview
      .getByRole("heading", { name: "Ada" })
      .element()
      .querySelector(".styled-name__text")!;
    expect(getComputedStyle(name).fontStyle).toBe("italic");
    expect(name.classList).not.toContain("styled-name__text--color");
    await userEvent.click(form.getByRole("button", { name: "Speichern" }));
    await expect.element(form.getByText("Gespeichert.")).toBeVisible();
    expect(session.patches).toEqual([{ name_font: "italic", name_color: "" }]);

    await userEvent.click(form.getByRole("radio", { name: "Standard" }));
    await userEvent.click(form.getByRole("radio", { name: "Fuchsie" }));
    await userEvent.click(form.getByRole("button", { name: "Speichern" }));
    await expect
      .poll(() => session.patches.at(-1))
      .toEqual({ name_font: "", name_color: "fuchsia" });
  });

  // GEL-111: the same status editor as the account menu.
  it("saves the status with its emoji and end, and says at the end what the server refused", async () => {
    const { preview, form } = await renderForm(ADA);
    await userEvent.fill(
      form.getByRole("textbox", { name: "Statustext" }),
      "Im Urlaub",
    );
    await userEvent.click(form.getByRole("button", { name: "Emoji wählen" }));
    await userEvent.click(
      page
        .getByRole("dialog", { name: "Emoji für deinen Status" })
        .getByRole("button", { name: "grinsendes Gesicht", exact: true }),
    );
    await expect.element(preview.getByText("😀 Im Urlaub")).toBeVisible();
    await userEvent.selectOptions(
      form.getByRole("combobox", { name: "Löschen nach" }),
      "Nicht löschen",
    );
    session.refusal = new ApiError("validation_failed", 422, "", {
      status_until: "invalid",
    });
    await userEvent.click(form.getByRole("button", { name: "Speichern" }));
    await expect
      .element(form.getByRole("combobox", { name: "Löschen nach" }))
      .toHaveAccessibleDescription(
        "Der Status muss in den nächsten 7 Tagen enden.",
      );
    expect(session.patches).toEqual([
      { status_text: "Im Urlaub", status_emoji: "😀", status_until: null },
    ]);
  });

  // GEL-111: the status ends, or another device renames the account, while
  // the form is open. Neither is an edit made here.
  it("saves only what was edited after the account changed elsewhere", async () => {
    const until = new Date(Date.now() + 90 * 60_000).toISOString();
    const { preview, form } = await renderForm({
      ...ADA,
      status_text: "Im Zug",
      status_emoji: "🚆",
      status_until: until,
    });
    const text = form.getByRole("textbox", { name: "Statustext" });
    await expect.element(text).toHaveValue("Im Zug");

    session.user = {
      ...session.user!,
      name: "Ada Neu",
      username: "ada.neu",
      avatar_url: "https://cdn.example/neu.png",
      accent_color: "#112233",
      avatar_decoration: "ring",
      status_text: null,
      status_emoji: null,
      status_until: null,
    };
    session.render!(session.user);
    await expect.element(text).toHaveValue("");
    await expect
      .element(form.getByRole("textbox", { name: "Name", exact: true }))
      .toHaveValue("Ada Neu");
    await expect.element(preview.getByText("Ada Neu")).toBeVisible();
    const save = form.getByRole("button", { name: "Speichern" });
    await expect.element(save).not.toBeInTheDocument();

    await userEvent.fill(
      form.getByRole("textbox", { name: "Über mich" }),
      "Hallo",
    );
    await userEvent.click(save);
    await expect.element(form.getByText("Gespeichert.")).toBeVisible();
    expect(session.patches).toEqual([{ bio: "Hallo" }]);
  });

  // GEL-191: only the operators' conversation is called "… (Operator)".
  it("says why a name ending in (Operator) is refused", async () => {
    session.refusal = new ApiError("validation_failed", 422, "", {
      name: "reserved",
    });
    const { form } = await renderForm(ADA);
    const name = form.getByRole("textbox", { name: "Name" });
    await userEvent.fill(name, "Gelabber (Operator)");
    await userEvent.click(form.getByRole("button", { name: "Speichern" }));
    await expect
      .element(name)
      .toHaveAccessibleDescription(
        /Namen, die auf „\(Operator\)“ enden, sind den Betreibern vorbehalten\./,
      );
  });

  // GEL-328
  it("uploads a picked picture only once its crop is applied", async () => {
    vi.mocked(uploadAvatar).mockImplementation(async () => ({
      ...ADA,
      avatar_url: "/media/avatars/ada.webp",
    }));
    const { form } = await renderForm(ADA);
    await userEvent.upload(
      page.getByLabelText("Avatar-Bild auswählen"),
      await picture(400, 300),
    );
    await expect.element(cropDialog).toBeVisible();
    expect(uploadAvatar).not.toHaveBeenCalled();

    await cropDialog.getByRole("button", { name: "Anwenden" }).click();
    await expect
      .element(form.getByText("Profilbild gespeichert."))
      .toBeVisible();
    await expect.element(cropDialog).not.toBeInTheDocument();
    expect(uploadAvatar).toHaveBeenCalledOnce();
    expect(await sizeOf(vi.mocked(uploadAvatar).mock.calls[0]![0])).toEqual([
      256, 256,
    ]);
  });

  it("keeps the old picture when the crop is cancelled", async () => {
    const { form } = await renderForm(ADA);
    await userEvent.upload(
      page.getByLabelText("Bannerbild auswählen"),
      await picture(900, 1200),
    );
    await cropDialog.getByRole("button", { name: "Abbrechen" }).click();
    await expect.element(cropDialog).not.toBeInTheDocument();
    expect(uploadBanner).not.toHaveBeenCalled();
    await expect
      .element(form.getByText("Banner gespeichert."))
      .not.toBeInTheDocument();
  });

  it("uploads the banner at 3 : 1 once applied", async () => {
    vi.mocked(uploadBanner).mockImplementation(async () => ADA);
    const { form } = await renderForm(ADA);
    await userEvent.upload(
      page.getByLabelText("Bannerbild auswählen"),
      await picture(900, 1200),
    );
    // The dialog opens once the picture is decoded; Enter before is lost.
    await expect
      .element(cropDialog.getByRole("group", { name: "Bildausschnitt" }))
      .toHaveFocus();
    await userEvent.keyboard("{Enter}");
    await expect.element(form.getByText("Banner gespeichert.")).toBeVisible();
    expect(await sizeOf(vi.mocked(uploadBanner).mock.calls[0]![0])).toEqual([
      960, 320,
    ]);
  });

  it("says why a file is refused, without the crop dialog", async () => {
    await renderForm(ADA);
    await userEvent.upload(
      page.getByLabelText("Avatar-Bild auswählen"),
      new File(["kein Bild"], "bild.png", { type: "image/png" }),
    );
    await expect
      .element(page.getByRole("textbox", { name: "Avatar-URL" }))
      .toHaveAccessibleDescription(/kann der Browser nicht lesen/);
    await expect.element(cropDialog).not.toBeInTheDocument();
    expect(uploadAvatar).not.toHaveBeenCalled();
  });

  // GEL-101
  it("puts a changed name back with Verwerfen, and nothing is left to save", async () => {
    const { form } = await renderForm(ADA);
    const name = form.getByRole("textbox", { name: "Name" });
    const save = form.getByRole("button", { name: "Speichern" });
    await userEvent.fill(name, "Grace");
    await expect.element(save).toBeVisible();
    await form.getByRole("button", { name: "Verwerfen" }).click();
    await expect.element(name).toHaveValue("Ada");
    await expect.element(save).not.toBeInTheDocument();
    expect(session.patches).toEqual([]);
  });

  it("puts a changed avatar link back with Verwerfen", async () => {
    const { form } = await renderForm({
      ...ADA,
      avatar_url: "https://cdn.example/ada.png",
    });
    const link = form.getByRole("textbox", { name: "Avatar-URL" });
    const save = form.getByRole("button", { name: "Speichern" });
    await userEvent.fill(link, "https://cdn.example/grace.png");
    await expect.element(save).toBeVisible();
    await form.getByRole("button", { name: "Verwerfen" }).click();
    await expect.element(link).toHaveValue("https://cdn.example/ada.png");
    await expect.element(save).not.toBeInTheDocument();
    expect(session.patches).toEqual([]);
  });

  // GEL-326
  describe("dropping a picture", () => {
    const pictureBlock = page.getByRole("group", { name: "Profilbild" });
    const bannerBlock = page.getByRole("group", { name: "Banner" });

    it("marks the block while a file is over it", async () => {
      await renderForm(ADA);
      const block = pictureBlock.element();
      const file = await picture(400, 300);
      expect(drag(block, "dragenter", [file])).toBe(true);
      expect(drag(block, "dragover", [file])).toBe(true);
      await expect.element(pictureBlock).toHaveClass("is-drop-target");
      await expect.element(bannerBlock).not.toHaveClass("is-drop-target");
      // Dropped elsewhere on the page.
      block.dispatchEvent(new DragEvent("dragleave", { bubbles: true }));
      await expect.element(pictureBlock).not.toHaveClass("is-drop-target");
    });

    it("crops the first of the dropped files and uploads it once applied", async () => {
      vi.mocked(uploadAvatar).mockImplementation(async () => ({
        ...ADA,
        avatar_url: "/media/avatars/ada.webp",
      }));
      const { form } = await renderForm(ADA);
      const unreadable = new File(["kein Bild"], "b.png", {
        type: "image/png",
      });
      const block = pictureBlock.element();
      drag(block, "dragenter", [await picture(400, 300), unreadable]);
      expect(drag(block, "drop", [await picture(400, 300), unreadable])).toBe(
        true,
      );
      await expect.element(cropDialog).toBeVisible();
      await expect.element(pictureBlock).not.toHaveClass("is-drop-target");
      expect(uploadAvatar).not.toHaveBeenCalled();

      await cropDialog.getByRole("button", { name: "Anwenden" }).click();
      await expect
        .element(form.getByText("Profilbild gespeichert."))
        .toBeVisible();
      expect(uploadAvatar).toHaveBeenCalledOnce();
      expect(await sizeOf(vi.mocked(uploadAvatar).mock.calls[0]![0])).toEqual([
        256, 256,
      ]);
    });

    it("uploads a banner dropped on its block", async () => {
      vi.mocked(uploadBanner).mockImplementation(async () => ADA);
      const { form } = await renderForm(ADA);
      drag(bannerBlock.element(), "drop", [await picture(900, 1200)]);
      await cropDialog.getByRole("button", { name: "Anwenden" }).click();
      await expect.element(form.getByText("Banner gespeichert.")).toBeVisible();
      expect(uploadBanner).toHaveBeenCalledOnce();
      expect(uploadAvatar).not.toHaveBeenCalled();
    });

    it("says why a dropped file is refused, as for a picked one", async () => {
      await renderForm(ADA);
      drag(pictureBlock.element(), "drop", [
        new File(["kein Bild"], "bild.png", { type: "image/png" }),
      ]);
      await expect
        .element(page.getByRole("textbox", { name: "Avatar-URL" }))
        .toHaveAccessibleDescription(/kann der Browser nicht lesen/);
      await expect.element(cropDialog).not.toBeInTheDocument();
    });

    it("leaves an image dragged out of a web page alone", async () => {
      await renderForm(ADA);
      const block = pictureBlock.element();
      const html = '<img src="https://example.org/ada.png">';
      const file = await picture(400, 300);
      expect(drag(block, "dragenter", [file], html)).toBe(false);
      expect(drag(block, "dragover", [file], html)).toBe(false);
      await expect.element(pictureBlock).not.toHaveClass("is-drop-target");
      // Not taken: the browser's own handling, and the app's hint, see it.
      expect(drag(block, "drop", [file], html)).toBe(false);
    });
  });

  // GEL-330
  describe("an animated picture", () => {
    const animatedDialog = page.getByRole("dialog", {
      name: "Animiertes Profilbild",
    });
    const gif = (size: number) =>
      new File([testGif({ width: size, height: size, frames: 3 })], "a.gif", {
        type: "image/gif",
      });

    it("goes up uncropped, as it was picked, once applied", async () => {
      vi.mocked(uploadAvatar).mockImplementation(async () => ({
        ...ADA,
        avatar_url: `/api/avatars/${ADA.id}/0b7c5f0e-8a0e-8c11-9f43-3f1d1b2a4c5d`,
      }));
      const { form } = await renderForm(ADA);
      const file = gif(128);
      await userEvent.upload(
        page.getByLabelText("Avatar-Bild auswählen"),
        file,
      );
      await expect
        .element(animatedDialog)
        .toMatchTextContent(/nicht zugeschnitten.*quadratisch/);
      expect(cropDialog.query()).toBeNull();
      expect(uploadAvatar).not.toHaveBeenCalled();

      await animatedDialog.getByRole("button", { name: "Anwenden" }).click();
      await expect
        .element(form.getByText("Profilbild gespeichert."))
        .toBeVisible();
      expect(uploadAvatar).toHaveBeenCalledOnce();
      const sent = vi.mocked(uploadAvatar).mock.calls[0]![0];
      expect(new Uint8Array(await sent.arrayBuffer())).toEqual(
        new Uint8Array(await file.arrayBuffer()),
      );
    });

    it("names the limits outside them, and offers its first frame to crop", async () => {
      vi.mocked(uploadAvatar).mockImplementation(async () => ADA);
      const { form } = await renderForm(ADA);
      await userEvent.upload(
        page.getByLabelText("Avatar-Bild auswählen"),
        gif(600),
      );
      await expect
        .element(animatedDialog)
        .toMatchTextContent(
          /quadratisch.*512 × 512 Pixel, 2 MB und 200 Einzelbilder/,
        );
      expect(
        animatedDialog.getByRole("button", { name: "Anwenden" }).query(),
      ).toBeNull();

      await animatedDialog
        .getByRole("button", { name: "Erstes Bild verwenden" })
        .click();
      await expect.element(cropDialog).toBeVisible();
      expect(uploadAvatar).not.toHaveBeenCalled();
      await cropDialog.getByRole("button", { name: "Anwenden" }).click();
      await expect
        .element(form.getByText("Profilbild gespeichert."))
        .toBeVisible();
      expect(await sizeOf(vi.mocked(uploadAvatar).mock.calls[0]![0])).toEqual([
        256, 256,
      ]);
    });

    it("shows the API's refusal like that of any other picture", async () => {
      vi.mocked(uploadAvatar).mockRejectedValue(
        new ApiError(
          "bad_request",
          400,
          "animated image must be square, at most 512x512 pixels, 2 MiB and 200 frames",
        ),
      );
      await renderForm(ADA);
      await userEvent.upload(
        page.getByLabelText("Avatar-Bild auswählen"),
        gif(128),
      );
      await animatedDialog.getByRole("button", { name: "Anwenden" }).click();
      await expect
        .element(page.getByRole("alert"))
        .toMatchTextContent(/^Da ist etwas schiefgelaufen\./);
    });
  });

  // GEL-332
  describe("earlier pictures", () => {
    const avatar = (file: string, replaced_at: string) => ({
      file,
      url: `/api/avatars/${ADA.id}/${file}`,
      replaced_at,
    });
    const NEWER = avatar(
      "7c9e6679-7425-40de-944b-e07fc1f90ae7",
      "2026-12-20T10:00:00Z",
    );
    const OLDER = avatar(
      "16fd2706-8baf-433b-82eb-8c7fada847da",
      "2026-12-01T10:00:00Z",
    );
    const CURRENT = `/api/avatars/${ADA.id}/0f8fad5b-d9cb-469f-a165-70867728950e`;
    const list = page.getByRole("group", { name: "Frühere Profilbilder" });
    const use = list.getByRole("button", { name: "Dieses Bild verwenden" });
    const shown = () =>
      use.elements().map((button) => button.querySelector("img")?.src);
    const address = (path: string) => new URL(path, location.origin).href;

    it("lists them newest first, and says only you see them", async () => {
      recent.list = [NEWER, OLDER];
      await renderForm({ ...ADA, avatar_url: CURRENT });
      await expect.element(use.first()).toBeVisible();
      expect(shown()).toEqual([address(NEWER.url), address(OLDER.url)]);
      await expect
        .element(list.getByText("Nur du siehst diese Bilder."))
        .toBeVisible();
    });

    it("makes one current with a click, and the old one joins the list", async () => {
      recent.list = [NEWER, OLDER];
      vi.mocked(chooseRecentAvatar).mockImplementation(async (file) => {
        const chosen = recent.list.find((item) => item.file === file)!;
        recent.list = [
          avatar(
            "0f8fad5b-d9cb-469f-a165-70867728950e",
            "2026-12-21T10:00:00Z",
          ),
          ...recent.list.filter((item) => item !== chosen),
        ];
        // As the real call does, the answer goes into the session too.
        session.user = { ...session.user!, avatar_url: chosen.url };
        session.render?.(session.user);
        return session.user;
      });
      const { form } = await renderForm({ ...ADA, avatar_url: CURRENT });
      await use.nth(1).click();

      await expect
        .element(form.getByText("Profilbild gespeichert."))
        .toBeVisible();
      expect(chooseRecentAvatar).toHaveBeenCalledExactlyOnceWith(OLDER.file);
      await expect
        .element(form.getByRole("img", { name: "Ada" }).first())
        .toHaveAttribute("src", OLDER.url);
      await vi.waitFor(() =>
        expect(shown()).toEqual([address(CURRENT), address(NEWER.url)]),
      );
    });

    it("removes one at once", async () => {
      recent.list = [NEWER, OLDER];
      await renderForm({ ...ADA, avatar_url: CURRENT });
      await list
        .getByRole("button", { name: "Dieses Bild entfernen" })
        .first()
        .click();
      await vi.waitFor(() => expect(shown()).toEqual([address(OLDER.url)]));
      expect(recent.calls).toContain(`DELETE /api/me/avatars/${NEWER.file}`);
      expect(session.patches).toEqual([]);
    });

    it.each([
      ["the list is empty", false],
      ["the server has no list (v0.28)", true],
    ])("shows nothing when %s", async (_case, missing) => {
      recent.missing = missing;
      const { preview, form } = await renderForm({
        ...ADA,
        avatar_url: CURRENT,
      });
      await vi.waitFor(() =>
        expect(recent.calls).toContain("GET /api/me/avatars"),
      );
      // A render after the answer came in.
      await userEvent.fill(form.getByRole("textbox", { name: "Name" }), "Ad");
      await expect
        .element(preview.getByRole("heading", { name: "Ad" }))
        .toBeVisible();
      expect(list.query()).toBeNull();
      expect(form.getByRole("alert").query()).toBeNull();
    });
  });

  // GEL-106: the session does not say whether an operator shows theirs.
  it("shows one's own badges on the preview", async () => {
    useSession.setState({ user: ADA, operator: true });
    try {
      const { preview } = await renderForm({
        ...ADA,
        created_at: "2000-01-01T00:00:00Z",
      });
      const badges = preview
        .getByRole("list", { name: "Abzeichen" })
        .getByRole("img");
      await expect.element(badges.first()).toHaveAccessibleName(/^Betreiber:/);
      await expect
        .element(badges.nth(1))
        .toHaveAccessibleName(/^5 Jahre dabei:/);
    } finally {
      useSession.setState({ user: null, operator: false });
    }
  });
});
