// What the streamer's client sends while a Live with "Vorschaubild zeigen"
// runs (GEL-222).
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { livePreviewImage } from "./livePreviewImage.ts";
import { LivePreviewSender, PREVIEW_EVERY_MS } from "./livePreviewSender.ts";
import { reportLivePreviews } from "./livePreviewSupport.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import { IDLE_VOICE, useVoice } from "./voiceStore.ts";

vi.mock("./livePreviewImage.ts", () => ({ livePreviewImage: vi.fn() }));

type Answer = () => Response | Promise<Response>;

const stored: Answer = () => new Response(null, { status: 204 });
const refused =
  (status: number, error: string, retry_after?: number): Answer =>
  () =>
    Response.json({ error, retry_after }, { status });

/** A source whose pictures say its name. */
const source = (name: string) => ({ id: name }) as MediaStream;

/** An answer that arrives once `arrive` is called. */
function later(answer: Answer = stored) {
  const { promise, resolve } = Promise.withResolvers<void>();
  return { answer: () => promise.then(answer), arrive: resolve };
}

describe("the preview image of the own Live", () => {
  let sender: LivePreviewSender;
  let failures: unknown[];
  let answers: Answer[];
  /** "PUT desk", "DELETE", in the order the server got them. */
  let requests: string[];

  const settle = () => vi.advanceTimersByTimeAsync(0);
  const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms);
  const show = (on: boolean) =>
    useMediaSettings.getState().patch({ livePreview: on });
  const goLive = (stream: MediaStream) => {
    useVoice.setState({
      status: "joined",
      channelId: "lounge",
      sharing: true,
      localScreen: stream,
    });
    sender.announced();
  };

  beforeEach(() => {
    vi.useFakeTimers();
    failures = [];
    answers = [];
    requests = [];
    sender = new LivePreviewSender((error) => failures.push(error));
    vi.mocked(livePreviewImage)
      .mockReset()
      .mockImplementation(async (stream) => new Blob([stream.id]));
    vi.stubGlobal("fetch", async (url: string, init: RequestInit) => {
      expect(url).toBe("/api/channels/lounge/live-preview");
      const picture =
        init.body instanceof Blob ? ` ${await init.body.text()}` : "";
      requests.push(`${init.method}${picture}`);
      return (answers.shift() ?? stored)();
    });
    reportLivePreviews(true);
    show(true);
  });

  afterEach(async () => {
    useVoice.setState({ ...IDLE_VOICE });
    await settle();
    resetMediaSettingsForTests();
    reportLivePreviews(undefined);
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it("goes out at the start and again every minute", async () => {
    goLive(source("desk"));
    await settle();
    expect(requests).toEqual(["PUT desk"]);
    await pass(PREVIEW_EVERY_MS - 1);
    expect(requests).toHaveLength(1);
    await pass(1);
    expect(requests).toEqual(["PUT desk", "PUT desk"]);
    await pass(PREVIEW_EVERY_MS);
    expect(requests).toHaveLength(3);
  });

  it("stays home with the switch off, and on a server that takes none", async () => {
    show(false);
    goLive(source("desk"));
    await pass(2 * PREVIEW_EVERY_MS);
    expect(requests).toEqual([]);
    reportLivePreviews(undefined);
    show(true);
    await pass(2 * PREVIEW_EVERY_MS);
    expect(requests).toEqual([]);
    expect(livePreviewImage).not.toHaveBeenCalled();
  });

  it("goes out at once when switched on, and is taken back when switched off", async () => {
    show(false);
    goLive(source("desk"));
    await settle();
    show(true);
    await settle();
    expect(requests).toEqual(["PUT desk"]);
    show(false);
    await settle();
    expect(requests).toEqual(["PUT desk", "DELETE"]);
    await pass(2 * PREVIEW_EVERY_MS);
    expect(requests).toHaveLength(2);
  });

  it("is taken back only after a picture on its way has arrived", async () => {
    const upload = later();
    answers = [upload.answer];
    goLive(source("desk"));
    await settle();
    show(false);
    await settle();
    expect(requests).toEqual(["PUT desk"]);
    upload.arrive();
    await settle();
    expect(requests).toEqual(["PUT desk", "DELETE"]);
  });

  it("goes out again only after it was taken back", async () => {
    goLive(source("desk"));
    await settle();
    const removal = later();
    answers = [removal.answer];
    show(false);
    await settle();
    show(true);
    await settle();
    expect(requests).toEqual(["PUT desk", "DELETE"]);
    removal.arrive();
    await settle();
    expect(requests).toEqual(["PUT desk", "DELETE", "PUT desk"]);
  });

  it("is taken back again when the server did not hear the first time", async () => {
    goLive(source("desk"));
    await settle();
    answers = [refused(500, "internal")];
    show(false);
    await settle();
    expect(requests).toEqual(["PUT desk", "DELETE"]);
    await pass(PREVIEW_EVERY_MS);
    expect(requests).toEqual(["PUT desk", "DELETE", "DELETE"]);
  });

  it("shows the new source at once after a switch", async () => {
    goLive(source("desk"));
    await settle();
    await pass(30_000);
    useVoice.setState({ localScreen: source("game") });
    await settle();
    expect(requests).toEqual(["PUT desk", "PUT game"]);
    await pass(PREVIEW_EVERY_MS - 1);
    expect(requests).toHaveLength(2);
    await pass(1);
    expect(requests).toEqual(["PUT desk", "PUT game", "PUT game"]);
  });

  it("takes the old source back when the new one has to wait", async () => {
    goLive(source("desk"));
    await settle();
    answers = [refused(429, "rate_limited", 7)];
    useVoice.setState({ localScreen: source("game") });
    await settle();
    expect(requests).toEqual(["PUT desk", "PUT game", "DELETE"]);
    await pass(6_999);
    expect(requests).toHaveLength(3);
    await pass(1);
    expect(requests).toEqual(["PUT desk", "PUT game", "DELETE", "PUT game"]);
    expect(livePreviewImage).toHaveBeenCalledTimes(3);
  });

  it("never sends a picture taken before the switch after it", async () => {
    const taken = later();
    vi.mocked(livePreviewImage).mockImplementationOnce(async (stream) => {
      await taken.answer();
      return new Blob([stream.id]);
    });
    goLive(source("desk"));
    await settle();
    useVoice.setState({ localScreen: source("game") });
    taken.arrive();
    await settle();
    expect(requests).toEqual(["PUT game"]);
  });

  it("tries again shortly while the server has not heard of the Live, a few times only", async () => {
    answers = [refused(403, "forbidden"), refused(403, "forbidden")];
    goLive(source("desk"));
    await pass(3_000);
    expect(requests).toEqual(["PUT desk", "PUT desk", "PUT desk"]);
    expect(failures).toEqual([]);
    answers = Array.from({ length: 50 }, () => refused(403, "forbidden"));
    await pass(PREVIEW_EVERY_MS - 1_000);
    const before = requests.length;
    await pass(PREVIEW_EVERY_MS - 10_000);
    expect(requests.length - before).toBeLessThan(10);
  });

  it("tries again with the next minute after a failure", async () => {
    vi.mocked(livePreviewImage).mockRejectedValueOnce(new Error("no picture"));
    goLive(source("desk"));
    await settle();
    expect(requests).toEqual([]);
    expect(failures).toHaveLength(1);
    await pass(PREVIEW_EVERY_MS);
    expect(requests).toEqual(["PUT desk"]);
  });

  it("ends with the Live", async () => {
    goLive(source("desk"));
    await settle();
    useVoice.setState({ localScreen: null, sharing: false });
    show(false);
    show(true);
    await pass(2 * PREVIEW_EVERY_MS);
    expect(requests).toEqual(["PUT desk"]);
  });

  it("sends nothing more when the Live ends during a refused upload", async () => {
    goLive(source("desk"));
    await settle();
    const refusal = later(refused(429, "rate_limited", 7));
    answers = [refusal.answer];
    useVoice.setState({ localScreen: source("game") });
    await settle();
    useVoice.setState({ localScreen: null, sharing: false });
    refusal.arrive();
    await pass(PREVIEW_EVERY_MS);
    expect(requests).toEqual(["PUT desk", "PUT game"]);
  });

  it("goes out again when the Live is announced again", async () => {
    const desk = source("desk");
    goLive(desk);
    await settle();
    await pass(20_000);
    sender.announced();
    await settle();
    expect(requests).toEqual(["PUT desk", "PUT desk"]);
  });
});
