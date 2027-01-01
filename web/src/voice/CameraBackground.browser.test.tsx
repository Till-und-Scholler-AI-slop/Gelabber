import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { Toasts } from "../components/Toasts.tsx";
import { clearToasts } from "../components/toasts.ts";
import {
  SEGMENTATION_HASH,
  replaceBackground,
  releaseBackground,
  setBackgroundWorkerForTests,
  useBackgroundProblem,
  type BackgroundWorker,
} from "./background.ts";
import type { FromWorker, ToWorker } from "./backgroundMessages.ts";
import { CameraPreviewHost } from "./CameraPreview.tsx";
import {
  configureVoice,
  resetVoiceForTests,
  toggleCamera,
  turnCameraOn,
  useVoice,
} from "./session.ts";
import { voice } from "./sessionState.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import { MediaSettingsForm } from "./VoiceSettings.tsx";
import { silentGateway } from "./gateway.testing.ts";

vi.mock(
  "@tanstack/react-router",
  () => import("../components/settingsLink.testing.tsx"),
);

const SLOW = "Dieses Gerät ist zu langsam für den Hintergrund der Kamera.";
const ROOM = [200, 60, 20] as const;

/** A worker that does what the test says. */
class FakeWorker implements BackgroundWorker {
  onmessage: Worker["onmessage"] = null;
  onerror: Worker["onerror"] = null;
  terminated = false;
  heard: ToWorker[] = [];
  postMessage = (message: ToWorker) => void this.heard.push(message);
  terminate = () => void (this.terminated = true);
  says(data: FromWorker): void {
    this.onmessage?.call(
      this as unknown as Worker,
      new MessageEvent("message", { data }),
    );
  }
}

let workers: FakeWorker[] = [];
let cameras: MediaStream[] = [];
const sent = vi.fn();

/** A camera in an empty, orange room. */
function openCamera(): MediaStream {
  const canvas = document.createElement("canvas");
  canvas.width = 320;
  canvas.height = 180;
  const context = canvas.getContext("2d")!;
  const stream = canvas.captureStream();
  const track = stream.getVideoTracks()[0]!;
  const paint = () => {
    if (track.readyState === "ended") return;
    context.fillStyle = `rgb(${ROOM.join()})`;
    context.fillRect(0, 0, 320, 180);
    requestAnimationFrame(paint);
  };
  paint();
  cameras.push(stream);
  return stream;
}

const ended = (stream: MediaStream) =>
  stream.getTracks().every((track) => track.readyState === "ended");
const onAir = () => useVoice.getState().localCamera;
const choose = (cameraBackground: "off" | "blur" | "sea") =>
  useMediaSettings.getState().patch({ cameraBackground });
/** The worker the latest start brought up. */
const worker = async (count: number) => {
  await expect.poll(() => workers.length).toBe(count);
  return workers[count - 1]!;
};

