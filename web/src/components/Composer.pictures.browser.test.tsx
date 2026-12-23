// Pictures in the composer's tray: recorded, edited and made smaller before
// they are sent (GEL-345).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const sent = vi.hoisted(() => ({ mutate: vi.fn() }));
vi.mock("../messages/queries.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../messages/queries.ts")>()),
  useSendMessage: () => sent,
}));
vi.mock("../gifs/queries.ts", () => ({
  useGifStatus: () => ({ data: { enabled: false } }),
}));

import { useSession } from "../auth/store.ts";
import { testGif } from "../auth/testImages.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { altTextOf } from "../messages/altText.ts";
import { fileNameOf } from "../messages/fileName.ts";
import { noisePicture } from "../messages/noisePicture.testing.ts";
import { isSpoiler } from "../messages/spoilers.ts";
import { Composer } from "./Composer.tsx";
import "./chat.css";

let channel = 0;
beforeEach(() => {
  sent.mutate.mockReset();
  useSession.setState({
    status: "authenticated",
    user: {
      id: "u1",
      email: "ada@example.com",
      name: "Ada",
      username: "ada",
      username_chosen: true,
      avatar_url: null,
      created_at: "2026-01-01T00:00:00.000Z",
      locale: "de",
    },
  });
  // Drafts outlive the component.
  channel += 1;
  // A phone: its menu has the photo picker and the camera.
  const real = window.matchMedia.bind(window);
  vi.spyOn(window, "matchMedia").mockImplementation((query) =>
    query === "(pointer: coarse)"
      ? ({
          matches: true,
          addEventListener: () => {},
          removeEventListener: () => {},
        } as unknown as MediaQueryList)
      : real(query),
  );
});
afterEach(() => {
  vi.restoreAllMocks();
  useInterfacePreferences.getState().patch({ uploadSaver: false });
});

async function renderComposer() {
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <div className="lr-message-pane" style={{ paddingTop: 300 }}>
        <Composer
          handle={null}
          channelId={`pictures${channel}`}
          channelName="allgemein"
          canSend
          canSendFiles
          mention="#"
          author={{ id: "u1", name: "Ada", avatar_url: null }}
          attempts={[]}
          onSent={() => {}}
          onShowAttempt={() => {}}
        />
      </div>
    </QueryClientProvider>,
  );
}

const inputs = {
  file: "input[type=file]:not([accept])",
  photos: 'input[accept="image/*,video/*"]',
  camera: 'input[accept="image/*"][capture]',
  video: 'input[accept="video/*"][capture]',
};
const pick = (input: keyof typeof inputs, ...files: File[]) =>
  userEvent.upload(document.querySelector(inputs[input])!, files);
const button = (name: string | RegExp) => page.getByRole("button", { name });
const editor = () => page.getByRole("dialog", { name: "Bild bearbeiten" });
const stage = () => editor().getByRole("group", { name: "Bildausschnitt" });
const inEditor = (name: string) => editor().getByRole("button", { name });
async function applyEdit() {
  await inEditor("Anwenden").click();
  await expect.element(editor()).not.toBeInTheDocument();
}

async function send(): Promise<File[]> {
  await button("Senden").click();
  expect(sent.mutate).toHaveBeenCalledOnce();
  return (sent.mutate.mock.calls[0]![0] as { files: File[] }).files;
}
/** An upload is another File than the one picked: its bytes tell. */
const bytesOf = async (file: File) => [
  ...new Uint8Array(await file.arrayBuffer()),
];
async function sizeOf(file: File) {
  const { width, height } = await createImageBitmap(file);
  return [width, height];
}

describe("recording a video", () => {
  it("opens the camera for a video from the menu and attaches what comes back", async () => {
    await renderComposer();
    const opened = vi.fn();
    vi.spyOn(HTMLInputElement.prototype, "click").mockImplementation(function (
      this: HTMLInputElement,
    ) {
      opened(this.accept, this.getAttribute("capture"));
    });
    await button("Anhängen").click();
    await page.getByRole("menuitem", { name: "Video aufnehmen" }).click();
    expect(opened.mock.calls).toEqual([["video/*", "environment"]]);
    const film = new File(["Film"], "film.mp4", { type: "video/mp4" });
    await pick("video", film);
    await expect.element(page.getByText("film.mp4")).toBeVisible();
    const [file] = await send();
    expect(await bytesOf(file!)).toEqual(await bytesOf(film));
  });
});

