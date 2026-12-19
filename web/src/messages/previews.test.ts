import { describe, expect, it } from "vitest";

import { hidesLinkText, linkFileName } from "./previews.ts";
import { asPreviewList, type LinkPreview } from "./types.ts";

describe("link previews from the wire", () => {
  it("keeps whole previews and drops what the API would never send", () => {
    expect(
      asPreviewList([
        {
          url: "https://a.example/",
          title: "A",
          image: { url: "/api/previews/x/y", width: 10, height: 5 },
          youtube_id: "dQw4w9WgXcQ",
        },
        { url: "javascript:alert(1)", title: "x" },
        {
          url: "https://b.example/",
          image: { url: "https://b.example/i.png", width: 1, height: 1 },
          youtube_id: 'nope"><script>',
        },
        null,
      ]),
    ).toEqual([
      {
        url: "https://a.example/",
        title: "A",
        image: { url: "/api/previews/x/y", width: 10, height: 5 },
        youtube_id: "dQw4w9WgXcQ",
      },
      { url: "https://b.example/" },
    ]);
  });

  it("keeps what a page says about itself and drops what cannot be shown", () => {
    const image = (n: number) => ({
      url: `/api/previews/x/${n}`,
      width: 10,
      height: 5,
    });
    const url = "https://a.example/";
    expect(
      asPreviewList([
        {
          url,
          image: image(1),
          more_images: [image(2), { ...image(3), url: "https://b.example/" }],
          author: "Ada",
          published_on: "2026-03-01",
          theme_color: "#ff8800",
        },
        {
          url,
          image: image(1),
          // Redis' cjson writes an empty list as an object.
          more_images: {},
          author: 7,
          published_on: "2026-13-01",
          theme_color: "red;--lr-panel:#000",
        },
        { url, more_images: [1, 2, 3, 4, 5].map(image) },
      ]),
    ).toEqual([
      {
        url,
        image: image(1),
        more_images: [image(2)],
        author: "Ada",
        published_on: "2026-03-01",
        theme_color: "#ff8800",
      },
      { url, image: image(1) },
      { url, more_images: [1, 2, 3].map(image) },
    ]);
  });

  it("reads anything but a list as no previews", () => {
    expect(asPreviewList({})).toEqual([]);
    expect(asPreviewList(undefined)).toEqual([]);
  });

  it("keeps the kind of picture, video and audio previews", () => {
    expect(
      asPreviewList([
        {
          url: "https://a.example/k.gif",
          kind: "image",
          image: {
            url: "/api/previews/x/y",
            width: 640,
            height: 360,
            animated: true,
          },
        },
        { url: "https://a.example/c.mp4", kind: "video", title: "c.mp4" },
        { url: "https://a.example/p", kind: "hologram", title: "P" },
        {
          url: "https://a.example/s.png",
          kind: "image",
          image: {
            url: "/api/previews/x/z",
            width: 2,
            height: 1,
            animated: "yes",
          },
        },
      ]),
    ).toEqual([
      {
        url: "https://a.example/k.gif",
        kind: "image",
        image: {
          url: "/api/previews/x/y",
          width: 640,
          height: 360,
          animated: true,
        },
      },
      { url: "https://a.example/c.mp4", kind: "video", title: "c.mp4" },
      { url: "https://a.example/p", title: "P" },
      {
        url: "https://a.example/s.png",
        kind: "image",
        image: { url: "/api/previews/x/z", width: 2, height: 1 },
      },
    ]);
  });

  it("drops a picture preview without a picture from the API", () => {
    expect(
      asPreviewList([
        { url: "https://a.example/k.gif", kind: "image" },
        {
          url: "https://a.example/k.gif",
          kind: "image",
          image: { url: "https://a.example/k.gif", width: 1, height: 1 },
        },
      ]),
    ).toEqual([]);
  });
});

describe("the address of a picture link", () => {
  const url = "https://pics.example/katze.gif";
  const picture: LinkPreview[] = [
    {
      url,
      kind: "image",
      image: { url: "/api/previews/x/y", width: 640, height: 360 },
    },
  ];

  it("hides the address of a message that is only a picture link", () => {
    expect(hidesLinkText(url, picture)).toBe(true);
    expect(
      hidesLinkText(
        `  ${url}
`,
        picture,
      ),
    ).toBe(true);
    for (const content of [
      `schau ${url}`,
      `${url}!`,
      `<${url}>`,
      `||${url}||`,
      `${url} https://pics.example/b.gif`,
    ])
      expect(hidesLinkText(content, picture), content).toBe(false);
    const page: LinkPreview[] = [{ url, image: picture[0].image }];
    expect(hidesLinkText(url, page)).toBe(false);
    expect(hidesLinkText(url, [])).toBe(false);
    expect(hidesLinkText(url, [...picture, ...picture])).toBe(false);
  });

  it("reads the file name of a link", () => {
    expect(linkFileName("https://a.example/m/Mein%20Clip.mp4?x=1")).toBe(
      "Mein Clip.mp4",
    );
    expect(linkFileName("https://a.example/")).toBeUndefined();
    expect(linkFileName("https://a.example/%E0%A4%A")).toBeUndefined();
    expect(linkFileName("https://a.example/100%.png")).toBeUndefined();
    // Only blanks: no name, so the card names the host.
    expect(linkFileName("https://a.example/%20")).toBeUndefined();
  });
});
