import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "vitest-browser-react";

import "../index.css";
import "./viewer.css";
import { followCameraSize, SMALL_AFTER_MS } from "./cameraSizes.ts";
import { VoiceTile } from "./VoiceTile.tsx";

/** A camera whose sent height the test sets, as its layers do. */
function camera() {
  const canvas = document.createElement("canvas");
  const context = canvas.getContext("2d")!;
  const stream = canvas.captureStream();
  const send = (height: number) => {
    canvas.width = (height * 16) / 9;
    canvas.height = height;
  };
  send(720);
  let next = 0;
  const draw = (now: number) => {
    context.fillStyle = now % 2 > 1 ? "#246" : "#642";
    context.fillRect(0, 0, canvas.width, canvas.height);
    next = requestAnimationFrame(draw);
  };
  draw(0);
  stops.push(() => {
    cancelAnimationFrame(next);
    stream.getTracks().forEach((track) => track.stop());
  });
  return { stream, track: stream.getVideoTracks()[0]!, send };
}
const stops: (() => void)[] = [];

const Tile = (props: { stream: MediaStream; height: number }) => (
  <div style={{ width: (props.height * 16) / 9, height: props.height }}>
    <VoiceTile stream={props.stream} label="Mia" />
  </div>
);
const pictures = (screen: { container: HTMLElement }, height: number) =>
  expect
    .poll(() =>
      [...screen.container.querySelectorAll("video")].map((v) => v.videoHeight),
    )
    .toContain(height);

/** The tiles know the picture's size, and the wait for the half has begun. */
const small = () => expect.poll(() => vi.getTimerCount()).toBe(1);
const large = () => expect.poll(() => vi.getTimerCount()).toBe(0);

describe("the size a camera is asked for in (GEL-1035)", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    vi.stubGlobal("devicePixelRatio", 1);
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    for (const stop of stops.splice(0)) stop();
  });
  function follow(track: MediaStreamTrack) {
    const change = vi.fn();
    stops.push(followCameraSize(track, change));
    return change;
  }

  it("is half for a small tile after a while, and full at once when it grows", async () => {
    const { stream, track, send } = camera();
    const change = follow(track);
    const screen = await render(<Tile stream={stream} height={216} />);
    await pictures(screen, 720);
    await small();
    // Each poll moves the clock a little too, so not to the last millisecond.
    vi.advanceTimersByTime(SMALL_AFTER_MS / 2);
    expect(change).not.toHaveBeenCalled();
    vi.advanceTimersByTime(SMALL_AFTER_MS / 2);
    expect(change.mock.calls).toEqual([[true]]);

    // The half arrives, and is enough.
    send(360);
    await pictures(screen, 360);
    vi.advanceTimersByTime(SMALL_AFTER_MS);
    expect(change).toHaveBeenCalledOnce();

    await screen.rerender(<Tile stream={stream} height={400} />);
    await expect.poll(() => change.mock.calls).toEqual([[true], [false]]);
  });

  it("stays full for a tile that was small only for a moment", async () => {
    const { stream, track } = camera();
    const change = follow(track);
    const screen = await render(<Tile stream={stream} height={400} />);
    await pictures(screen, 720);
    await screen.rerender(<Tile stream={stream} height={216} />);
    await small();
    vi.advanceTimersByTime(SMALL_AFTER_MS / 2);
    await screen.rerender(<Tile stream={stream} height={400} />);
    await large();
    vi.advanceTimersByTime(SMALL_AFTER_MS);
    expect(change).not.toHaveBeenCalled();
  });

  it("is full while one of two tiles is large, and for a dense screen", async () => {
    const { stream, track } = camera();
    const change = follow(track);
    const strip = await render(<Tile stream={stream} height={216} />);
    await pictures(strip, 720);
    await small();
    const stage = await render(<Tile stream={stream} height={400} />);
    await pictures(stage, 720);
    await large();
    vi.advanceTimersByTime(SMALL_AFTER_MS);
    expect(change).not.toHaveBeenCalled();

    vi.stubGlobal("devicePixelRatio", 2);
    await stage.unmount();
    await large();
    vi.advanceTimersByTime(SMALL_AFTER_MS);
    expect(change).not.toHaveBeenCalled();
  });

  it("is full again when the sender's half is too small for the tile", async () => {
    const { stream, track, send } = camera();
    const change = follow(track);
    const screen = await render(<Tile stream={stream} height={216} />);
    await pictures(screen, 720);
    await small();
    vi.advanceTimersByTime(SMALL_AFTER_MS);
    send(180);
    await pictures(screen, 180);
    await expect.poll(() => change.mock.calls).toEqual([[true], [false]]);
  });

  it("is full for a flat video that crops the picture, and half without it", async () => {
    const { stream, track } = camera();
    const change = follow(track);
    const screen = await render(<Tile stream={stream} height={216} />);
    await pictures(screen, 720);
    await small();
    const { style } = screen.container.querySelector("video")!;
    Object.assign(style, { width: "800px", height: "216px", maxWidth: "none" });
    await large();
    await screen.unmount();
    await small();
    vi.advanceTimersByTime(SMALL_AFTER_MS);
    expect(change.mock.calls).toEqual([[true]]);
  });

  it("is full in the browser's own window and in an iPhone's full screen", async () => {
    const { stream, track } = camera();
    const change = follow(track);
    const screen = await render(<Tile stream={stream} height={216} />);
    await pictures(screen, 720);
    await small();
    const video = screen.container.querySelector("video")!;
    const inWindow = vi
      .spyOn(document, "pictureInPictureElement", "get")
      .mockReturnValue(video);
    video.dispatchEvent(new Event("enterpictureinpicture"));
    vi.advanceTimersByTime(SMALL_AFTER_MS);
    expect(change).not.toHaveBeenCalled();
    inWindow.mockReturnValue(null);
    video.dispatchEvent(new Event("leavepictureinpicture"));
    vi.advanceTimersByTime(SMALL_AFTER_MS);
    expect(change.mock.calls).toEqual([[true]]);

    const player = Object.assign(video, { webkitDisplayingFullscreen: true });
    video.dispatchEvent(new Event("webkitbeginfullscreen"));
    expect(change.mock.calls).toEqual([[true], [false]]);
    player.webkitDisplayingFullscreen = false;
    video.dispatchEvent(new Event("webkitendfullscreen"));
    vi.advanceTimersByTime(SMALL_AFTER_MS);
    expect(change.mock.calls).toEqual([[true], [false], [true]]);
  });
});
