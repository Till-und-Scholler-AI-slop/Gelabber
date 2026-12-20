// The preview images of others' Lives (GEL-222): when they are asked for,
// and when they go.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { releaseUserScope } from "../auth/release.ts";
import {
  livePreviewKey,
  onLivePreviewFrame,
  PREVIEW_LIFE_MS,
  renewLivePreviews,
  showLivePreview,
  useLivePreviews,
} from "./livePreviews.ts";
import { applyVoiceSig, resetVoiceRoster } from "./roster.ts";

const ADA = { serverId: "srv", channelId: "lounge", userId: "ada" };

type Answer = () => Response | Promise<Response>;
const picture =
  (name: string): Answer =>
  () =>
    new Response(name);
const none: Answer = () =>
  Response.json({ error: "not_found" }, { status: 404 });

describe("preview images of others' Lives", () => {
  let answers: Answer[];
  let asked: number;
  let hides: (() => void)[];
  /** When a picture that arrived can be drawn. */
  let drawable: Promise<void>;

  const settle = () => vi.advanceTimersByTimeAsync(0);
  const shown = () => useLivePreviews.getState()[livePreviewKey(ADA)] ?? null;
  const show = () => {
    const hide = showLivePreview(ADA);
    hides.push(hide);
    return hide;
  };
  const lp = (n?: number) =>
    onLivePreviewFrame({ op: "lp", s: "srv", c: "lounge", u: "ada", n });
  const sig = (t: "p" | "u" | "l") =>
    applyVoiceSig({ op: "sig", t, s: "srv", c: "lounge", u: "ada", k: "s" });
  const snapshot = (ls: number) =>
    applyVoiceSig({
      op: "sig",
      t: "r",
      s: "srv",
      snap: [{ u: "ada", c: "lounge", s: true, ls }],
    });

  beforeEach(() => {
    vi.useFakeTimers();
    answers = [];
    asked = 0;
    hides = [];
    drawable = Promise.resolve();
    const names = new Map<string, string>();
    let next = 0;
    vi.stubGlobal("fetch", async (url: string) => {
      expect(url).toBe("/api/channels/lounge/live-preview/ada");
      asked += 1;
      return (answers.shift() ?? none)();
    });
    // The address of a picture says which one it is.
    vi.spyOn(URL, "createObjectURL").mockImplementation(() => {
      const url = `blob:${++next}`;
      names.set(url, url);
      return url;
    });
    vi.spyOn(URL, "revokeObjectURL").mockImplementation((url) => {
      expect(names.delete(url)).toBe(true);
      expect(Object.values(useLivePreviews.getState())).not.toContain(url);
    });
    vi.stubGlobal(
      "Image",
      class {
        src = "";
        decode = () => drawable;
      },
    );
    sig("p");
  });

  afterEach(() => {
    for (const hide of hides) hide();
    resetVoiceRoster();
    expect(useLivePreviews.getState()).toEqual({});
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it("is asked for when it shows, not before", async () => {
    answers = [picture("one")];
    lp(1);
    await settle();
    expect(asked).toBe(0);
    show();
    await settle();
    expect(shown()).toBe("blob:1");
    show();
    await settle();
    expect(asked).toBe(1);
  });

  it("gives way to a newer one only once that is here", async () => {
    const { promise, resolve } = Promise.withResolvers<Response>();
    answers = [picture("one"), () => promise];
    show();
    await settle();
    lp(5);
    await settle();
    expect(asked).toBe(2);
    expect(shown()).toBe("blob:1");
    resolve(new Response("two"));
    await settle();
    expect(shown()).toBe("blob:2");
    lp(5);
    lp(4);
    await settle();
    expect(asked).toBe(2);
  });

  it("waits with a newer one until it shows again", async () => {
    answers = [picture("one"), picture("two")];
    const hide = show();
    await settle();
    hide();
    hides = [];
    lp(5);
    await settle();
    expect(asked).toBe(1);
    show();
    await settle();
    expect(shown()).toBe("blob:2");
  });

  it("goes when the streamer takes it back", async () => {
    answers = [picture("one")];
    show();
    await settle();
    lp();
    expect(shown()).toBeNull();
    show();
    await settle();
    expect(asked).toBe(1);
  });

  it("goes when the server has none", async () => {
    answers = [picture("one"), none];
    show();
    await settle();
    lp(5);
    await settle();
    expect(shown()).toBeNull();
  });

  it("goes two minutes after it came without a newer one", async () => {
    answers = [picture("one")];
    show();
    await settle();
    await vi.advanceTimersByTimeAsync(PREVIEW_LIFE_MS - 1);
    expect(shown()).toBe("blob:1");
    await vi.advanceTimersByTimeAsync(1);
    expect(shown()).toBeNull();
  });

  it.each(["u", "l"] as const)("goes with its Live (%s)", async (end) => {
    answers = [picture("one")];
    show();
    await settle();
    sig(end);
    expect(shown()).toBeNull();
  });

  it("never stands for the next Live, also when it comes late", async () => {
    const late = Promise.withResolvers<Response>();
    answers = [() => late.promise, picture("next")];
    show();
    await settle();
    sig("u");
    sig("p");
    await settle();
    expect(shown()).toBe("blob:1");
    late.resolve(new Response("old"));
    await settle();
    expect(shown()).toBe("blob:1");
    expect(asked).toBe(2);
  });

  it("never stands for the next Live when only its drawing was late", async () => {
    answers = [picture("old"), none];
    const drawn = Promise.withResolvers<void>();
    drawable = drawn.promise;
    show();
    await settle();
    sig("u");
    sig("p");
    drawn.resolve();
    await settle();
    expect(shown()).toBeNull();
  });

  it("goes when a snapshot shows another Live of the same person", async () => {
    answers = [picture("one")];
    snapshot(1_000);
    show();
    await settle();
    snapshot(1_000);
    expect(shown()).toBe("blob:1");
    snapshot(2_000);
    expect(shown()).toBeNull();
    await settle();
    expect(asked).toBe(2);
  });

  it("goes with the sign-in", async () => {
    answers = [picture("one")];
    show();
    await settle();
    releaseUserScope(null);
    expect(shown()).toBeNull();
  });

  it("is asked for again after the gateway was away", async () => {
    answers = [picture("one"), picture("two")];
    show();
    await settle();
    renewLivePreviews();
    await settle();
    expect(shown()).toBe("blob:2");
  });
});
