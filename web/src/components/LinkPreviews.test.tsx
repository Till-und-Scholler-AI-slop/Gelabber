import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import { LinkPreviews } from "./LinkPreviews.tsx";

describe("a page's card", () => {
  const card = (preview: object) =>
    renderToStaticMarkup(
      <LinkPreviews
        messageId="m"
        canRemove={false}
        previews={[{ url: "https://a.example/", title: "A", ...preview }]}
      />,
    );
  const image = { url: "/api/previews/x/1", width: 1200, height: 630 };

  it("names author and day when the page gives them", () => {
    const html = card({
      image,
      author: "Ada <b>",
      published_on: "2026-03-01",
    });
    expect(html).toContain('class="lr-preview-author">Ada &lt;b&gt;</span>');
    expect(html).toContain(
      'class="lr-preview-date" dateTime="2026-03-01">1. März 2026</time>',
    );
  });

  it("stays as it was without the new fields", () => {
    const html = card({ image });
    expect(html).toContain('<article class="lr-preview is-large" aria-label');
    expect(html).toContain('class="lr-preview-image"');
    for (const added of ["-author", "-date", "-tile", "style="])
      expect(html).not.toContain(added);
  });
});

// Markup only: what the cards show before anything loads (GEL-159).
describe("direct media link previews", () => {
  it("shows a direct picture alone, in the box of an attachment", () => {
    const html = renderToStaticMarkup(
      <LinkPreviews
        messageId="m"
        canRemove={false}
        previews={[
          {
            url: "https://pics.example/a/foto.png",
            kind: "image",
            image: { url: "/api/previews/x/y", width: 1200, height: 630 },
          },
        ]}
      />,
    );
    expect(html).toContain("lr-preview-picture");
    expect(html).toContain('src="/api/previews/x/y"');
    expect(html).toContain('alt="foto.png"');
    expect(html).toContain("width:min(100%, 400px)");
    expect(html).toContain("aspect-ratio:400 / 210");
    expect(html).not.toContain("lr-preview-text");
    expect(html).not.toContain("<article");
    expect(html).not.toContain("pics.example");
  });

  it("offers media to play without loading it", () => {
    const html = renderToStaticMarkup(
      <LinkPreviews
        messageId="m"
        canRemove={false}
        previews={[
          {
            url: "https://media.example/clip.mp4",
            kind: "video",
            title: "clip.mp4",
          },
          {
            url: "https://media.example/lied.mp3",
            kind: "audio",
            title: "lied.mp3",
          },
        ]}
      />,
    );
    expect(html.split("Lädt von media.example").length - 1).toBe(2);
    expect(html).toContain('aria-label="Video abspielen: clip.mp4"');
    expect(html).toContain('aria-label="Audio abspielen: lied.mp3"');
    expect(html).not.toContain("<video");
    expect(html).not.toContain("<audio");
    expect(html).not.toContain('src="https://media.example');
  });
});
