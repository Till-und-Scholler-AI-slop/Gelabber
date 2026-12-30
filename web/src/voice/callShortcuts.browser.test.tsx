import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const session = vi.hoisted(() => ({
  renewLiveSeat: vi.fn(),
  toggleShare: vi.fn(),
}));
const policy = vi.hoisted(() => ({ mayGoLive: vi.fn(() => true) }));
vi.mock("./voicePolicy.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./voicePolicy.ts")>()),
  ...policy,
}));
vi.mock("./session.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./session.ts")>()),
  ...session,
}));

import { isMac } from "../components/shellShortcuts.ts";
import { VoiceControls } from "../components/VoiceControls.tsx";
import { useCallShortcuts } from "./callShortcuts.ts";
import { resetMediaSettingsForTests, useMediaSettings } from "./settings.ts";
import { IDLE_VOICE, useVoice, type VoiceState } from "./voiceStore.ts";

function Bar({ canLive = true }: { canLive?: boolean }) {
  useCallShortcuts(true);
  return (
    <section className="voice-session-dock">
      <input aria-label="Nachricht" />
      <VoiceControls canLive={canLive} />
    </section>
  );
}

// The default: Strg+Umschalt+L, ⌘⇧L on a Mac.
const mod = isMac() ? "Meta" : "Control";
const press = () => userEvent.keyboard(`{${mod}>}{Shift>}{l}{/Shift}{/${mod}}`);
const menu = () => page.getByRole("menu", { name: "Live-Einstellungen" });
const inCall = (state: Partial<VoiceState> = {}) =>
  useVoice.setState({
    ...IDLE_VOICE,
    status: "joined",
    serverId: "s",
    channelId: "c",
    ...state,
  });

describe("Strg+Umschalt+L (GEL-234)", () => {
  beforeEach(() => {
    session.toggleShare.mockClear();
    policy.mayGoLive.mockReturnValue(true);
    inCall();
  });
  afterEach(() => {
    useVoice.setState({ ...IDLE_VOICE });
    vi.restoreAllMocks();
  });

  it("goes live as the button does, also from a text field", async () => {
    await render(<Bar />);
    await userEvent.click(page.getByRole("textbox", { name: "Nachricht" }));
    await press();
    expect(session.toggleShare).toHaveBeenCalledOnce();
    expect(menu().query()).toBeNull();
  });

  it("ends the own Live at once", async () => {
    await render(<Bar />);
    inCall({ sharing: true });
    await press();
    expect(session.toggleShare).toHaveBeenCalledOnce();
    expect(menu().query()).toBeNull();
  });

  it("opens the menu with the reason where the server allows no Live", async () => {
    policy.mayGoLive.mockReturnValue(false);
    await render(<Bar canLive={false} />);
    await press();
    await expect
      .element(
        menu().getByText("Auf diesem Server darfst du nicht live gehen."),
      )
      .toBeVisible();
    expect(session.toggleShare).not.toHaveBeenCalled();
    // Its first entry has the focus, and Esc closes it.
    await expect
      .poll(() => document.activeElement?.getAttribute("role"))
      .toMatch(/^menuitem/);
    await userEvent.keyboard("{Escape}");
    await expect.element(menu()).not.toBeInTheDocument();
  });

  it("does nothing on a device that cannot share a screen", async () => {
    vi.spyOn(navigator, "mediaDevices", "get").mockReturnValue(
      {} as MediaDevices,
    );
    await render(<Bar />);
    await press();
    expect(menu().query()).toBeNull();
    expect(session.toggleShare).not.toHaveBeenCalled();
  });

  it("leaves nothing open for the next call", async () => {
    inCall({ liveSeat: "outdated" });
    const screen = await render(<Bar />);
    await press();
    await expect.element(menu()).toBeVisible();
    await screen.unmount();
    await render(<Bar />);
    expect(menu().query()).toBeNull();
  });
});

