import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-react";

const session = vi.hoisted(() => ({ renewLiveSeat: vi.fn() }));
vi.mock("./session.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./session.ts")>()),
  renewLiveSeat: session.renewLiveSeat,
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
const menu = () => page.getByRole("menu", { name: "Live gehen" });
const goLive = () => menu().getByRole("menuitem", { name: "Live gehen" });
const inCall = (state: Partial<VoiceState> = {}) =>
  useVoice.setState({
    ...IDLE_VOICE,
    status: "joined",
    serverId: "s",
    channelId: "c",
    ...state,
  });

describe("Strg+Umschalt+L (GEL-234)", () => {
  beforeEach(() => inCall());
  afterEach(() => {
    useVoice.setState({ ...IDLE_VOICE });
    vi.restoreAllMocks();
  });

  it("opens the Live menu, also from a text field", async () => {
    await render(<Bar />);
    await userEvent.click(page.getByRole("textbox", { name: "Nachricht" }));
    await press();
    await expect.element(goLive()).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    await expect.element(menu()).not.toBeInTheDocument();
  });

  it("ends the own Live at once, as the button beside it does", async () => {
    await render(<Bar />);
    inCall({ sharing: true });
    await press();
    await expect.poll(() => useVoice.getState().sharing).toBe(false);
    expect(menu().query()).toBeNull();

    inCall({ sharing: true });
    await userEvent.click(page.getByRole("button", { name: "Live beenden" }));
    expect(useVoice.getState().sharing).toBe(false);
    // The keyboard's place stays on the bar once the button is gone.
    await expect
      .element(page.getByRole("button", { name: "Live gehen" }))
      .toHaveFocus();
  });

  it("opens the menu with the reason where the server allows no Live", async () => {
    await render(<Bar canLive={false} />);
    await press();
    await expect
      .element(goLive())
      .toHaveAccessibleDescription(
        "In diesem Server darfst du nicht live gehen.",
      );
  });

  it("does nothing on a device that cannot share a screen", async () => {
    vi.spyOn(navigator, "mediaDevices", "get").mockReturnValue(
      {} as MediaDevices,
    );
    await render(<Bar />);
    await press();
    expect(menu().query()).toBeNull();
    expect(useVoice.getState().sharing).toBe(false);
  });

  it("leaves nothing open for the next call", async () => {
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
    await expect.element(goLive()).toHaveFocus();
    await expect
      .element(goLive())
      .toHaveAccessibleDescription("Du trittst gerade neu bei …");
    useVoice.setState({ liveSeat: "ready" });
    await expect
      .element(goLive())
      .toHaveAccessibleDescription("Sehen alle im Sprachkanal");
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
