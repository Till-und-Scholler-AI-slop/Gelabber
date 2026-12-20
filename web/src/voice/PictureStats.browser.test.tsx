import { afterEach, describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

import "../index.css";
import "../theme/startup.ts";
import { VoiceControls } from "../components/VoiceControls.tsx";
import { resetDiagnostics, useVoiceDiagnostics } from "./diagnostics.ts";
import { LiveSending } from "./PictureStats.tsx";
import { resetVoiceForTests, useVoice } from "./session.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import { VoiceTile } from "./VoiceTile.tsx";

const HD = { width: 1280, height: 720, fps: 29.97, codec: "VP9" };
const measure = (picture: string, bitrateBps: number | null) =>
  useVoiceDiagnostics.setState({
    pictures: { [picture]: { ...HD, bitrateBps } },
  });

const stream = () => document.createElement("canvas").captureStream(0);
type Props = Partial<Parameters<typeof VoiceTile>[0]>;
const tile = (width: number, props: Props = {}) => (
  <div style={{ width }}>
    <VoiceTile stream={stream()} label="Mia" {...props} />
  </div>
);
const line = () => document.querySelector(".voice-video-stats");
const measured = () => expect.poll(() => line()?.textContent);

afterEach(() => {
  resetDiagnostics();
  resetMediaSettingsForTests();
  resetVoiceForTests();
});

describe("Technische Angaben on a picture", () => {
  it("is switched on in the own camera's menu, for this device", async () => {
    await render(tile(640, { own: true }));
    measure("camera", 2_430_000);
    expect(line()).toBeNull();

    await userEvent.click(page.getByRole("button", { name: "Bildoptionen" }));
    const menu = page.getByRole("dialog", { name: "Bildoptionen: Mia" });
    const details = menu.getByRole("switch", { name: "Technische Angaben" });
    await expect.element(details).not.toBeChecked();
    await userEvent.click(details);
    await measured().toBe(
      "Technische Angaben: 1280×720 · 30 fps · VP9 · 2,4 Mbit/s",
    );
    expect(useMediaSettings.getState().pictureStats).toBe(true);
    expect(line()!.closest("[aria-live], [role=status]")).toBeNull();

    await userEvent.click(details);
    await measured().toBeUndefined();
  });

  it("names what this device receives, without what is not reported", async () => {
    useMediaSettings.getState().patch({ pictureStats: true });
    const received = stream();
    await render(tile(640, { stream: received }));
    await measured().toBe("Technische Angaben: Wird gemessen …");
    useVoiceDiagnostics.setState({
      pictures: {
        [received.getVideoTracks()[0]!.id]: {
          ...HD,
          codec: null,
          bitrateBps: null,
        },
      },
    });
    await measured().toBe("Technische Angaben: 1280×720 · 30 fps");
  });

  it("stays off small tiles and the floating view", async () => {
    useMediaSettings.getState().patch({ pictureStats: true });
    const screen = await render(
      <>
        {tile(640, { fullscreen: false, label: "Schwebend" })}
        {tile(300)}
        {tile(640, { own: true, label: "Groß" })}
      </>,
    );
    await expect.poll(() => line()).not.toBeNull();
    const named = [...screen.container.querySelectorAll("figure")].filter(
      (figure) => figure.querySelector(".voice-video-stats"),
    );
    expect(named.map((figure) => figure.textContent)).toEqual([
      expect.stringContaining("Groß"),
    ]);
  });

  it.each([
    { what: "the sound's tag", taken: ".voice-video-tags", width: 640 },
    { what: "the buttons", taken: ".voice-video-actions", width: 480 },
    {
      what: "the buttons of a narrow tile",
      taken: ".voice-video-actions",
      width: 360,
    },
  ])("leaves room for $what", async ({ taken, width }) => {
    useMediaSettings.getState().patch({ pictureStats: true });
    measure("screen", 2_430_000);
    await render(
      tile(width, {
        own: true,
        screen: true,
        spotlight: true,
        onTogglePin: () => {},
        sourceAudioNotice: "Ton wird mitgesendet",
        sourceAudioOn: true,
      }),
    );
    await measured().toContain("1280×720");
    const a = line()!.getBoundingClientRect();
    const b = document.querySelector(taken)!.getBoundingClientRect();
    expect(a.right <= b.left || b.right <= a.left || a.top >= b.bottom).toBe(
      true,
    );
  });
});

describe("Qualität in the Live menu", () => {
  const open = async () =>
    userEvent.click(page.getByRole("button", { name: "Live gehen" }));
  const quality = page.getByRole("group", { name: "Qualität" });

  it("is the setting of Settings → Video → Live", async () => {
    useVoice.setState({ status: "joined" });
    await render(<VoiceControls canLive />);
    await open();
    const resolution = quality.getByRole("combobox", { name: "Auflösung" });
    await expect.element(resolution).toHaveDisplayValue("Auto (bis 1080p)");
    await userEvent.selectOptions(resolution, "720p");
    await userEvent.selectOptions(
      quality.getByRole("combobox", { name: "Bildrate" }),
      "60 FPS",
    );
    expect(useMediaSettings.getState().screenProfile).toBe("720p60");
    await expect.element(resolution).toBeVisible();
  });

  it("says in a running Live what is sent", async () => {
    useVoice.setState({ status: "joined", sharing: true });
    await render(<VoiceControls canLive />);
    await open();
    await expect
      .element(quality.getByText("Niemand empfängt das Live"))
      .toBeVisible();
    measure("screen", 2_430_000);
    await expect
      .element(
        quality.getByText("Sendet 1280×720 · 30 fps · niemand empfängt es"),
      )
      .toBeVisible();
  });

  it("names no zeros to those who watch", async () => {
    const screen = await render(<LiveSending watchers={1} />);
    const said = () => screen.container.textContent;
    expect(said()).toBe("Das gesendete Bild wird gemessen …");
    measure("screen", null);
    expect(said()).toBe("Das gesendete Bild wird gemessen …");
    measure("screen", 2_430_000);
    await expect.poll(said).toBe("Sendet 1280×720 · 30 fps");
    measure("screen", 0);
    await expect.poll(said).toBe("Sendet gerade kein Bild");
  });

  it("says from when a change applies where the source refuses it", async () => {
    useVoice.setState({ status: "joined", sharing: true });
    useMediaSettings.setState({ screenProfileApply: "next" });
    await render(<VoiceControls canLive />);
    await open();
    await expect
      .element(quality.getByText(/Auflösung gilt ab dem nächsten Stream/))
      .toBeVisible();
  });
});