describe("Neu beitreten in the Live menu (GEL-234)", () => {
  afterEach(() => useVoice.setState({ ...IDLE_VOICE }));

  it("renews the seat only when pressed, with the menu open and the focus in it", async () => {
    inCall({ liveSeat: "outdated" });
    session.renewLiveSeat.mockImplementation(() =>
      useVoice.setState({ liveSeat: "renewing" }),
    );
    await render(<Bar />);
    await press();
    const rejoin = menu().getByRole("menuitem", { name: "Neu beitreten" });
    await expect.element(rejoin).toBeVisible();
    expect(session.renewLiveSeat).not.toHaveBeenCalled();
    await userEvent.click(rejoin);
    expect(session.renewLiveSeat).toHaveBeenCalledOnce();
    await expect
      .element(menu().getByText("Du trittst gerade neu bei …"))
      .toBeVisible();
    await expect.element(rejoin).not.toBeInTheDocument();
    useVoice.setState({ liveSeat: "ready" });
    await expect
      .element(menu().getByText("Du trittst gerade neu bei …"))
      .not.toBeInTheDocument();
  });
});

describe("assigned shortcuts (GEL-256)", () => {
  beforeEach(() => inCall());
  afterEach(() => {
    useVoice.setState({ ...IDLE_VOICE });
    resetMediaSettingsForTests();
  });

  it("does what the button does, with the keys the user chose", async () => {
    useMediaSettings.getState().patch({
      shortcuts: {
        mute: { key: "Alt+KeyM", label: "M" },
        voiceInput: { key: "F9", label: "" },
      },
    });
    await render(<Bar />);
    const mute = page.getByRole("button", { name: "Stummschalten" });
    await expect.element(mute).toHaveAttribute("aria-keyshortcuts", "Alt+M");
    await userEvent.keyboard("{Alt>}{m}{/Alt}");
    await expect.element(mute).toHaveAttribute("aria-pressed", "true");
    // The old keys no longer mute.
    await userEvent.keyboard(`{${mod}>}{Shift>}{m}{/Shift}{/${mod}}`);
    await expect.element(mute).toHaveAttribute("aria-pressed", "true");
    // F9 switches to push-to-talk and back.
    await userEvent.keyboard("{F9}");
    expect(useMediaSettings.getState().voiceInput).toBe("ptt");
    await userEvent.keyboard("{F9}");
    expect(useMediaSettings.getState().voiceInput).toBe("activity");
  });

  // GEL-256 review: Chromium goes back or forward as a side button comes
  // up, so a side button assigned to a call action keeps its release too.
  it("keeps a side button's release from going back in history", async () => {
    useMediaSettings.getState().patch({
      shortcuts: { voiceInput: { key: "Mouse4", label: "" } },
    });
    await render(<Bar />);
    const side = (type: "mousedown" | "mouseup", button = 3) => {
      const event = new MouseEvent(type, {
        button,
        bubbles: true,
        cancelable: true,
      });
      document.body.dispatchEvent(event);
      return event.defaultPrevented;
    };
    expect(side("mousedown")).toBe(true);
    expect(useMediaSettings.getState().voiceInput).toBe("ptt");
    expect(side("mouseup")).toBe(true);
    // Maustaste 5 is no shortcut here: the browser keeps it.
    expect(side("mousedown", 4)).toBe(false);
    expect(side("mouseup", 4)).toBe(false);
  });

  it("does nothing on a held key's repeat", async () => {
    useMediaSettings.getState().patch({
      shortcuts: { voiceInput: { key: "F9", label: "" } },
    });
    await render(<Bar />);
    await userEvent.keyboard("{F9>2/}");
    expect(useMediaSettings.getState().voiceInput).toBe("ptt");
  });

  it("leaves the keys of a cleared action to the page, and shows none on its button", async () => {
    useMediaSettings.getState().patch({ shortcuts: { mute: null } });
    await render(<Bar />);
    const mute = page.getByRole("button", { name: "Stummschalten" });
    await expect.element(mute).not.toHaveAttribute("aria-keyshortcuts");
    await userEvent.keyboard(`{${mod}>}{Shift>}{m}{/Shift}{/${mod}}`);
    await expect.element(mute).toHaveAttribute("aria-pressed", "false");
  });
});
