import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import { ALL_CALL_SOUND_GROUPS } from "./callSoundGroups.ts";
import { CallSoundSettings } from "./CallSoundSettings.tsx";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";

// Outside a router; the link is VoiceSettings.test.tsx's.
vi.mock("@tanstack/react-router", () => ({ Link: () => null }));
const preview = vi.hoisted(() => vi.fn());
vi.mock("./callSounds.ts", async (original) => ({
  ...(await original<typeof import("./callSounds.ts")>()),
  previewCallSound: preview,
}));

const toggle = (name: string) =>
  page.getByRole("switch", { name, exact: true });
const plays = () => page.getByRole("button", { name: /abspielen$/ });
const GROUPS = {
  "Kommen und Gehen": "presence",
  "Eigene Schalter": "controls",
  "Andere schalten stumm": "otherMute",
  Live: "live",
  Zuschauer: "viewers",
  "Push-to-Talk": "ptt",
} as const;

describe("call sounds (GEL-175)", () => {
  beforeEach(async () => {
    await render(<CallSoundSettings />);
  });
  afterEach(() => {
    resetMediaSettingsForTests();
    preview.mockClear();
  });

  it("switches each group on its own, and none while all call sounds are off", async () => {
    for (const [name, group] of Object.entries(GROUPS)) {
      await userEvent.click(toggle(name));
      expect(useMediaSettings.getState().callSoundGroups, name).toEqual({
        ...ALL_CALL_SOUND_GROUPS,
        [group]: false,
      });
      await userEvent.click(toggle(name));
    }
    await userEvent.click(page.getByRole("switch").first());
    expect(useMediaSettings.getState().callSounds).toBe(false);
    for (const name of Object.keys(GROUPS))
      await expect.element(toggle(name)).toBeDisabled();
  });

  it("plays each sound, also while the sounds are off, but not at volume 0", async () => {
    useMediaSettings.getState().patch({
      callSounds: false,
      callSoundGroups: { ...ALL_CALL_SOUND_GROUPS, presence: false },
    });
    await expect.element(toggle("Live")).toBeDisabled();
    for (const button of plays().all()) await userEvent.click(button);
    expect(preview.mock.calls.map(([sound]) => sound)).toEqual([
      "joinSelf",
      "joinOther",
      "leaveSelf",
      "leaveOther",
      "muteSelf",
      "unmuteSelf",
      "deafen",
      "undeafen",
      "cameraOn",
      "cameraOff",
      "muteOther",
      "unmuteOther",
      "liveStart",
      "liveEnd",
      "viewerJoin",
      "viewerLeave",
      "pttOn",
      "pttOff",
    ]);
    useMediaSettings.getState().patch({ callSoundVolume: 0 });
    await expect
      .element(page.getByRole("button", { name: "„Du trittst bei“ abspielen" }))
      .toBeDisabled();
  });
});
