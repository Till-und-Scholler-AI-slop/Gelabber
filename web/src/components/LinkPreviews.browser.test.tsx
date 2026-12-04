import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useInterfacePreferences } from "../interface/preferences.ts";
import type { LinkPreview } from "../messages/types.ts";
import { PreviewMedia, PreviewPicture } from "./LinkPreviews.tsx";
import { OpenImage } from "./openImage.ts";
// The real layout: the picture keeps its box while its first frame comes
// and goes, as it does under the pointer in the app.
import "./chat.css";

// A 1×1 GIF with two frames, red then blue, 10 s each: data, so nothing
// is fetched, and long frames, so the first one is what a test sees.
const TWO_FRAMES =
  "data:image/gif;base64,R0lGODlhAQABAPEAAP8AAAAA/wAAAAAAACH/C05FVFNDQVBFMi4wAwEAAAAh+QQA6AMAACwAAAAAAQABAAACAkQBACH5BADoAwAALAAAAAABAAEAAAICTAEAOw==";

const gif: LinkPreview = {
  url: "https://pics.example/katze.gif",
  kind: "image",
  image: { url: TWO_FRAMES, width: 120, height: 80, animated: true },
};

function reduceMotion(reducedMotion: boolean) {
  useInterfacePreferences.getState().patch({ reducedMotion });
}

const toggle = () => page.getByRole("button", { name: "katze.gif, Animation" });
const still = () => document.querySelector("canvas.lr-preview-still");

describe("a direct picture link (GEL-159)", () => {
  beforeEach(() => reduceMotion(false));

  it("plays an animated picture and can be paused", async () => {
    await render(<PreviewPicture preview={gif} onRemove={null} />);
    await expect.element(toggle()).toHaveAttribute("aria-pressed", "true");
    expect(still()).toBeNull();
    await userEvent.click(toggle());
    await expect.element(toggle()).toHaveAttribute("aria-pressed", "false");
    expect(still()).not.toBeNull();
    expect(document.querySelector("img")?.classList.contains("is-paused")).toBe(
      true,
    );
    await expect.element(page.getByText("GIF")).toBeVisible();
  });

  it("shows the first frame under reduced motion and plays on hover or click", async () => {
    reduceMotion(true);
    // The pointer away from where the picture appears: a test before may
    // have left it there, and hovering plays it.
    await userEvent.hover(page.elementLocator(document.body));
    await render(<PreviewPicture preview={gif} onRemove={null} />);
    await expect.element(toggle()).toHaveAttribute("aria-pressed", "false");
    await expect
      .poll(() => {
        const canvas = still() as HTMLCanvasElement | null;
        const pixel = canvas?.getContext("2d")?.getImageData(0, 0, 1, 1).data;
        return pixel ? [...pixel] : null;
      })
      .toEqual([255, 0, 0, 255]);
    await userEvent.hover(toggle());
    await expect.element(toggle()).toHaveAttribute("aria-pressed", "true");
    expect(still()).toBeNull();
    await userEvent.unhover(toggle());
    await expect.element(toggle()).toHaveAttribute("aria-pressed", "false");
    // A click without hover, as a touch or a key gives: the reader's choice
    // holds after the pointer leaves. (A mouse that hovers first toggles
    // what it sees, as a GIF message does.)
    (toggle().element() as HTMLElement).click();
    await expect.element(toggle()).toHaveAttribute("aria-pressed", "true");
    await userEvent.hover(toggle());
    await userEvent.unhover(toggle());
    await expect.element(toggle()).toHaveAttribute("aria-pressed", "true");
  });

  it("opens a still picture large", async () => {
    const spy = vi.fn();
    const photo: LinkPreview = {
      url: "https://pics.example/foto.png",
      kind: "image",
      image: { url: TWO_FRAMES, width: 120, height: 80 },
    };
    await render(
      <OpenImage.Provider value={spy}>
        <PreviewPicture preview={photo} onRemove={null} />
      </OpenImage.Provider>,
    );
    await userEvent.click(
      page.getByRole("button", { name: "Bild vergrößern: foto.png" }),
    );
    expect(spy).toHaveBeenCalledWith({
      id: "preview:https://pics.example/foto.png",
      src: TWO_FRAMES,
      filename: "foto.png",
    });
  });

  it("shows the address when the picture cannot load", async () => {
    // The test server has no such picture.
    const gone: LinkPreview = {
      url: "https://pics.example/foto.png",
      kind: "image",
      image: {
        url: "/api/previews/00000000-0000-0000-0000-000000000000/11111111-1111-1111-1111-111111111111",
        width: 120,
        height: 80,
      },
    };
    await render(<PreviewPicture preview={gone} onRemove={null} />);
    await expect
      .element(
        page.getByRole("link", { name: "https://pics.example/foto.png" }),
      )
      .toBeVisible();
    expect(document.querySelector("img")).toBeNull();
  });
});

describe("a direct video or audio link (GEL-159)", () => {
  for (const [kind, tag, label] of [
    ["video", "video", "Video abspielen: clip.mp4"],
    ["audio", "audio", "Audio abspielen: clip.mp4"],
  ] as const) {
    it(`loads ${kind} from its source only after the click`, async () => {
      await render(
        <PreviewMedia
          preview={{
            url: "https://media.invalid/clip.mp4",
            kind,
            title: "clip.mp4",
          }}
          onRemove={null}
        />,
      );
      await expect
        .element(page.getByText("Lädt von media.invalid"))
        .toBeVisible();
      expect(document.querySelector(tag)).toBeNull();
      // The .invalid host fails at once and the player goes again: what
      // mounted is recorded as it mounts.
      const mounted: (string | null)[] = [];
      const watch = new MutationObserver((records) => {
        for (const record of records)
          for (const node of record.addedNodes)
            if (node instanceof Element && node.matches(tag))
              mounted.push(node.getAttribute("src"));
      });
      watch.observe(document.body, { childList: true, subtree: true });
      await userEvent.click(page.getByRole("button", { name: label }));
      await expect
        .poll(() => mounted)
        .toEqual(["https://media.invalid/clip.mp4"]);
      watch.disconnect();
    });
  }

  it("says when the media cannot play and keeps the link", async () => {
    await render(
      <PreviewMedia
        preview={{
          url: "https://media.invalid/clip.mp4",
          kind: "video",
          title: "clip.mp4",
        }}
        onRemove={null}
      />,
    );
    await userEvent.click(
      page.getByRole("button", { name: "Video abspielen: clip.mp4" }),
    );
    // The .invalid host never resolves: the player fails by itself.
    await expect
      .element(page.getByText("Wiedergabe nicht möglich."))
      .toBeVisible();
    expect(document.querySelector("video")).toBeNull();
    await expect
      .element(page.getByRole("link", { name: "clip.mp4" }))
      .toHaveAttribute("href", "https://media.invalid/clip.mp4");
  });
});
