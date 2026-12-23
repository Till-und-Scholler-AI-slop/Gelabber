import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { cleanup, render } from "vitest-browser-react";

import "./chat.css";
import { ImageLightbox, type LightboxImage } from "./ImageLightbox.tsx";
import { typed } from "./shortcutSheet.testing.ts";

// A one-pixel picture, so nothing is fetched.
const PIXEL =
  "data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw==";
const picture = (id: string): LightboxImage => ({
  id,
  src: PIXEL,
  filename: `${id}.png`,
});
const gallery = [picture("eins"), picture("zwei"), picture("drei")];

/** The message the pictures came with. */
const from = {
  id: "m1",
  author: { id: "u2", name: "Bea", avatar_url: null },
  created_at: "2025-11-27T18:00:00Z",
};

async function open(image: LightboxImage, pictures?: LightboxImage[]) {
  const onClose = vi.fn();
  const onJump = vi.fn();
  const screen = await render(
    <>
      <button type="button">Bild öffnen</button>
      <ImageLightbox
        image={image}
        gallery={pictures}
        from={from}
        onClose={onClose}
        onJump={onJump}
      />
    </>,
  );
  return { screen, onClose, onJump };
}

// A closed viewer takes its history entry back a moment later, which would
// close the next test's.
afterEach(async () => {
  await cleanup();
  await vi.waitFor(() => expect(history.state?.lightbox).toBeFalsy());
});

/** The dialog, named by the picture it shows. */
const shown = (name: string) => page.getByRole("dialog", { name });

describe("image lightbox gallery", () => {
  it("starts at the picture clicked, with focus on „Schließen“", async () => {
    await open(gallery[1]!, gallery);
    await expect.element(shown("Bild 2 von 3: zwei.png")).toBeVisible();
    await expect.element(page.getByText("2 / 3")).toBeVisible();
    expect(document.activeElement).toBe(
      page.getByRole("button", { name: "Schließen" }).element(),
    );
  });

  it("steps with → and ←, round from the last picture to the first", async () => {
    const [back, on] = [typed("picture", 0), typed("picture", 1)];
    await open(gallery[1]!, gallery);
    await userEvent.keyboard(on);
    await expect.element(shown("Bild 3 von 3: drei.png")).toBeVisible();
    await expect
      .element(page.getByRole("img"))
      .toHaveAccessibleName("drei.png");
    await userEvent.keyboard(on);
    await expect.element(shown("Bild 1 von 3: eins.png")).toBeVisible();
    await userEvent.keyboard(back);
    await expect.element(shown("Bild 3 von 3: drei.png")).toBeVisible();
  });

  it("steps with the arrow buttons", async () => {
    await open(gallery[0]!, gallery);
    await userEvent.click(
      page.getByRole("button", { name: "Vorheriges Bild" }),
    );
    await expect.element(shown("Bild 3 von 3: drei.png")).toBeVisible();
    await userEvent.click(page.getByRole("button", { name: "Nächstes Bild" }));
    await expect.element(shown("Bild 1 von 3: eins.png")).toBeVisible();
  });

  it("has no stepping for a single picture", async () => {
    await open(gallery[0]!);
    await expect.element(shown("eins.png")).toBeVisible();
    await userEvent.keyboard("{ArrowRight}");
    await expect.element(shown("eins.png")).toBeVisible();
    await expect
      .element(page.getByRole("button", { name: "Nächstes Bild" }))
      .not.toBeInTheDocument();
  });

  it("closes on Esc", async () => {
    const { onClose } = await open(gallery[0]!, gallery);
    await userEvent.keyboard(typed("pictureClose"));
    expect(onClose).toHaveBeenCalledOnce();
  });
});

describe("image lightbox zoom keys", () => {
  /** How far the picture is enlarged; 1 is fitted to the screen. */
  const scale = () =>
    Number(
      /scale\(([\d.]+)\)/.exec(
        page.getByRole("img", { name: "eins.png" }).element().style.transform,
      )?.[1] ?? 1,
    );

  it("zooms in with +, out with − and back to fit with 0", async () => {
    const [closer, away] = [typed("pictureZoom", 0), typed("pictureZoom", 1)];
    await open(gallery[0]!);
    await userEvent.keyboard(closer);
    expect(scale()).toBe(1.25);
    // "=": the same key without Shift on many keyboards.
    await userEvent.keyboard("=");
    expect(scale()).toBe(1.5625);
    await userEvent.keyboard(away);
    expect(scale()).toBe(1.25);
    await userEvent.keyboard(closer + typed("pictureWhole"));
    expect(scale()).toBe(1);
    // Never smaller than fitted.
    await userEvent.keyboard("-");
    expect(scale()).toBe(1);
  });

  it("leaves Ctrl and + to the browser", async () => {
    await open(gallery[0]!);
    await userEvent.keyboard("{Control>}+{/Control}");
    expect(scale()).toBe(1);
  });
});