beforeEach(() => {
  workers = [];
  cameras = [];
  sent.mockClear();
  setBackgroundWorkerForTests(() => {
    const worker = new FakeWorker();
    workers.push(worker);
    return worker;
  });
  configureVoice({
    userId: () => "me",
    gateway: silentGateway(sent),
    getUserMedia: async () => openCamera(),
  });
  useVoice.setState({ status: "joined", serverId: "s", channelId: "c" });
});
afterEach(() => {
  resetVoiceForTests();
  resetMediaSettingsForTests();
  setBackgroundWorkerForTests();
  clearToasts();
  cameras.forEach((stream) => stream.getTracks().forEach((t) => t.stop()));
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("the camera with a background effect on air", () => {
  it("shows and sends nothing before the effect runs, and never the camera's own picture", async () => {
    choose("blur");
    turnCameraOn();
    const effect = await worker(1);
    expect(effect.heard[0]).toMatchObject({ type: "start", effect: "blur" });
    expect(onAir()).toBeNull();
    expect(sent).not.toHaveBeenCalled();
    effect.says({ type: "running" });
    await expect.poll(onAir).not.toBeNull();
    expect(onAir()).not.toBe(cameras[0]);
    toggleCamera();
    expect(onAir()).toBeNull();
    expect(effect.terminated).toBe(true);
    expect(ended(cameras[0]!)).toBe(true);
  });

  it("blames the camera, not the effect, when it was unplugged while the effect loaded", async () => {
    await render(<Toasts />);
    configureVoice({
      getUserMedia: async () => {
        const camera = openCamera();
        camera.getTracks().forEach((track) => track.stop());
        return camera;
      },
    });
    choose("blur");
    turnCameraOn();
    await expect
      .element(page.getByText("Die Kamera ist nicht verfügbar."))
      .toBeVisible();
    expect(useBackgroundProblem.getState().effect).toBeNull();
    expect(workers).toEqual([]);
  });

  it("turns the camera off when a picture takes over 40 ms, says so and offers it without the effect", async () => {
    await render(<Toasts />);
    choose("blur");
    turnCameraOn();
    const effect = await worker(1);
    effect.says({ type: "running" });
    await expect.poll(onAir).not.toBeNull();
    effect.says({ type: "pace", ms: 40 });
    expect(onAir()).not.toBeNull();
    effect.says({ type: "pace", ms: 40.1 });
    expect(onAir()).toBeNull();
    expect(useVoice.getState().camera).toBe(false);
    expect(effect.terminated).toBe(true);
    expect(ended(cameras[0]!)).toBe(true);
    await expect
      .element(page.getByText(`Deine Kamera ist aus. ${SLOW}`))
      .toBeVisible();

    await userEvent.click(
      page.getByRole("button", { name: "Ohne Effekt einschalten" }),
    );
    await expect.poll(onAir).toBe(cameras[1]);
    expect(useMediaSettings.getState().cameraBackground).toBe("off");
    expect(workers).toHaveLength(1);
  });

  it("leaves the camera off when the effect does not start", async () => {
    await render(<Toasts />);
    choose("sea");
    turnCameraOn();
    (await worker(1)).says({ type: "failed", detail: "no WebGL 2" });
    await expect
      .element(page.getByText(/^Deine Kamera ist aus\./))
      .toBeVisible();
    expect(useVoice.getState().camera).toBe(false);
    expect(ended(cameras[0]!)).toBe(true);
    expect(sent).not.toHaveBeenCalled();
  });

  it.each(["with", "without"])(
    "hides the room at once when the effect is chosen on air, %s a connection",
    async (connection) => {
      turnCameraOn();
      await expect.poll(onAir).toBe(cameras[0]);
      const published: MediaStreamTrack[] = [];
      if (connection === "with")
        voice.seat.connection = {
          publish: async ({ track }: { track: MediaStreamTrack }) => {
            published.push(track);
            return { track };
          },
          senders: () => [],
          sender: () => undefined,
          closeSource: async () => {},
          close: () => {},
        } as unknown as NonNullable<typeof voice.seat.connection>;
      const room = cameras[0]!.getVideoTracks()[0]!;
      expect(room.enabled).toBe(true);
      choose("blur");
      expect(room.enabled).toBe(false);
      const effect = await worker(1);
      expect(room.enabled).toBe(false);
      effect.says({ type: "running" });
      await expect.poll(onAir).not.toBe(cameras[0]);
      await expect.poll(() => room.readyState).toBe("ended");
      expect(onAir()!.getVideoTracks()[0]!.enabled).toBe(true);
      expect(onAir()).not.toBe(cameras[1]);
      expect(published.length > 0).toBe(connection === "with");
      for (const track of published)
        expect(cameras.flatMap((c) => c.getTracks())).not.toContain(track);

      // And stays off where the new effect does not run.
      choose("sea");
      (await worker(2)).says({ type: "failed", detail: "" });
      await expect.poll(onAir).toBeNull();
      expect(useVoice.getState().camera).toBe(false);
      voice.seat.connection = null;
    },
  );
});

describe("the module", () => {
  it("comes from this instance, with its hash in the address", async () => {
    const asked = vi.spyOn(globalThis, "fetch");
    choose("blur");
    turnCameraOn();
    await worker(1);
    expect(asked.mock.calls.map(([url]) => url)).toEqual([
      `/video/segmentation.wasm?sha256=${SEGMENTATION_HASH}`,
    ]);
  });

  it("is refused when it is another file, and the camera stays off", async () => {
    vi.spyOn(globalThis, "fetch").mockImplementation(
      async () => new Response(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0])),
    );
    await render(<Toasts />);
    choose("blur");
    turnCameraOn();
    await expect
      .element(page.getByText(/^Deine Kamera ist aus\./))
      .toBeVisible();
    expect(workers).toHaveLength(0);
    expect(useVoice.getState().camera).toBe(false);
  });

  it("is not asked for while no effect is chosen", async () => {
    const asked = vi.spyOn(globalThis, "fetch");
    turnCameraOn();
    await expect.poll(onAir).toBe(cameras[0]);
    expect(asked).not.toHaveBeenCalled();
  });
});

