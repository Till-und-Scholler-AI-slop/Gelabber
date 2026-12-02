import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "vitest-browser-react";

import { VoiceTile } from "./VoiceTile.tsx";

class Sentinel extends EventTarget {
  release = vi.fn(async () => {
    this.dispatchEvent(new Event("release"));
  });
}

const sentinels: Sentinel[] = [];
const request = vi.fn(async (type: string) => {
  void type;
  const sentinel = new Sentinel();
  sentinels.push(sentinel);
  return sentinel;
});

let stopDrawing = () => {};

/** A stream as a camera or a Live sends one. Its track is there at once;
 * its moving picture comes when `start` runs, as frames reach a tile some
 * time after its stream. */
function canvasStream(): { stream: MediaStream; start: () => void } {
  const canvas = document.createElement("canvas");
  canvas.width = 64;
  canvas.height = 36;
  const context = canvas.getContext("2d")!;
  // 0: a frame is sent only when asked for.
  const stream = canvas.captureStream(0);
  const [track] = stream.getVideoTracks() as CanvasCaptureMediaStreamTrack[];
  let frame = 0;
  let next = 0;
  const draw = () => {
    frame += 1;
    context.fillStyle = frame % 2 ? "#246" : "#642";
    context.fillRect(0, 0, canvas.width, canvas.height);
    track?.requestFrame();
    next = requestAnimationFrame(draw);
  };
  stopDrawing = () => {
    cancelAnimationFrame(next);
    stream.getTracks().forEach((each) => each.stop());
  };
  return { stream, start: draw };
}

/** A stream whose picture plays already. */
function pictureStream(): MediaStream {
  const source = canvasStream();
  source.start();
  return source.stream;
}

// GEL-152: a mouse-driven browser let the screen go dark during a Live.
describe("screen wake lock of a video tile", () => {
  beforeEach(() => {
    // The page's own lock, whatever this Chromium grants a headless page.
    Object.defineProperty(navigator, "wakeLock", {
      configurable: true,
      value: { request },
    });
  });
  afterEach(() => {
    stopDrawing();
    delete (navigator as { wakeLock?: unknown }).wakeLock;
    request.mockClear();
    sentinels.length = 0;
  });

  it("keeps the screen on while a received picture plays, until it ends", async () => {
    const screen = await render(
      <VoiceTile stream={pictureStream()} label="Mia" />,
    );
    await expect.poll(() => request.mock.calls).toEqual([["screen"]]);
    expect(sentinels[0]?.release).not.toHaveBeenCalled();

    // The camera went off: the tile has no stream any more.
    await screen.rerender(<VoiceTile stream={null} label="Mia" />);
    await expect.poll(() => sentinels[0]?.release.mock.calls.length).toBe(1);
    expect(request).toHaveBeenCalledOnce();
  });

  it("holds nothing while the stream waits for its first frame", async () => {
    const source = canvasStream();
    const screen = await render(
      <VoiceTile stream={source.stream} label="Mia" />,
    );
    const video = screen.container.querySelector("video")!;
    // The tile has its stream and nothing to show yet.
    await expect.poll(() => video.srcObject).toBe(source.stream);
    expect(request).not.toHaveBeenCalled();

    source.start();
    await expect.poll(() => request.mock.calls).toEqual([["screen"]]);
  });

  it("lets go while the picture stands, as when the browser will not start it", async () => {
    const screen = await render(
      <VoiceTile stream={pictureStream()} label="Mia" />,
    );
    const video = screen.container.querySelector("video")!;
    await expect.poll(() => request.mock.calls.length).toBe(1);

    // Stopped with a frame on show, as a blocked autoplay leaves it.
    video.pause();
    await expect.poll(() => sentinels[0]?.release.mock.calls.length).toBe(1);
    expect(request).toHaveBeenCalledOnce();

    await video.play();
    await expect.poll(() => request.mock.calls.length).toBe(2);
    expect(sentinels[1]?.release).not.toHaveBeenCalled();
  });

  it("does not hold it for the own preview", async () => {
    const stream = pictureStream();
    const screen = await render(<VoiceTile stream={stream} label="Mia" />);
    // The picture plays: as someone else's it holds the lock.
    await expect.poll(() => request.mock.calls.length).toBe(1);

    // The same playing picture as the own camera's lets go of it.
    await screen.rerender(<VoiceTile stream={stream} label="Mia" own mirror />);
    await expect.poll(() => sentinels[0]?.release.mock.calls.length).toBe(1);
    expect(request).toHaveBeenCalledOnce();
  });
});
