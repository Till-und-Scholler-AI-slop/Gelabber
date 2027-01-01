import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// A static render reads a store's initial state; the components here read
// the measurement a test sets.
vi.mock("./diagnostics.ts", async (original) => {
  const actual = await original<typeof import("./diagnostics.ts")>();
  const store = actual.useVoiceDiagnostics;
  const live = <T,>(
    selector: (state: ReturnType<typeof store.getState>) => T,
  ) => selector(store.getState());
  return { ...actual, useVoiceDiagnostics: Object.assign(live, store) };
});
vi.mock("./voiceStore.ts", async (original) => {
  const actual = await original<typeof import("./voiceStore.ts")>();
  const store = actual.useVoice;
  const live = <T,>(
    selector: (state: ReturnType<typeof store.getState>) => T,
  ) => selector(store.getState());
  return { ...actual, useVoice: Object.assign(live, store) };
});
vi.mock("./mediaSettingsLink.ts", () => ({
  useOpenMediaSettings: () => () => undefined,
}));
vi.mock("./audioProcessing.ts", async (original) => {
  const actual = await original<typeof import("./audioProcessing.ts")>();
  const store = actual.useAudioProcessing;
  const live = () => store.getState();
  return { ...actual, useAudioProcessing: Object.assign(live, store) };
});

import { noteAudioProcessing, useAudioProcessing } from "./audioProcessing.ts";
import {
  resetDiagnostics,
  useVoiceDiagnostics,
  type ConnectionSnapshot,
  type DiagnosticSample,
  type FlowStats,
} from "./diagnostics.ts";
import { VoiceDiagnostics } from "./VoiceDiagnostics.tsx";
import { fakeFlow } from "./diagnostics.testing.ts";
import { useVoice } from "./voiceStore.ts";

const flow = (measured: Partial<FlowStats>) =>
  fakeFlow({
    measuredBitrateBps: 40_000,
    packetLoss: 0,
    packetsLost: 0,
    jitterMs: 2,
    ...measured,
  });

function measure(rttMs: number, flows: FlowStats[]): void {
  const voice: ConnectionSnapshot = {
    role: "voice",
    transport: {
      path: "direct",
      rttMs,
      availableIncomingBps: null,
      availableOutgoingBps: 352_000,
    },
    flows,
  };
  const sample: DiagnosticSample = {
    at: "2026-10-28T20:00:00.000Z",
    phase: "voice-only",
    caps: { audioMaxBitrate: null, videoSendBudget: null, videoMaxFps: 60 },
    voice,
    watch: null,
  };
  useVoiceDiagnostics.setState({
    latest: sample,
    samples: [sample, sample],
    polling: { voice: true, watch: false },
  });
}

const joined = { status: "joined", mic: "live", muted: false } as const;
beforeEach(() => useVoice.setState(joined));
afterEach(() => {
  useVoice.setState(useVoice.getInitialState());
  resetDiagnostics();
  noteAudioProcessing(null);
});

describe("voice diagnostics", () => {
  /** What stands beside a name in the results. */
  const result = (html: string, name: string) =>
    new RegExp(
      `<div([^>]*)><dt>(?:(?!</dt>).)*</span>${name}</dt><dd>(?:<svg.*?</svg>)?([^<]*)</dd>`,
    ).exec(html);

  it("answers first, then lists what is sent and received", () => {
    measure(14, [
      flow({ direction: "send", measuredBitrateBps: 38_000 }),
      flow({}),
      flow({ packetLoss: 0.06 }),
    ]);
    const html = renderToStaticMarkup(<VoiceDiagnostics />);
    // The worst voice flow decides, as on the call bar.
    expect(result(html, "Mikrofon")?.[2]).toBe("Funktioniert");
    expect(result(html, "Verbindung")?.[1]).toContain("data-bad");
    expect(result(html, "Verbindung")?.[2]).toBe(
      "Du verlierst Ton. Prüfe dein WLAN.",
    );
    expect(result(html, "Lautsprecher")?.[2]).toBe("Funktioniert");
    // The figures wait behind a closed disclosure.
    const [answer, figures] = html.split("<details");
    expect(answer).not.toContain("Übertragung");
    expect(figures).toMatch(/^ class="media-disclosure is-plain"><summary>/);
    // Everyone's voice is one row, with the worst loss marked.
    expect(figures).toContain("Sprache<small> ×2</small>");
    expect(figures).toMatch(/data-tone="weak">6,0 %/);
    expect(figures).toContain("Diagnose herunterladen");
  });

  it("names the microphone that is blocked, muted or missing", () => {
    measure(14, [flow({})]);
    const microphone = (
      state: Partial<ReturnType<typeof useVoice.getState>>,
    ) => {
      useVoice.setState({ ...joined, ...state });
      const found = result(
        renderToStaticMarkup(<VoiceDiagnostics />),
        "Mikrofon",
      );
      return { said: found?.[2], bad: found?.[1].includes("data-bad") };
    };
    expect(microphone({ mic: "denied" })).toEqual({
      said: "Erlaube das Mikrofon in den Website-Einstellungen.",
      bad: true,
    });
    expect(microphone({ mic: "unavailable" }).bad).toBe(true);
    // Muted on purpose is no fault.
    expect(microphone({ muted: true }).bad).toBe(false);
  });

  it("points to the economy mode when sending loses packets", () => {
    measure(340, [flow({ direction: "send", packetLoss: 0.03 }), flow({})]);
    expect(renderToStaticMarkup(<VoiceDiagnostics />)).toContain(
      "Zum Sparmodus",
    );
    // A slow but clean call is no case for it.
    measure(340, [flow({ direction: "send", packetLoss: 0 }), flow({})]);
    expect(renderToStaticMarkup(<VoiceDiagnostics />)).not.toContain(
      "Zum Sparmodus",
    );
  });

  it("says that it needs a call instead of drawing empty tables", () => {
    useVoice.setState({ status: "idle" });
    const html = renderToStaticMarkup(<VoiceDiagnostics />);
    expect(html).toContain("Erst im Anruf verfügbar.");
    expect(html).toContain("Diagnose herunterladen");
    expect(html).not.toContain("<dl");
    expect(html).not.toContain("<table");
  });

  it("shows the Strong filter's time per block and why it switched (GEL-28)", () => {
    const strong = {
      dfnMs: 2.46,
      rnnoiseMs: 0.4,
      maxMs: 4.1,
      clock: "performance" as const,
      fallback: null,
    };
    useAudioProcessing.setState({
      requested: "strong",
      actual: "strong",
      strong,
    });
    let html = renderToStaticMarkup(<VoiceDiagnostics />);
    expect(html).toContain("Starker Filter (DeepFilterNet3)");
    expect(html).toContain(
      "2,5 ms je 10-ms-Block, langsamster 4,1 ms (Mittel der letzten Sekunde)",
    );
    useAudioProcessing.setState({
      actual: "enhanced",
      strong: { ...strong, fallback: "slow", dfnMs: 8.12 },
    });
    html = renderToStaticMarkup(<VoiceDiagnostics />);
    expect(html).toContain(
      "aus: Gerät zu langsam, zuletzt 8,1 ms je 10-ms-Block",
    );
    // Standard asked for: no such row.
    noteAudioProcessing(null);
    expect(renderToStaticMarkup(<VoiceDiagnostics />)).not.toContain(
      "Starker Filter",
    );
  });
});