describe("editing a picture", () => {
  it("opens with a tap on it, crops it to a square and turns it", async () => {
    await renderComposer();
    await pick("photos", await noisePicture(80, 40));
    await button("Bild bearbeiten: foto.png").click();
    await expect.element(stage()).toHaveFocus();
    await editor().getByRole("radio", { name: "Quadrat" }).click();
    await applyEdit();
    // The keyboard is back in the field: what opened the editor is gone.
    await expect.element(page.getByRole("combobox")).toHaveFocus();

    await button("Bild bearbeiten: foto.png").click();
    await editor().getByRole("radio", { name: "Frei" }).click();
    editor().getByRole("slider", { name: "Rechter Rand" }).element().focus();
    for (let i = 0; i < 3; i += 1) await userEvent.keyboard("{ArrowLeft}");
    await inEditor("Um 90° drehen").click();
    await applyEdit();
    const [file] = await send();
    // 40 × 0.95³ = 34.3 wide before the turn.
    expect(await sizeOf(file!)).toEqual([40, 34]);
  });

  it("follows an edge dragged with the pointer", async () => {
    await renderComposer();
    await pick("photos", await noisePicture(80, 40));
    await button("Bild bearbeiten: foto.png").click();
    const edge = editor().getByRole("slider", { name: "Linker Rand" });
    await expect.element(edge).toHaveAttribute("aria-valuenow", "0");
    const mask = document
      .querySelector(".image-crop__mask")!
      .getBoundingClientRect();
    const box = edge.element().getBoundingClientRect();
    await userEvent.dragAndDrop(edge, stage(), {
      sourcePosition: { x: box.width / 2, y: box.height / 2 },
      targetPosition: {
        x:
          mask.x + mask.width / 4 - stage().element().getBoundingClientRect().x,
        y: stage().element().getBoundingClientRect().height / 2,
      },
    });
    await expect.element(edge).toHaveAttribute("aria-valuenow", "25");
    await applyEdit();
    const [file] = await send();
    const [width, height] = await sizeOf(file!);
    expect(Math.abs(width! - 60)).toBeLessThanOrEqual(1);
    expect(height).toBe(40);
  });

  it("keeps name, description and spoiler mark, and brings the original back", async () => {
    await renderComposer();
    const original = await noisePicture(80, 40);
    await pick("photos", original);
    const pencil = () =>
      page.getByRole("dialog", { name: "Anhang bearbeiten" });
    await button("Anhang bearbeiten: foto.png").click();
    await userEvent.fill(
      pencil().getByRole("textbox", { name: "Dateiname" }),
      "Strand",
    );
    // The picture is edited while the rest is still being typed.
    await pencil()
      .getByRole("button", { name: "Zuschneiden und drehen" })
      .click();
    await inEditor("Um 90° drehen").click();
    await applyEdit();
    await userEvent.fill(
      pencil().getByRole("textbox", { name: "Beschreibung (Alt-Text)" }),
      "Ein Hund",
    );
    await pencil()
      .getByRole("checkbox", { name: "Als Spoiler markieren" })
      .click();
    await pencil().getByRole("button", { name: "Speichern" }).click();

    await button("Bild bearbeiten: Strand.png").click();
    await inEditor("Zurücksetzen").click();
    await applyEdit();
    const [file] = await send();
    expect(await bytesOf(file!)).toEqual(await bytesOf(original));
    expect(fileNameOf(file!)).toBe("Strand.png");
    expect(altTextOf(file!)).toBe("Ein Hund");
    expect(isSpoiler(file!)).toBe(true);
  });

  it("leaves the picture alone on Abbrechen", async () => {
    await renderComposer();
    const original = await noisePicture(80, 40);
    await pick("photos", original);
    await button("Bild bearbeiten: foto.png").click();
    await inEditor("Um 90° drehen").click();
    await inEditor("Abbrechen").click();
    await expect.element(editor()).not.toBeInTheDocument();
    const [file] = await send();
    expect(await bytesOf(file!)).toEqual(await bytesOf(original));
  });

  it("says so where the browser cannot read the picture", async () => {
    await renderComposer();
    await pick(
      "photos",
      new File(["kein Bild"], "a.jpg", { type: "image/jpeg" }),
    );
    await button("Bild bearbeiten: a.jpg").click();
    await expect
      .element(editor().getByRole("alert"))
      .toHaveTextContent("Der Browser kann dieses Bild nicht bearbeiten.");
    await expect.element(inEditor("Anwenden")).toBeDisabled();
  });

  it("offers nothing for a GIF", async () => {
    await renderComposer();
    await pick(
      "photos",
      new File([testGif()], "a.gif", { type: "image/gif" }),
      await noisePicture(40, 20),
    );
    await expect.element(button("Bild bearbeiten: foto.png")).toBeVisible();
    expect(button("Bild bearbeiten: a.gif").query()).toBeNull();
  });
});

describe("saving data on uploads", () => {
  it("makes pictures from the photo picker and the camera smaller, not those from Datei", async () => {
    useInterfacePreferences.getState().patch({ uploadSaver: true });
    await renderComposer();
    const large = await noisePicture(2100, 700);
    await pick("photos", large);
    await expect.element(page.getByText("foto.jpg")).toBeVisible();
    await pick("camera", await noisePicture(700, 2100, { name: "kamera.png" }));
    await expect.element(page.getByText("kamera.jpg")).toBeVisible();
    await pick("file", large);
    await expect.element(page.getByText("foto.png")).toBeVisible();
    const files = await send();
    expect(await Promise.all(files.map(sizeOf))).toEqual([
      [2048, 683],
      [683, 2048],
      [2100, 700],
    ]);
    expect(files[2]!.size).toBe(large.size);
  });

  it("changes nothing until it is switched on", async () => {
    await renderComposer();
    const large = await noisePicture(2100, 700);
    await pick("photos", large);
    await expect.element(page.getByText("foto.png")).toBeVisible();
    const [file] = await send();
    expect([file!.type, file!.size]).toEqual(["image/png", large.size]);
  });

  it("holds the message back until its pictures are there", async () => {
    useInterfacePreferences.getState().patch({ uploadSaver: true });
    await renderComposer();
    await userEvent.fill(page.getByRole("combobox"), "Schau");
    let decode = () => {};
    const real = window.createImageBitmap.bind(window);
    vi.spyOn(window, "createImageBitmap").mockImplementation(
      async (...args: unknown[]) => {
        await new Promise<void>((done) => {
          decode = done;
        });
        return real(...(args as [Blob]));
      },
    );
    await pick("photos", await noisePicture(2100, 700));
    await expect
      .element(page.getByText("Bilder werden verkleinert …"))
      .toBeVisible();
    await expect.element(button("Senden")).toBeDisabled();
    await vi.waitUntil(() => {
      decode();
      return page.getByText("foto.jpg").query() !== null;
    });
    await expect
      .element(page.getByText("Bilder werden verkleinert …"))
      .not.toBeInTheDocument();
    expect(await send()).toHaveLength(1);
  });
});
