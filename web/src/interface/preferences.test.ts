import { describe, expect, it, vi } from "vitest";

import {
  drawnScale,
  messageScaleFactor,
  parsePreferences,
  scaleFactor,
  UI_SCALES,
  useInterfacePreferences,
} from "./preferences.ts";

describe("interface preferences", () => {
  it("stores every choice, also those made before the last one", () => {
    const setItem = vi.fn<(key: string, value: string) => void>();
    vi.stubGlobal("localStorage", { setItem });
    const { patch } = useInterfacePreferences.getState();
    const chosen = {
      appIcon: "dark",
      defaultReaction: "🎉",
      density: "compact",
      dmPreview: false,
      emoticons: true,
      hdrLimit: true,
      messageDisplay: "compact",
      messageScale: "125",
      motion: "reduce",
      participantNames: true,
      saturation: "50",
      spoilers: "always",
      uiScale: "200",
      uploadSaver: true,
    } as const;
    for (const [key, value] of Object.entries(chosen)) patch({ [key]: value });
    expect(useInterfacePreferences.getState()).toMatchObject(chosen);
    expect(JSON.parse(setItem.mock.lastCall![1])).toEqual(chosen);
    vi.unstubAllGlobals();
    patch(parsePreferences(null));
  });

  it("keeps the compact text size unless another one was chosen", () => {
    expect(parsePreferences(null).uiScale).toBe("compact");
    expect(parsePreferences({ emoticons: false }).uiScale).toBe("compact");
    expect(parsePreferences({ uiScale: "huge" }).uiScale).toBe("compact");
    expect(parsePreferences({ uiScale: 200 }).uiScale).toBe("compact");
    expect(parsePreferences({ uiScale: "large" }).uiScale).toBe("large");
    expect(parsePreferences({ uiScale: "75" }).uiScale).toBe("75");
    expect(parsePreferences({ uiScale: "200" }).uiScale).toBe("200");
  });

  it("keeps the size a text size saved by an older version had (GEL-259)", () => {
    const factor = (saved: string) =>
      scaleFactor(parsePreferences({ uiScale: saved }).uiScale);
    expect(factor("compact")).toBe(1);
    expect(factor("standard")).toBe(1.125);
    expect(factor("large")).toBe(1.25);
  });

  it("double taps with 👍 until another emoji is chosen (GEL-100)", () => {
    expect(parsePreferences(null).defaultReaction).toBe("👍");
    expect(parsePreferences({ defaultReaction: 1 }).defaultReaction).toBe("👍");
    expect(parsePreferences({ defaultReaction: "🎉" }).defaultReaction).toBe(
      "🎉",
    );
  });

  it("converts emoticons only once switched on (GEL-344)", () => {
    expect(parsePreferences(null).emoticons).toBe(false);
    expect(parsePreferences({ emoticons: false }).emoticons).toBe(false);
    expect(parsePreferences({ emoticons: true }).emoticons).toBe(true);
  });

  it("sends pictures as they are until saving data is switched on (GEL-345)", () => {
    expect(parsePreferences(null).uploadSaver).toBe(false);
    expect(parsePreferences({ emoticons: true }).uploadSaver).toBe(false);
    expect(parsePreferences({ uploadSaver: "yes" }).uploadSaver).toBe(false);
    expect(parsePreferences({ uploadSaver: true }).uploadSaver).toBe(true);
  });

  it("leaves HDR pictures as they are until the limit is switched on (GEL-255)", () => {
    expect(parsePreferences(null).hdrLimit).toBe(false);
    expect(parsePreferences({ hdrLimit: "yes" }).hdrLimit).toBe(false);
    expect(parsePreferences({ hdrLimit: true }).hdrLimit).toBe(true);
  });

  it("shows spoilers on a click unless another choice was made (GEL-112)", () => {
    expect(parsePreferences({ emoticons: true }).spoilers).toBe("click");
    expect(parsePreferences({ spoilers: "never" }).spoilers).toBe("click");
    expect(parsePreferences({ spoilers: "moderated" }).spoilers).toBe(
      "moderated",
    );
  });

  it("follows the system's motion until another choice is made (GEL-252)", () => {
    expect(parsePreferences(null).motion).toBe("system");
    expect(parsePreferences({ motion: "reduce" }).motion).toBe("reduce");
    expect(parsePreferences({ motion: "full" }).motion).toBe("full");
    expect(parsePreferences({ motion: "slow" }).motion).toBe("system");
  });

  it("shows full colours until another saturation is chosen (GEL-248)", () => {
    expect(parsePreferences(null).saturation).toBe("100");
    expect(parsePreferences({ saturation: "50" }).saturation).toBe("50");
    expect(parsePreferences({ saturation: "0" }).saturation).toBe("0");
    for (const saturation of ["60", 50, null])
      expect(parsePreferences({ saturation }).saturation).toBe("100");
  });

  it("takes over the older switch for reduced motion (GEL-252)", () => {
    expect(parsePreferences({ reducedMotion: true }).motion).toBe("reduce");
    expect(parsePreferences({ reducedMotion: false }).motion).toBe("system");
    expect(
      parsePreferences({ motion: "full", reducedMotion: true }).motion,
    ).toBe("full");
  });

  it("keeps the amber app icon unless another variant was chosen (GEL-214)", () => {
    expect(parsePreferences(null).appIcon).toBe("amber");
    expect(parsePreferences({ appIcon: "light" }).appIcon).toBe("light");
    expect(parsePreferences({ appIcon: "dark" }).appIcon).toBe("dark");
    expect(parsePreferences({ appIcon: "winter" }).appIcon).toBe("amber");
    expect(parsePreferences({ appIcon: "toString" }).appIcon).toBe("amber");
  });

  it("lays messages out as before until Compact is chosen (GEL-240)", () => {
    expect(parsePreferences(null).messageDisplay).toBe("cozy");
    expect(parsePreferences({ messageDisplay: "tiny" }).messageDisplay).toBe(
      "cozy",
    );
    expect(parsePreferences({ messageDisplay: "compact" }).messageDisplay).toBe(
      "compact",
    );
  });

  it("offers message text from 87.5 to 125 % (GEL-240)", () => {
    const factor = (saved: unknown) =>
      messageScaleFactor(
        parsePreferences({ messageScale: saved }).messageScale,
      );
    expect(factor("125")).toBe(1.25);
    expect(factor("300")).toBe(1);
    expect(factor(undefined)).toBe(1);
  });

  it("draws the lists comfortably until another density is chosen (GEL-236)", () => {
    expect(parsePreferences(null).density).toBe("comfortable");
    expect(parsePreferences({ density: "compact" }).density).toBe("compact");
    expect(parsePreferences({ density: "spacious" }).density).toBe("spacious");
    expect(parsePreferences({ density: "tiny" }).density).toBe("comfortable");
  });

  it("takes over the older switch for compact voice channels (GEL-236)", () => {
    expect(parsePreferences({ compactRooms: true }).density).toBe("compact");
    expect(parsePreferences({ compactRooms: false }).density).toBe(
      "comfortable",
    );
    expect(
      parsePreferences({ density: "spacious", compactRooms: true }).density,
    ).toBe("spacious");
  });

  it("shortens busy voice channels until names are asked for (GEL-165)", () => {
    expect(parsePreferences({ emoticons: false }).participantNames).toBe(false);
    expect(parsePreferences({ participantNames: true }).participantNames).toBe(
      true,
    );
  });

  it("shows message previews in the DM list until switched off (GEL-279)", () => {
    expect(parsePreferences(null).dmPreview).toBe(true);
    expect(parsePreferences({ emoticons: false }).dmPreview).toBe(true);
    expect(parsePreferences({ dmPreview: "no" }).dmPreview).toBe(true);
    expect(parsePreferences({ dmPreview: false }).dmPreview).toBe(false);
  });

  it("offers text sizes from 75 to 200 %, smallest first (GEL-259)", () => {
    expect(UI_SCALES.map((step) => step.factor)).toEqual([
      0.75, 0.9, 1, 1.125, 1.25, 1.5, 1.75, 2,
    ]);
  });

  // The window's width at text size 1; at least 320 px stay for the page.
  it.each([
    ["200", 1280, "200"],
    ["200", 640, "200"],
    ["200", 639, "175"],
    ["200", 560, "175"],
    ["200", 559, "150"],
    ["200", 480, "150"],
    ["200", 479, "large"],
    ["200", 320, "large"],
    ["175", 1280, "175"],
    ["150", 400, "large"],
    ["large", 320, "large"],
    ["large", 200, "large"],
    ["75", 200, "75"],
    ["compact", 320, "compact"],
  ] as const)(
    "draws %s in a window %i px wide at %s (GEL-259)",
    (chosen, width, drawn) => {
      expect(drawnScale(chosen, width)).toBe(drawn);
    },
  );
});
