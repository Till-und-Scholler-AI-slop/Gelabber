import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cdp, page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import "../theme/startup.ts";
import "./viewer.css";
import {
  liveVolumeOf,
  resetLiveVolumesForTests,
  useLiveVolumes,
} from "./liveVolume.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import { reportLivePreviews } from "./livePreviewSupport.ts";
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

describe("the sound of one watched Live (GEL-215)", () => {
  afterEach(() => {
    resetLiveVolumesForTests();
    resetMediaSettingsForTests();
  });
  const tile = (owner: string) => (
    <VoiceTile
      stream={null}
      label={owner}
      screen
      sourceWatch={{ watching: true, toggle: () => undefined, owner }}
    />
  );
  const of = (owner: string, name: string) =>
    page
      .getByRole("figure", { name: owner })
      .getByRole("button", { name, exact: true });

  it("goes off and on with the speaker on its picture, the others play on", async () => {
    await render(
      <>
        {tile("mia")}
        {tile("ben")}
      </>,
    );
    await of("mia", "Ton aus").click();
    await expect
      .element(of("mia", "Ton aus"))
      .toHaveAttribute("aria-pressed", "true");
    await expect
      .element(of("ben", "Ton aus"))
      .toHaveAttribute("aria-pressed", "false");
    expect(liveVolumeOf("mia").muted).toBe(true);
    expect(liveVolumeOf("ben").muted).toBe(false);
    expect(useMediaSettings.getState().sourceAudioMuted).toBe(false);
    await of("mia", "Ton aus").click();
    expect(liveVolumeOf("mia").muted).toBe(false);
  });

  it("shows Live-Ton's mute on every picture and ends it from there", async () => {
    useMediaSettings.getState().patch({ sourceAudioMuted: true });
    useLiveVolumes.getState().setMuted("mia", true);
    await render(tile("mia"));
    const speaker = of("mia", "Ton aus");
    await expect.element(speaker).toHaveAttribute("aria-pressed", "true");
    await expect
      .element(speaker)
      .toHaveAttribute("title", "Live-Ton für alle Lives wieder einschalten");
    await speaker.click();
    await expect.element(speaker).toHaveAttribute("aria-pressed", "false");
    expect(useMediaSettings.getState().sourceAudioMuted).toBe(false);
  });

  it("has its volume and mute first in the picture's menu", async () => {
    await render(tile("mia"));
    await of("mia", "Ton und Bild").click();
    const menu = page.getByRole("dialog", { name: "Ton und Bild: mia" });
    const volume = menu.getByRole("slider", { name: "Lautstärke" });
    await expect.element(volume).toHaveValue("100");
    volume.element().focus();
    await userEvent.keyboard("{End}");
    expect(liveVolumeOf("mia").volume).toBe(2);
    await menu.getByRole("switch", { name: "Ton aus" }).click();
    await expect.element(volume).toBeDisabled();
    expect(liveVolumeOf("mia")).toEqual({ volume: 2, muted: true });

    const quality = menu.getByRole("menu", { name: "Bildqualität" });
    await expect
      .element(quality.getByRole("menuitemradio", { name: /^Wie gesendet/ }))
      .toBeChecked();
  });
});

