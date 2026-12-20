import { afterEach, beforeEach, expect, it, onTestFinished, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { VoiceControls } from "../components/VoiceControls.tsx";
import { firstPicture } from "./liveSource.ts";
import {
  configureVoice,
  resetVoiceForTests,
  toggleShare,
  useVoice,
} from "./session.ts";

/** Every source the picker gave. */
let picked: MediaStream[] = [];
const sent = vi.fn();

function canvasStream(): MediaStream {
  const canvas = document.createElement("canvas");
  const stream = canvas.captureStream();
  const paint = () => {
    if (stream.getVideoTracks()[0]!.readyState === "ended") return;
    canvas.getContext("2d")!.fillRect(0, 0, 10, 10);
    requestAnimationFrame(paint);
  };
  paint();
  return stream;
}
const live = () => useVoice.getState().localScreen;

beforeEach(() => {
  picked = [];
  sent.mockClear();
  configureVoice({
    userId: () => "me",
    gateway: {
      send: sent,
      onSig: () => () => {},
      onErr: () => () => {},
      onReady: () => () => {},
      onAccount: () => () => {},
    },
    getDisplayMedia: async () => {
      const stream = canvasStream();
      picked.push(stream);
      return stream;
    },
  });
  useVoice.setState({
    status: "joined",
    serverId: "srv",
    channelId: "sofa",
    channelName: "Sofa",
  });
});
afterEach(() => resetVoiceForTests());

it("switches the source of a running Live from its menu", async () => {
  await render(<VoiceControls canLive />);
  toggleShare();
  await expect.poll(live).toBeTruthy();
  sent.mockClear();

  await page.getByRole("button", { name: "Live gehen" }).click();
  await page.getByRole("button", { name: "Quelle wechseln" }).click();

  // The new source's own first picture, drawn by the browser, lets it in.
  await expect
    .poll(() => picked[1] !== undefined && live() === picked[1])
    .toBe(true);
  await expect
    .poll(() => picked[0]!.getVideoTracks()[0]!.readyState)
    .toBe("ended");
  expect(picked[1]!.getVideoTracks()[0]!.readyState).toBe("live");
  expect(useVoice.getState().sharing).toBe(true);
  expect(
    sent.mock.calls.filter(([frame]) => frame.op === "sig" && frame.k === "s"),
  ).toEqual([]);
  await expect
    .element(page.getByRole("button", { name: "Quelle wechseln" }))
    .not.toBeInTheDocument();
});

it("offers no other source where the device cannot share a screen", async () => {
  Object.defineProperty(navigator.mediaDevices, "getDisplayMedia", {
    configurable: true,
    value: undefined,
  });
  onTestFinished(() => {
    Reflect.deleteProperty(navigator.mediaDevices, "getDisplayMedia");
  });
  await render(<VoiceControls canLive />);
  toggleShare();
  await expect.poll(live).toBeTruthy();
  await page.getByRole("button", { name: "Live gehen" }).click();
  await expect
    .element(
      page.getByRole("dialog").getByRole("button", { name: "Live beenden" }),
    )
    .toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Quelle wechseln" }))
    .not.toBeInTheDocument();
});

it("waits for no picture from a source that ended", async () => {
  const stream = new MediaStream([
    document.createElement("canvas").captureStream(0).getVideoTracks()[0]!,
  ]);
  const shown = firstPicture(stream);
  stream.getVideoTracks()[0]!.dispatchEvent(new Event("ended"));
  await expect(shown).rejects.toThrow("no picture");
});
