import { beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useInterfacePreferences } from "../interface/preferences.ts";
import type { LinkPreview } from "../messages/types.ts";
import { contrast } from "../theme/model.ts";
import { builtinTheme } from "../theme/presets.ts";
import { applyDefinition } from "../theme/theme.ts";
import {
  LinkPreviews,
  PageCard,
  PreviewMedia,
  PreviewPicture,
} from "./LinkPreviews.tsx";
import { OpenViewer } from "./openViewer.ts";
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

function reduceMotion(reduce: boolean) {
  useInterfacePreferences
    .getState()
    .patch({ motion: reduce ? "reduce" : "system" });
}

const toggle = () => page.getByRole("button", { name: "katze.gif, Animation" });
const still = () => document.querySelector("canvas.lr-preview-still");

describe("a page's card (GEL-124)", () => {
  const url = "https://a.example/";
  const image = (n: number, src = `${TWO_FRAMES}#${n}`) => ({
    url: src,
    width: 1200,
    height: 630,
  });
  const large = (n: number, total: number) =>
    page.getByRole("button", {
      name: `Bild ${n} von ${total} vergrößern: Artikel`,
    });

  it("shows several images in a grid and opens the one clicked", async () => {
    const spy = vi.fn();
    await render(
      <OpenViewer.Provider value={spy}>
        <PageCard
          preview={{
            url,
            title: "Artikel",
            image: image(1),
            more_images: [image(2), image(3), image(4)],
          }}
          onRemove={null}
        />
      </OpenViewer.Provider>,
    );
    const box = (n: number) =>
      large(n, 4).element().getBoundingClientRect().toJSON();
    expect(box(2).top).toBe(box(1).top);
    expect(box(2).left).toBeGreaterThanOrEqual(box(1).right);
    expect(box(3).left).toBe(box(1).left);
    expect(box(3).top).toBeGreaterThanOrEqual(box(1).bottom);
    expect(box(4).top).toBe(box(3).top);
    await userEvent.click(large(3, 4));
    const { image: opened, gallery } = spy.mock.calls[0]![0];
    expect(opened).toMatchObject({ src: image(3).url, filename: "Artikel" });
    expect(gallery.map((one: { src: string }) => one.src)).toEqual(
      [1, 2, 3, 4].map((n) => image(n).url),
    );
  });

  it("goes on without an image that cannot load", async () => {
    await render(
      <PageCard
        preview={{
          url,
          title: "Artikel",
          image: image(1),
          // The test server has no such picture.
          more_images: [image(2, "/api/previews/gone/gone")],
        }}
        onRemove={null}
      />,
    );
    await expect
      .element(page.getByRole("button", { name: "Bild vergrößern: Artikel" }))
      .toBeVisible();
    expect(document.querySelectorAll("img")).toHaveLength(1);
  });

  it("takes the page's colour for its stripe where the theme shows it", async () => {
    const navy = "#0a1a3a";
    const stripe = () =>
      getComputedStyle(document.querySelector("article")!).borderLeftColor;
    const panel = (id: string) => builtinTheme(id).colors.panel;
    expect(contrast(navy, panel("light"))).toBeGreaterThan(3);
    expect(contrast(navy, panel("dark"))).toBeLessThan(3);
    const card = (theme_color?: string) => (
      <PageCard
        preview={{ url, title: "Artikel", theme_color }}
        onRemove={null}
      />
    );
    applyDefinition(builtinTheme("dark"));
    const { rerender } = await render(card());
    const accent = stripe();
    await rerender(card(navy));
    expect(stripe()).toBe(accent);
    // The card follows the theme while it is open.
    applyDefinition(builtinTheme("light"));
    await expect.poll(stripe).toBe("rgb(10, 26, 58)");
    applyDefinition(builtinTheme("dark"));
    await expect.poll(stripe).toBe(accent);
  });
});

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
      <OpenViewer.Provider value={spy}>
        <PreviewPicture preview={photo} onRemove={null} />
      </OpenViewer.Provider>,
    );
    await userEvent.click(
      page.getByRole("button", { name: "Bild vergrößern: foto.png" }),
    );
    expect(spy).toHaveBeenCalledWith({
      image: {
        id: "preview:https://pics.example/foto.png",
        src: TWO_FRAMES,
        filename: "foto.png",
      },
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

it("covers the card of a link in a spoiler until it is clicked (GEL-112)", async () => {
  const { container } = await render(
    <LinkPreviews
      messageId="m1"
      canRemove
      previews={[
        {
          url: "https://a.example/ende",
          title: "So endet es",
          image: { url: "/api/previews/a", width: 600, height: 300 },
          spoiler: true,
        },
        { url: "https://b.example/", title: "Offen" },
      ]}
    />,
  );
  await expect.element(page.getByText("Offen")).toBeVisible();
  expect(container.innerHTML).not.toMatch(/So endet es|a\.example/);
  expect(container.querySelector("img")).toBeNull();
  expect(
    page.getByRole("button", { name: "Vorschauen entfernen" }).elements(),
  ).toHaveLength(2);
  await page.getByRole("button", { name: "Spoiler anzeigen" }).click();
  await expect.element(page.getByText("So endet es")).toBeVisible();
});
