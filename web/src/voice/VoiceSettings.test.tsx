import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

// A static render keeps a hook's first state: the device list is set here.
const listing = vi.hoisted(() => ({ loaded: false }));
vi.mock("./devices.ts", async (original) => {
  const actual = await original<typeof import("./devices.ts")>();
  return {
    ...actual,
    useMediaDevices: () => ({
      devices: { audioinput: [], audiooutput: [], videoinput: [] },
      loaded: listing.loaded,
      reveal: async () => false,
    }),
  };
});
// Outside a router: the diagnostics section reads the hash, the links
// navigate.
const route = vi.hoisted(() => ({ hash: "" }));
vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
  ...(await import("../components/settingsLink.testing.tsx")),
  useLocation: (options?: {
    select?: (location: { hash: string }) => unknown;
  }) =>
    options?.select
      ? options.select({ hash: route.hash })
      : { hash: route.hash },
  useNavigate: () => () => Promise.resolve(),
}));

import { useLocale } from "../i18n/locale.ts";
import { SettingsAreaContent } from "../pages/SettingsAreaContent.tsx";
import { MicrophoneTest } from "./MicrophoneTest.tsx";
import { CallSound, QuickCallSettings } from "./QuickCallSettings.tsx";
import { MediaSettingsForm } from "./VoiceSettings.tsx";

describe("stream settings form", () => {
  it("shows camera and Live profiles with resolution and frame rate", () => {
    const html = renderToStaticMarkup(<MediaSettingsForm />);
    // One set for the screen: Live is the only screen there is.
    expect(html).toContain("Live-Qualität");
    expect(html).not.toMatch(/Go Live|Bildschirmfreigabe/);
    for (const resolution of ["480p", "720p", "1080p", "1440p", "4K (2160p)"])
      expect(html).toContain(resolution);
    for (const fps of [15, 24, 30, 45, 60])
      expect(html).toContain(`${fps} FPS`);
    expect(html).toContain('id="camera-stream-profile-resolution"');
    expect(html).toContain('id="screen-stream-profile-fps"');
    expect(html).toContain("Eigenes Limit");
  });

  it("names each setting once, in the row it heads", () => {
    const html = renderToStaticMarkup(<MediaSettingsForm />);
    for (const [id, name] of [
      ["audio-input", "Mikrofon"],
      ["video-input", "Kamera"],
      ["input-gain", "Mikrofonverstärkung"],
      ["output-volume", "Anrufe"],
      ["source-audio-volume", "Live-Ton"],
      ["economy-mode", "Sparmodus"],
    ])
      expect(html).toContain(`<label for="${id}">${name}</label>`);
  });
});

describe("source-audio form", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("offers the sound of a Live and its volume where a Live can carry sound", () => {
    // A desktop browser: sound for a share needs a share to begin with.
    vi.stubGlobal("navigator", {
      mediaDevices: { getDisplayMedia() {}, getUserMedia() {} },
    });
    const html = renderToStaticMarkup(<MediaSettingsForm />);
    expect(html).toContain('id="share-source-audio"');
    expect(html).toContain("Ton mitsenden");
    expect(html).toContain('id="source-audio-volume"');
  });
});

describe("the settings of a call", () => {
  // #570: the diagnostics are a page behind this one, where the call bar's
  // links lead.
  it("are on one page, with the way to the diagnostics at its end", () => {
    const page = renderToStaticMarkup(<SettingsAreaContent area="media" />);
    expect(page).toContain('id="audio-input"');
    expect(page).toContain('id="video-input"');
    expect(page).toContain('href="/settings/diagnostics"');
    expect(page).not.toContain('aria-label="Sprachdiagnose"');
    expect(
      renderToStaticMarkup(<SettingsAreaContent area="diagnostics" />),
    ).toContain('aria-label="Sprachdiagnose"');
  });
});

describe("quick call settings", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    listing.loaded = false;
  });

  it("keeps devices, volumes and the input mode one tap away", () => {
    vi.stubGlobal("navigator", {
      mediaDevices: { getDisplayMedia() {}, getUserMedia() {} },
    });
    const quick = () =>
      renderToStaticMarkup(<QuickCallSettings onMore={() => undefined} />);
    // Until the first listing is in, nothing asks for names.
    expect(quick()).not.toContain("Gerätenamen anzeigen");
    listing.loaded = true;
    const html = quick();
    expect(html).toContain(">Mikrofon</label>");
    // The noise filter comes in a call (VoiceControls.browser.test.tsx).
    expect(html).not.toContain("Rauschfilter");
    expect(html).toContain(">Kamera</label>");
    expect(html).toContain(">Anrufe</label>");
    expect(html).toContain(">Live-Ton</label>");
    expect(html).toContain('role="radiogroup" aria-label="Sprachübertragung"');
    expect(html).toContain("Alle Audioeinstellungen →");
    // A browser that has named no device yet is asked on request only.
    expect(html).toContain("Gerätenamen anzeigen");
    // No meter outside a call: there is nothing being sent.
    expect(html).not.toContain("<meter");
  });
});

describe("call sound", () => {
  it("holds both volumes and the stream's mute", () => {
    const html = renderToStaticMarkup(<CallSound />);
    expect(html).toContain(">Anrufe</label>");
    expect(html).toContain(">Live-Ton</label>");
    expect(html).toMatch(
      /<button[^>]*aria-pressed="false"[^>]*aria-label="Live-Ton stummschalten"/,
    );
    expect(html).not.toContain("disabled");
    expect(html).not.toContain("Taubgeschaltet");
  });
});

describe("microphone test", () => {
  it("switches the processing in place", () => {
    const html = renderToStaticMarkup(
      <MicrophoneTest onClose={() => undefined} />,
    );
    expect(html).toContain('role="radiogroup" aria-label="Rauschfilter"');
    expect(html.match(/role="radio"/g)).toHaveLength(3);
  });
});

describe("in English", () => {
  afterEach(() => useLocale.setState({ locale: "de" }));

  it("names the settings, devices and limits in English", () => {
    useLocale.setState({ locale: "en" });
    const form = renderToStaticMarkup(<MediaSettingsForm />);
    expect(form).toContain("Microphone gain");
    // One name for the filter (GEL-515): the options say only which.
    expect(form).toContain("Noise filter");
    expect(form).toContain("Data saver");
    expect(form).toContain('<output for="input-gain">100%</output>');
    const quick = renderToStaticMarkup(
      <QuickCallSettings onMore={() => undefined} />,
    );
    expect(quick).toContain(">Calls</label>");
    expect(quick).toContain("All audio settings →");
  });
});