describe("the setting", () => {
  const setting = () => page.getByRole("combobox", { name: "Hintergrund" });
  const picture = () =>
    page.getByLabelText("Vorschau deiner Kamera").element() as HTMLVideoElement;

  beforeEach(() => {
    vi.spyOn(navigator.mediaDevices, "enumerateDevices").mockResolvedValue([
      {
        deviceId: "desk",
        groupId: "desk",
        kind: "videoinput",
        label: "Kamera",
      } as MediaDeviceInfo,
    ]);
  });

  it("is off at first, shows the effect in the preview and says when the device is too slow", async () => {
    await render(<MediaSettingsForm />);
    await expect.element(setting()).toHaveValue("off");
    await userEvent.click(page.getByRole("button", { name: "Kamera testen" }));
    await expect.poll(() => cameras.length).toBe(1);
    choose("blur");
    const effect = await worker(1);
    expect(ended(cameras[0]!)).toBe(true);
    effect.says({ type: "running" });
    await expect.poll(() => picture().srcObject).not.toBeNull();
    expect(cameras).not.toContain(picture().srcObject);
    effect.says({ type: "pace", ms: 55 });
    await expect.element(page.getByRole("alert")).toHaveTextContent(SLOW);
    expect(ended(cameras[1]!)).toBe(true);
  });

  it("can be turned off in the question before the camera goes on air", async () => {
    choose("blur");
    useVoice.setState({ cameraPreview: true });
    await render(<CameraPreviewHost />);
    (await worker(1)).says({ type: "failed", detail: "" });
    await userEvent.click(
      page.getByRole("button", { name: "Hintergrund ausschalten" }),
    );
    await expect.poll(() => cameras.length).toBe(2);
    await expect.poll(() => picture().srcObject).toBe(cameras[1]);
  });

  it("is hidden in a browser that cannot run an effect, unless one is chosen", async () => {
    setBackgroundWorkerForTests();
    vi.stubGlobal("OffscreenCanvas", undefined);
    await render(<MediaSettingsForm />);
    await expect
      .element(page.getByRole("combobox", { name: "Kamera", exact: true }))
      .toBeVisible();
    await expect.element(setting()).not.toBeInTheDocument();
    choose("sea");
    await expect.element(setting()).toBeVisible();
  });
});

/** The colour in the middle of what `stream` shows. */
async function colourOf(stream: MediaStream): Promise<number[]> {
  const video = document.createElement("video");
  video.muted = true;
  video.srcObject = stream;
  await video.play();
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 1;
  const context = canvas.getContext("2d")!;
  context.drawImage(video, 0, 0, 1, 1);
  return [...context.getImageData(0, 0, 1, 1).data.slice(0, 3)];
}

describe("the real worker", () => {
  it.each([
    ["Chromium's track streams", true],
    ["the canvas of Safari and Firefox", false],
  ])("replaces the room nobody is in, through %s", async (_, streams) => {
    setBackgroundWorkerForTests();
    if (!streams) vi.stubGlobal("MediaStreamTrackGenerator", undefined);
    const finished = await replaceBackground(openCamera(), "sea");
    const [red, , blue] = await colourOf(finished);
    expect(blue!).toBeGreaterThan(red!);
    const { width, height } = finished.getVideoTracks()[0]!.getSettings();
    expect([width, height]).toEqual([320, 180]);
    releaseBackground(finished);
    expect(ended(finished)).toBe(true);
    expect(ended(cameras[0]!)).toBe(true);
  });
});