// GEL-218: small text in someone's Live, read by zooming into it.
describe("zooming into a watched Live", () => {
  afterEach(async () => {
    if (document.fullscreenElement) await document.exitFullscreen();
    stopDrawing();
  });

  type Props = Partial<Parameters<typeof VoiceTile>[0]>;
  let stream: MediaStream;
  const watch = (watching: boolean) => ({ watching, toggle: () => {} });
  const tile = (props: Props = {}) => (
    <div style={{ width: 640, height: 360 }}>
      {/* Tailwind's `size-full`, which no test page has. */}
      <style>{"video { width: 100%; height: 100% }"}</style>
      <VoiceTile
        stream={stream}
        label="Mia"
        screen
        spotlight
        sourceWatch={watch(true)}
        {...props}
      />
    </div>
  );
  const show = async (props: Props = {}) => {
    stream = pictureStream();
    const screen = await render(tile(props));
    await expect.poll(() => video().videoWidth).toBe(64);
    return (next: Props) => screen.rerender(tile(next));
  };
  const video = () => document.querySelector("video")!;
  const figure = () => document.querySelector("figure")!;
  /** How much larger than its tile the picture is drawn. */
  const scale = () =>
    video().getBoundingClientRect().width /
    figure().getBoundingClientRect().width;
  const label = () =>
    document.querySelector('.voice-video-zoom [role="status"]')?.textContent;

  // Real input, at a place on the tile from 0 to 1.
  const send = cdp().send as (
    method: string,
    params: Record<string, unknown>,
  ) => Promise<unknown>;
  const at = (x: number, y: number) => {
    const frame = window.frameElement!.getBoundingClientRect();
    const zoom = frame.width / window.innerWidth;
    const box = figure().getBoundingClientRect();
    return {
      x: frame.left + (box.left + box.width * x) * zoom,
      y: frame.top + (box.top + box.height * y) * zoom,
    };
  };
  const CTRL = 2;
  const wheel = (deltaY: number, x: number, y: number, modifiers = CTRL) =>
    send("Input.dispatchMouseEvent", {
      type: "mouseWheel",
      deltaX: 0,
      deltaY,
      modifiers,
      ...at(x, y),
    });
  const mouse = (type: string, x: number, y: number, clickCount = 1) =>
    send("Input.dispatchMouseEvent", {
      type,
      button: "left",
      buttons: type === "mouseReleased" ? 0 : 1,
      clickCount,
      ...at(x, y),
    });
  const drag = async (from: [number, number], to: [number, number]) => {
    await mouse("mousePressed", ...from);
    await mouse("mouseMoved", (from[0] + to[0]) / 2, (from[1] + to[1]) / 2);
    await mouse("mouseMoved", ...to);
    await mouse("mouseReleased", ...to);
  };
  const touch = (type: string, ...points: [number, number][]) =>
    send("Input.dispatchTouchEvent", {
      type,
      touchPoints: points.map(([x, y], id) => ({ id, ...at(x, y) })),
    });

  it("Ctrl and the wheel zoom at the pointer, the wheel alone does not", async () => {
    await show();
    const seen: boolean[] = [];
    const onWheel = (event: WheelEvent) => seen.push(event.defaultPrevented);
    window.addEventListener("wheel", onWheel);
    try {
      await wheel(-100, 0.75, 0.5, 0);
      await expect.poll(() => seen).toEqual([false]);
      expect(scale()).toBe(1);
      expect(label()).toBeUndefined();

      for (let step = 0; step < 4; step++) await wheel(-100, 0.75, 0.5);
      await expect.poll(label).toBe("200 %");
      // The browser's own zoom stays out of it.
      expect(seen.slice(1)).toEqual([true, true, true, true]);
    } finally {
      window.removeEventListener("wheel", onWheel);
    }
    expect(scale()).toBeCloseTo(2);
    // Three quarters along the picture is still under the pointer.
    const [picture, box] = [video(), figure()].map((each) =>
      each.getBoundingClientRect(),
    );
    expect((box!.left + box!.width * 0.75 - picture!.left) / picture!.width)
      // Within a pixel of the pointer's place.
      .toBeCloseTo(0.75, 2);
  });

  it("a drag moves it up to the edges and is no click", async () => {
    const select = vi.fn();
    await show({ onSelect: select });
    await wheel(-100, 0.5, 0.5);
    await expect.poll(label).toBe("125 %");
    await drag([0.2, 0.5], [0.9, 0.6]);
    const left = () =>
      video().getBoundingClientRect().left -
      figure().getBoundingClientRect().left;
    // The picture's left edge is at the tile's, not inside it.
    await expect.poll(left).toBeCloseTo(0);
    expect(select).not.toHaveBeenCalled();

    await mouse("mousePressed", 0.5, 0.5);
    await mouse("mouseReleased", 0.5, 0.5);
    await expect.poll(() => select.mock.calls.length).toBe(1);
  });

  it("the focused picture has the keys", async () => {
    await show();
    await userEvent.tab();
    expect(document.activeElement).toBe(figure());
    expect(getComputedStyle(figure()).outlineStyle).toBe("solid");
    await userEvent.keyboard("++");
    await expect.poll(label).toBe("150 %");
    const before = video().getBoundingClientRect().left;
    await userEvent.keyboard("{ArrowRight}");
    await expect
      .poll(() => video().getBoundingClientRect().left)
      .toBeLessThan(before);
    await userEvent.keyboard("-");
    await expect.poll(label).toBe("125 %");
    await userEvent.keyboard("0");
    await expect.poll(scale).toBe(1);
    expect(label()).toBeUndefined();

    // On a button of the tile they are the button's.
    await userEvent.tab();
    expect(figure().contains(document.activeElement)).toBe(true);
    await userEvent.keyboard("+");
    expect(scale()).toBe(1);
  });

  it('"Ganze Ansicht" resets it and leaves the picture the keys', async () => {
    await show();
    await wheel(-100, 0.2, 0.2);
    await page.getByRole("button", { name: "Ganze Ansicht" }).click();
    await expect.poll(scale).toBe(1);
    expect(document.activeElement).toBe(figure());
  });

  it("two fingers zoom and move, one scrolls the page", async () => {
    await show();
    await touch("touchStart", [0.4, 0.5], [0.6, 0.5]);
    await touch("touchMove", [0.3, 0.5], [0.7, 0.5]);
    await expect.poll(scale).toBeCloseTo(2, 1);
    const before = video().getBoundingClientRect().left;
    await touch("touchMove", [0.4, 0.5], [0.8, 0.5]);
    await expect
      .poll(() => video().getBoundingClientRect().left)
      .toBeGreaterThan(before);
    await touch("touchEnd");
    const after = video().getBoundingClientRect().left;

    await touch("touchStart", [0.5, 0.5]);
    await touch("touchMove", [0.2, 0.5]);
    await touch("touchEnd");
    expect(video().getBoundingClientRect().left).toBe(after);
    expect(scale()).toBeCloseTo(2, 1);
  });

  it("full screen by a double click keeps the zoom, and leaving it", async () => {
    await show();
    await wheel(-100, 0.5, 0.5);
    await expect.poll(label).toBe("125 %");
    const double = async () => {
      for (const count of [1, 2]) {
        await mouse("mousePressed", 0.5, 0.5, count);
        await mouse("mouseReleased", 0.5, 0.5, count);
      }
    };
    await double();
    await expect.poll(() => document.fullscreenElement).toBe(figure());
    expect(label()).toBe("125 %");
    await document.exitFullscreen();
    await expect.poll(() => document.fullscreenElement).toBeNull();
    expect(label()).toBe("125 %");
  });

  it("resets when another picture comes to the front, or it is watched no more", async () => {
    const rerender = await show();
    for (const away of [{ spotlight: false }, { sourceWatch: watch(false) }]) {
      await wheel(-100, 0.5, 0.5);
      await expect.poll(label).toBe("125 %");
      await rerender(away);
      expect(label()).toBeUndefined();
      expect(scale()).toBe(1);
      await rerender({});
      expect(scale()).toBe(1);
    }
  });

  it("is not for a camera, the own Live or a small tile", async () => {
    const rerender = await show();
    for (const props of [
      { screen: false },
      { own: true, sourceWatch: undefined },
      { spotlight: false },
    ]) {
      await rerender(props);
      const prevented = new Promise<boolean>((resolve) =>
        window.addEventListener(
          "wheel",
          (event) => {
            resolve(event.defaultPrevented);
            // Not this page's zoom either, here.
            event.preventDefault();
          },
          { once: true, passive: false },
        ),
      );
      await wheel(-100, 0.5, 0.5);
      expect(await prevented).toBe(false);
      expect(scale()).toBe(1);
    }
  });
});

describe("the own Live with a preview image (GEL-222)", () => {
  afterEach(() => {
    reportLivePreviews(undefined);
    resetMediaSettingsForTests();
    stopDrawing();
  });

  it("says that members see it, while they can", async () => {
    const notice = () => page.getByText("Vorschau sichtbar für Mitglieder");
    const stream = pictureStream();
    useMediaSettings.getState().patch({ livePreview: true });
    const screen = await render(
      <VoiceTile stream={stream} label="Mia" own screen />,
    );
    expect(notice().query()).toBeNull();
    reportLivePreviews(true);
    await expect.element(notice()).toBeVisible();
    useMediaSettings.getState().patch({ livePreview: false });
    await expect.element(notice()).not.toBeInTheDocument();
    useMediaSettings.getState().patch({ livePreview: true });
    await screen.rerender(<VoiceTile stream={stream} label="Mia" screen />);
    expect(notice().query()).toBeNull();
  });
});
