import { describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import type {
  ComparisonState,
  MicrophoneLevels,
} from "./microphoneComparison.ts";

type Callbacks = {
  state: (state: ComparisonState) => void;
  levels: (levels: MicrophoneLevels) => void;
};

// The test's capture is the page's to give: what it measures comes from here.
const test = vi.hoisted(() => ({
  callbacks: null as Callbacks | null,
  /** The microphone each start captured from. */
  starts: [] as string[],
}));
vi.mock("./microphoneComparison.ts", () => ({
  createMicrophoneComparison: (
    settings: { audioInputId: string },
    callbacks: Callbacks,
  ) => {
    test.callbacks = callbacks;
    return {
      start: () => {
        test.starts.push(settings.audioInputId);
        callbacks.state({
          phase: "active",
          message: "Lokale Rauschunterdrückung aktiv",
        });
        return Promise.resolve();
      },
      stop: () => {},
      record: () => {},
      endRecording: () => {},
      clearClips: () => {},
    };
  },
}));

const { MicrophoneTest } = await import("./MicrophoneTest.tsx");
const { useMediaSettings } = await import("./settings.ts");
const { IDLE_VOICE, useVoice } = await import("./voiceStore.ts");

const SILENT =
  "Dein Mikrofon sendet keinen Ton. Prüfe das Gerät oder wähle ein anderes.";
const levels = (silent: boolean): MicrophoneLevels => ({
  before: 0,
  after: 0,
  clipping: false,
  silent,
});

// GEL-169: the microphone test says what the call bar says.
describe("the microphone test", () => {
  it("says that the microphone sends no sound, until it does", async () => {
    await render(<MicrophoneTest onClose={() => {}} />);
    await userEvent.click(page.getByRole("button", { name: "Test starten" }));
    await expect
      .element(page.getByText("Lokale Rauschunterdrückung aktiv"))
      .toBeVisible();
    expect(page.getByText(SILENT).query()).toBeNull();

    test.callbacks!.levels(levels(true));
    await expect.element(page.getByText(SILENT)).toBeVisible();
    // GEL-515: under the input level it explains, between it and the
    // filtered one, with the warning mark; the line under the filters
    // still says which one runs.
    const said = page.getByText(SILENT).element().getBoundingClientRect();
    const input = (
      page
        .getByText("Eingangspegel", { exact: true })
        .element() as HTMLLabelElement
    ).control!.getBoundingClientRect();
    const filtered = page
      .getByText("Nach dem Rauschfilter")
      .element()
      .getBoundingClientRect();
    expect(said.top).toBeGreaterThan(input.bottom);
    expect(said.bottom).toBeLessThan(filtered.top);
    expect(
      page.getByText(SILENT).element().parentElement?.querySelector("svg"),
    ).not.toBeNull();
    await expect
      .element(page.getByText("Lokale Rauschunterdrückung aktiv"))
      .toBeVisible();
    // Said from the place screen readers hear it from.
    expect(
      page.getByText(SILENT).element().closest('[role="status"]'),
    ).not.toBeNull();

    test.callbacks!.levels(levels(false));
    await expect.element(page.getByText(SILENT)).not.toBeInTheDocument();
    await expect
      .element(page.getByText("Lokale Rauschunterdrückung aktiv"))
      .toBeVisible();
  });

  // Design review F26: "wähle ein anderes" can be done where it is said.
  it("chooses another microphone in place, and a running test moves to it", async () => {
    const device = (deviceId: string, label: string) =>
      ({
        deviceId,
        groupId: deviceId,
        kind: "audioinput",
        label,
      }) as MediaDeviceInfo;
    const list = vi
      .spyOn(navigator.mediaDevices, "enumerateDevices")
      .mockResolvedValue([
        device("headset", "Headset"),
        device("webcam", "Webcam"),
      ]);
    useMediaSettings.getState().patch({ audioInputId: "headset" });
    test.starts = [];
    try {
      await render(<MicrophoneTest onClose={() => {}} />);
      const select = page.getByRole("combobox", { name: "Mikrofon" });
      await expect.element(select).toHaveValue("headset");
      await userEvent.click(page.getByRole("button", { name: "Test starten" }));
      test.callbacks!.levels(levels(true));
      await expect.element(page.getByText(SILENT)).toBeVisible();
      await userEvent.selectOptions(select, "Webcam");
      expect(useMediaSettings.getState().audioInputId).toBe("webcam");
      expect(test.starts).toEqual(["headset", "webcam"]);
    } finally {
      list.mockRestore();
      useMediaSettings.getState().patch({ audioInputId: "" });
    }
  });

  // GEL-170: the others heard every word of a test during a call.
  it("mutes the user in the call while it runs, across a change of the filter", async () => {
    useVoice.setState({ status: "joined", serverId: "s", channelId: "c" });
    const seen: boolean[] = [];
    const watch = useVoice.subscribe((next, prev) => {
      if (next.testMuted !== prev.testMuted) seen.push(next.testMuted);
    });
    try {
      const dialog = await render(<MicrophoneTest onClose={() => {}} />);
      await expect
        .element(page.getByText(/bist du im Anruf stummgeschaltet/))
        .toBeVisible();
      expect(seen).toEqual([]);
      await userEvent.click(page.getByRole("button", { name: "Test starten" }));
      await expect.poll(() => seen).toEqual([true]);
      await userEvent.click(page.getByRole("radio", { name: /^Standard/ }));
      await userEvent.click(page.getByRole("button", { name: "Test beenden" }));
      await expect.poll(() => seen).toEqual([true, false]);
      await userEvent.click(page.getByRole("button", { name: "Test starten" }));
      await expect.poll(() => seen).toEqual([true, false, true]);
      await dialog.unmount();
      expect(seen).toEqual([true, false, true, false]);
    } finally {
      watch();
      useVoice.setState({ ...IDLE_VOICE });
      useMediaSettings.getState().patch({ processingMode: "enhanced" });
    }
  });
});