describe("image lightbox bar", () => {
  const file: LightboxImage = {
    ...picture("eins"),
    open: "/api/attachments/eins",
    download: "/api/attachments/eins?download=1",
  };
  const button = (name: string) => page.getByRole("button", { name });
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("says who sent the picture and when, and jumps to the message", async () => {
    const { onClose, onJump } = await open(file);
    await expect.element(page.getByText("Bea")).toBeVisible();
    await expect.element(page.getByText(/^27\.11\.2025/)).toBeVisible();
    await userEvent.click(button("Zur Nachricht springen"));
    expect(onClose).toHaveBeenCalledOnce();
    expect(onJump).toHaveBeenCalledExactlyOnceWith("m1");
  });

  it("copies the picture and the file's full address, and says so", async () => {
    const write = vi.spyOn(navigator.clipboard, "write").mockResolvedValue();
    const writeText = vi
      .spyOn(navigator.clipboard, "writeText")
      .mockResolvedValue();
    await open(file);
    await userEvent.click(button("Bild kopieren"));
    await expect.element(page.getByText("Bild kopiert.")).toBeVisible();
    expect(write).toHaveBeenCalledOnce();
    await userEvent.click(button("Link kopieren"));
    await expect.element(page.getByText("Link kopiert.")).toBeVisible();
    expect(writeText).toHaveBeenCalledExactlyOnceWith(
      `${location.origin}/api/attachments/eins`,
    );
  });

  it("says when the picture could not be copied", async () => {
    vi.spyOn(navigator.clipboard, "write").mockRejectedValue(new Error("no"));
    await open(file);
    await userEvent.click(button("Bild kopieren"));
    await expect
      .element(page.getByText("Das Bild konnte nicht kopiert werden."))
      .toBeVisible();
  });

  it("offers only the link where the browser cannot copy pictures", async () => {
    vi.stubGlobal("ClipboardItem", undefined);
    await open(file);
    await expect.element(button("Link kopieren")).toBeVisible();
    await expect.element(button("Bild kopieren")).not.toBeInTheDocument();
  });

  it("has no address to copy for a picture that is no file of the server", async () => {
    await open(picture("eins"));
    await expect.element(button("Bild kopieren")).toBeVisible();
    await expect.element(button("Link kopieren")).not.toBeInTheDocument();
  });

  describe("sharing (GEL-348)", () => {
    const share = vi.fn<(data: ShareData) => Promise<void>>();
    const canShare = vi.fn<(data?: ShareData) => boolean>();
    beforeEach(() => {
      share.mockReset().mockResolvedValue();
      canShare.mockReset().mockReturnValue(true);
      // Chromium has neither on every system.
      Object.defineProperties(navigator, {
        share: { configurable: true, value: share },
        canShare: { configurable: true, value: canShare },
      });
    });
    afterEach(() => {
      Reflect.deleteProperty(navigator, "share");
      Reflect.deleteProperty(navigator, "canShare");
    });
    const original = () =>
      vi
        .spyOn(window, "fetch")
        .mockResolvedValue(
          new Response(new Blob(["original"], { type: "image/png" })),
        );

    it("hands the original file to the share sheet", async () => {
      const fetched = original();
      await open({ ...file, full: "/api/attachments/eins" });
      await userEvent.click(button("Teilen…"));
      await expect.poll(() => share.mock.calls.length).toBe(1);
      expect(fetched.mock.lastCall?.[0]).toBe("/api/attachments/eins");
      const [shared] = share.mock.lastCall![0].files!;
      expect(shared!.name).toBe("eins.png");
      expect(await shared!.text()).toBe("original");
    });

    it("says in the viewer when another tap is needed, and shares the same file", async () => {
      const fetched = original();
      share.mockRejectedValueOnce(new DOMException("", "NotAllowedError"));
      await open(file);
      await userEvent.click(button("Teilen…"));
      await expect
        .element(page.getByText("Zum Teilen noch einmal tippen"))
        .toBeVisible();
      await userEvent.click(button("Teilen…"));
      await expect.poll(() => share.mock.calls.length).toBe(2);
      expect(fetched).toHaveBeenCalledOnce();
    });

    it("says in the viewer when the picture cannot be shared", async () => {
      vi.spyOn(window, "fetch").mockResolvedValue(
        new Response(null, { status: 404 }),
      );
      await open(file);
      await userEvent.click(button("Teilen…"));
      await expect
        .element(page.getByText("Das Bild konnte nicht geteilt werden."))
        .toBeVisible();
      expect(share).not.toHaveBeenCalled();
    });

    it("is offered only where the browser shares files, and for a file to download", async () => {
      await open(picture("eins"));
      await expect.element(shown("eins.png")).toBeVisible();
      await expect.element(button("Teilen…")).not.toBeInTheDocument();
      await cleanup();
      await vi.waitFor(() => expect(history.state?.lightbox).toBeFalsy());
      canShare.mockReturnValue(false);
      await open(file);
      await expect.element(button("Bild kopieren")).toBeVisible();
      await expect.element(button("Teilen…")).not.toBeInTheDocument();
    });
  });
});
