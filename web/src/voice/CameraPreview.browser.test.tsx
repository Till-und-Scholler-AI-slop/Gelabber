import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { CameraPreviewHost } from "./CameraPreview.tsx";
import { configureVoice, resetVoiceForTests, useVoice } from "./session.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import { MediaSettingsForm } from "./VoiceSettings.tsx";
import { VoiceControls } from "../components/VoiceControls.tsx";
import { silentGateway } from "./gateway.testing.ts";

/** Every capture the page was given, with what it asked for. */
let captures: { stream: MediaStream; asked: MediaTrackConstraints }[] = [];
let refuse: Error | null = null;
vi.mock(
  "@tanstack/react-router",
  () => import("../components/settingsLink.testing.tsx"),
);

const sent = vi.fn();

const picture = () => page.getByLabelText("Vorschau deiner Kamera");
const shown = () => (picture().element() as HTMLVideoElement).srcObject;
const released = (index: number) =>
  captures[index]!.stream.getTracks().every(
    (track) => track.readyState === "ended",
  );

beforeEach(() => {
  captures = [];
  refuse = null;
  sent.mockClear();
  vi.spyOn(navigator.mediaDevices, "enumerateDevices").mockResolvedValue(
    ["front", "desk"].map(
      (deviceId) =>
        ({
          deviceId,
          groupId: deviceId,
          kind: "videoinput",
          label: `Kamera ${deviceId}`,
        }) as MediaDeviceInfo,
    ),
  );
  configureVoice({
    userId: () => "me",
    gateway: silentGateway(sent),
    getUserMedia: async ({ video }) => {
      if (refuse) throw refuse;
      const canvas = document.createElement("canvas");
      canvas.getContext("2d")!.fillRect(0, 0, 10, 10);
      const stream = canvas.captureStream();
      captures.push({ stream, asked: video as MediaTrackConstraints });
      return stream;
    },
  });
});
afterEach(() => {
  resetVoiceForTests();
  resetMediaSettingsForTests();
  vi.restoreAllMocks();
});

// GEL-170: nobody had seen their own camera before everyone else did.
describe("the camera test in the settings", () => {
  const test = () => page.getByRole("button", { name: "Kamera testen" });

  it("follows the chosen device and quality, and releases the camera once closed", async () => {
    await render(<MediaSettingsForm />);
    // Nothing films before it is asked for (GEL-919).
    await expect.element(test()).toBeVisible();
    expect(captures).toHaveLength(0);
    await userEvent.click(test());
    await expect.element(picture()).toBeVisible();
    expect(shown()).toBe(captures[0]!.stream);

    useMediaSettings.getState().patch({ videoInputId: "desk" });
    await expect.poll(() => captures.length).toBe(2);
    expect(captures[1]!.asked.deviceId).toEqual({ ideal: "desk" });
    expect(released(0)).toBe(true);
    await expect.poll(shown).toBe(captures[1]!.stream);

    useMediaSettings.getState().patch({ cameraProfile: "economy" });
    await expect.poll(() => captures.length).toBe(3);
    expect(captures[2]!.asked.height).not.toEqual(captures[1]!.asked.height);
    await expect.poll(shown).toBe(captures[2]!.stream);

    await userEvent.keyboard("{Escape}");
    await expect.element(picture()).not.toBeInTheDocument();
    expect([0, 1, 2].map(released)).toEqual([true, true, true]);
    expect(sent).not.toHaveBeenCalled();
  });

  it("shows the camera that is on in the call instead of opening it twice", async () => {
    const onAir = document.createElement("canvas").captureStream();
    useVoice.setState({ localCamera: onAir });
    const form = await render(<MediaSettingsForm />);
    await userEvent.click(test());
    await expect.poll(shown).toBe(onAir);
    expect(captures).toHaveLength(0);
    await form.unmount();
    expect(onAir.getTracks()[0]!.readyState).toBe("live");
  });
});

describe("the question before the camera goes on air", () => {
  const dialog = () => page.getByRole("dialog", { name: "Kamera einschalten" });
  const answer = (name: string) =>
    dialog().getByRole("button", { name, exact: true });
  const ask = async () => {
    useVoice.setState({ status: "joined", serverId: "s", channelId: "c" });
    await render(
      <>
        <VoiceControls />
        <CameraPreviewHost />
      </>,
    );
    await userEvent.click(page.getByRole("button", { name: "Kamera" }));
    await expect.element(dialog()).toBeVisible();
  };

  it("sends nothing before it is confirmed; Abbrechen releases the camera", async () => {
    await ask();
    await expect.element(picture()).toBeVisible();
    await userEvent.click(dialog().getByText("Nicht mehr fragen"));
    await userEvent.click(answer("Abbrechen"));
    await expect.element(dialog()).not.toBeInTheDocument();
    expect(released(0)).toBe(true);
    expect(useVoice.getState().camera).toBe(false);
    expect(sent).not.toHaveBeenCalled();
    // Called off, the checkbox does not count either.
    expect(useMediaSettings.getState().cameraPreview).toBe(true);
  });

  it("puts the picture it shows on air, and asks no more once told so", async () => {
    await ask();
    await userEvent.click(dialog().getByText("Nicht mehr fragen"));
    await userEvent.click(answer("Kamera einschalten"));
    await expect.element(dialog()).not.toBeInTheDocument();
    await expect
      .poll(() => useVoice.getState().localCamera)
      .toBe(captures[0]!.stream);
    expect(released(0)).toBe(false);
    expect(captures).toHaveLength(1);
    expect(useMediaSettings.getState().cameraPreview).toBe(false);
  });

  it("says why there is no picture and tries again", async () => {
    refuse = new DOMException("busy", "NotReadableError");
    await ask();
    await expect
      .element(dialog().getByRole("alert"))
      .toHaveTextContent("Die Kamera ist nicht verfügbar.");
    await expect.element(answer("Kamera einschalten")).not.toBeInTheDocument();
    refuse = null;
    await userEvent.click(answer("Erneut versuchen"));
    await expect.element(picture()).toBeVisible();
    await expect.element(answer("Kamera einschalten")).toBeEnabled();
  });
});
