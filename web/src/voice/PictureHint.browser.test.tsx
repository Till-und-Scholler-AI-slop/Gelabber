// GEL-226: why a Live stutters, on its picture, with the step that helps.

import { afterEach, beforeEach, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import "../theme/startup.ts";
import {
  forgetLiveCauses,
  NEW_LIVE,
  OWN_LIVE,
  useLiveCauses,
  type LiveCause,
} from "./liveCauses.ts";
import { resetVoiceForTests, useVoice } from "./session.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import { VoiceTile } from "./VoiceTile.tsx";

const stream = () => document.createElement("canvas").captureStream(0);

function cause(live: string, ...causes: LiveCause[]) {
  const there = { there: true, since: 0, counts: true };
  useLiveCauses.setState({
    lives: {
      [live]: {
        ...NEW_LIVE,
        signs: Object.fromEntries(causes.map((name) => [name, there])),
      },
    },
  });
}

const own = (width = 640) => (
  <div style={{ width }}>
    <VoiceTile stream={stream()} label="Lena (du)" own screen />
  </div>
);
const mias = (width = 640) => (
  <div style={{ width }}>
    <VoiceTile
      stream={stream()}
      label="Live von Mia"
      screen
      sourceWatch={{
        watching: true,
        toggle: () => undefined,
        owner: "mia",
        ownerName: "Mia",
      }}
    />
  </div>
);
const hint = () => document.querySelector<HTMLElement>(".voice-video-hint")!;
const said = () => hint().querySelector("[role=status]")!.textContent;
const button = (name: string) => page.getByRole("button", { name });
const close = () => userEvent.click(button("Hinweis schließen"));

beforeEach(() => {
  useVoice.setState({ status: "joined", serverId: "srv", channelId: "sofa" });
});
afterEach(() => {
  forgetLiveCauses();
  resetVoiceForTests();
  resetMediaSettingsForTests();
});

it("comes with the cause, goes with it, and can be closed for this Live", async () => {
  await render(own());
  expect(said()).toBe("");
  expect(hint().checkVisibility({ checkOpacity: true })).toBe(true);
  expect(hint().querySelectorAll("button")).toHaveLength(0);
  cause(OWN_LIVE, "upload");
  await expect.poll(said).toBe("Deine Leitung bremst das Live");
  cause(OWN_LIVE);
  await expect.poll(said).toBe("");
  cause(OWN_LIVE, "cpu", "upload");
  await expect.poll(said).toBe("Dein Gerät kommt nicht mit");
  await close();
  await expect.poll(said).toBe("Deine Leitung bremst das Live");
  await close();
  await expect.poll(said).toBe("");
  // The next Live says it again.
  forgetLiveCauses(OWN_LIVE);
  cause(OWN_LIVE, "cpu");
  await expect.poll(said).toBe("Dein Gerät kommt nicht mit");
});

it("opens the Live's quality and changes nothing by itself", async () => {
  useMediaSettings.getState().patch({ screenMode: "sharp" });
  const before = useMediaSettings.getState().screenProfile;
  await render(own());
  cause(OWN_LIVE, "upload");
  await userEvent.click(button("Qualität senken"));
  const choice = page.getByRole("dialog");
  await expect
    .element(choice.getByRole("combobox", { name: "Auflösung" }))
    .toBeVisible();
  expect(useMediaSettings.getState().screenProfile).toBe(before);
  await userEvent.keyboard("{Escape}");

  await userEvent.click(button("Flüssig statt scharf"));
  expect(useMediaSettings.getState().screenMode).toBe("smooth");
  await expect.element(button("Flüssig statt scharf")).not.toBeInTheDocument();
  expect(said()).toBe("Deine Leitung bremst das Live");
});

it("keeps the failed encoder in software on request", async () => {
  await render(own());
  cause(OWN_LIVE, "encoder");
  await userEvent.click(button("Video ohne Grafikkarte kodieren"));
  expect(useMediaSettings.getState().videoEncoder).toBe("software");
  await expect.poll(said).toBe("");
});

it("tells a viewer whose side it is on", async () => {
  await render(mias());
  useVoice.setState({ liveLimits: { mia: "bw" } });
  await expect.poll(said).toBe("Die Leitung von Mia bremst das Live");
  useVoice.setState({ liveLimits: { mia: "cpu" } });
  await expect.poll(said).toBe("Das Gerät von Mia kommt nicht mit");
  expect(hint().querySelectorAll("button")).toHaveLength(1);

  cause("mia", "download");
  await expect.poll(said).toBe("Deine Verbindung bremst das Bild");
  await userEvent.click(button("Bildqualität: Flüssig"));
  expect(useVoice.getState().liveViewModes).toEqual({ mia: "smooth" });
  await expect.element(button("Bildqualität: Flüssig")).not.toBeInTheDocument();
});

it.each([
  { width: 640, actions: true },
  { width: 320, actions: true },
  { width: 220, actions: false },
  { width: 160, actions: false },
])(
  "stays inside a tile $width wide, clear of its name; its buttons: $actions",
  async ({ width, actions }) => {
    useMediaSettings.getState().patch({ screenMode: "sharp" });
    const { container } = await render(own(width));
    cause(OWN_LIVE, "upload");
    await expect.element(button("Hinweis schließen")).toBeVisible();
    const lower = button("Qualität senken").elements();
    expect(lower.some((element) => element.checkVisibility())).toBe(actions);
    const box = (selector: string) =>
      container.querySelector(selector)!.getBoundingClientRect();
    const tile = box(".voice-video-tile");
    const at = box(".voice-video-hint > div");
    expect(at.left).toBeGreaterThanOrEqual(tile.left);
    expect(at.right).toBeLessThanOrEqual(tile.right);
    expect(at.top).toBeGreaterThanOrEqual(tile.top);
    expect(at.bottom).toBeLessThanOrEqual(box(".voice-video-caption").top);
  },
);
