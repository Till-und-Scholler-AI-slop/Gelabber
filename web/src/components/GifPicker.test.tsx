import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

// Whether animations start on their own: the switch and reduced motion
// (usePlayback.browser.test.tsx has the real ones).
const starts = vi.hoisted(() => ({ autoplay: true }));
vi.mock("../messages/displaySettings.ts", async (original) => ({
  ...(await original<typeof import("../messages/displaySettings.ts")>()),
  useAutoplay: () => starts.autoplay,
}));

import { ApiError } from "../api/client.ts";
import type { Gif } from "../messages/types.ts";
import { gifFeedStatus } from "../gifs/api.ts";
import { setLocale } from "../i18n/locale.ts";
import { GifImage, GifMessageButton } from "./GifPicker.tsx";

const gif: Gif = {
  provider: "klipy",
  slug: "hello-hi-662",
  title: "Hello",
  width: 498,
  height: 249,
  url: "https://static.klipy.com/ii/a/b.webp",
  still: "https://static.klipy.com/ii/a/b.jpg",
};

describe("gif image", () => {
  it("loads the animation or the still through the relay only", () => {
    const playing = renderToStaticMarkup(
      <GifImage gif={gif} playing alt="Hello" />,
    );
    expect(playing).toContain(
      `src="/api/gifs/media?url=${encodeURIComponent(gif.url)}"`,
    );
    const paused = renderToStaticMarkup(
      <GifImage gif={gif} playing={false} alt="Hello" />,
    );
    expect(paused).toContain(encodeURIComponent(gif.still!));
    expect(paused).not.toContain(encodeURIComponent(gif.url));
    expect(paused).not.toContain("static.klipy.com/");
  });

  it("shows a labelled placeholder instead of animating without a still", () => {
    const html = renderToStaticMarkup(
      <GifImage gif={{ ...gif, still: null }} playing={false} alt="Hello" />,
    );
    expect(html).not.toContain("<img");
    expect(html).toContain('aria-label="Hello"');
  });
});

describe("gif message", () => {
  afterEach(() => {
    starts.autoplay = true;
  });

  it("plays unless autoplay is off, then shows the still", () => {
    const playing = renderToStaticMarkup(<GifMessageButton gif={gif} />);
    expect(playing).toContain('aria-pressed="true"');
    expect(playing).toContain(encodeURIComponent(gif.url));
    expect(playing).not.toContain("lr-message-gif-badge");

    starts.autoplay = false;
    const still = renderToStaticMarkup(<GifMessageButton gif={gif} />);
    expect(still).toContain('aria-pressed="false"');
    expect(still).toContain(encodeURIComponent(gif.still!));
    expect(still).not.toContain(encodeURIComponent(gif.url));
    expect(still).toContain("lr-message-gif-badge");
  });

  it("has a neutral toggle name, the pressed state tells playback", () => {
    const html = renderToStaticMarkup(<GifMessageButton gif={gif} />);
    expect(html).toContain('aria-label="GIF: Hello, Animation"');
    expect(html).not.toContain("abspielen");
  });
});

describe("gif picker status", () => {
  const base = { pending: false, error: null, count: 0, query: "" };

  it("speaks English after a switch", () => {
    setLocale("en", { persist: false });
    try {
      expect(gifFeedStatus({ ...base, count: 1, query: "cat" })).toBe(
        "1 GIF for “cat”",
      );
      expect(gifFeedStatus({ ...base, count: 24 })).toBe("24 trending GIFs");
      expect(
        gifFeedStatus({
          ...base,
          error: new ApiError("upstream_quota", 503, "x", {}, 61),
        }),
      ).toBe(
        "This server has used up its GIF quota for now. Try again in 2 min.",
      );
    } finally {
      setLocale("de", { persist: false });
    }
  });

  it("says when the GIF budget allows the next request", () => {
    const limited = new ApiError("rate_limited", 429, "x", {}, 12);
    expect(gifFeedStatus({ ...base, error: limited })).toBe(
      "Zu viele GIF-Anfragen. Bitte in 12 s noch einmal versuchen.",
    );
    expect(
      gifFeedStatus({
        ...base,
        error: new ApiError("rate_limited", 429, "x"),
        count: 24,
      }),
    ).toContain("Zu viele Anfragen");
  });

  it("says when the server's GIF quota is back", () => {
    const quota = (retryAfter: number | null) =>
      gifFeedStatus({
        ...base,
        error: new ApiError("upstream_quota", 503, "x", {}, retryAfter),
      });
    expect(quota(45)).toBe(
      "Dieser Server hat sein GIF-Kontingent gerade aufgebraucht. Bitte in 45 s noch einmal versuchen.",
    );
    expect(quota(61)).toContain("in 2 Min. noch einmal");
    expect(quota(null)).toContain("Versuche es später.");
  });

  it("names a provider outage and other failures apart", () => {
    expect(
      gifFeedStatus({
        ...base,
        error: new ApiError("upstream_unavailable", 502, "x"),
      }),
    ).toBe("GIFs gehen gerade nicht. Versuche es später.");
    expect(gifFeedStatus({ ...base, error: new Error("boom") })).toBe(
      "GIFs konnten nicht geladen werden.",
    );
    expect(
      gifFeedStatus({ ...base, error: new Error("boom"), count: 24 }),
    ).toBe("Weitere GIFs konnten nicht geladen werden.");
  });

  it("counts results otherwise", () => {
    expect(gifFeedStatus({ ...base, pending: true })).toBe(
      "GIFs werden geladen …",
    );
    expect(gifFeedStatus(base)).toBe("Keine GIFs gefunden.");
    expect(gifFeedStatus({ ...base, count: 3, query: "hallo" })).toBe(
      "3 GIFs zu „hallo“",
    );
    expect(gifFeedStatus({ ...base, count: 3 })).toBe("3 angesagte GIFs");
  });
});
