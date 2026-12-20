// The call's keyboard shortcuts, while in a call: mute, deafen and the own
// Live without reaching for the call bar.

import { useEffect } from "react";

import { openLivePanel } from "./callBar.ts";
import { canShareScreen } from "./capabilities.ts";
import { callShortcut, type CallShortcut } from "./pushToTalk.ts";
import { toggleDeafen, toggleMute, toggleShare, useVoice } from "./session.ts";
import { useMediaSettings } from "./settings.ts";

/** Ends the own Live at once, else opens the Live menu: the browser shows
 * its picker only after a press there. False where neither is possible: on
 * a device that cannot share a screen, or with a dialog over the call bar. */
function liveShortcut(): boolean {
  if (useVoice.getState().sharing) {
    toggleShare();
    return true;
  }
  if (!canShareScreen() || document.querySelector("dialog:modal")) return false;
  // The bar is not part of a Live or a room in fullscreen.
  if (document.fullscreenElement)
    void document.exitFullscreen().catch(() => {});
  openLivePanel("menu");
  return true;
}

const ACTIONS: Record<CallShortcut, () => boolean | void> = {
  mute: toggleMute,
  deafen: toggleDeafen,
  live: liveShortcut,
};

export function useCallShortcuts(active: boolean): void {
  useEffect(() => {
    if (!active) return;
    const onKeyDown = (event: KeyboardEvent) => {
      const settings = useMediaSettings.getState();
      const action = callShortcut(
        event,
        settings.voiceInput === "ptt" ? settings.pttKey : null,
      );
      if (action && ACTIONS[action]() !== false) event.preventDefault();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [active]);
}
