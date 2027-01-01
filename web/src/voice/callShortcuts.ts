// The call's shortcuts while in a call (GEL-256): each assigned key does
// what its button in the call bar does, with the same sounds and the same
// refusals. Push-to-talk listens on its own (pushToTalk.ts).

import { useEffect } from "react";

import { openLivePanel } from "./callBar.ts";
import { canShareScreen, canUseCamera } from "./capabilities.ts";
import { usePushToTalk } from "./pushToTalk.ts";
import {
  leaveVoice,
  pressCamera,
  toggleDeafen,
  toggleMute,
  toggleShare,
  useVoice,
} from "./session.ts";
import { useMediaSettings } from "./settings.ts";
import {
  callShortcut,
  keyPress,
  mousePress,
  type CallAction,
  type Press,
} from "./shortcuts.ts";
import { callVoicePolicy, mayGoLive } from "./voicePolicy.ts";

/** What a press on the Live button does: ends the own Live at once, else
 * the browser asks for the screen; where that is not on offer now, the menu
 * says why. False on a device that cannot share a screen, or with a dialog
 * over the call bar. */
function liveShortcut(): boolean {
  const { sharing, liveSeat } = useVoice.getState();
  if (sharing) {
    toggleShare();
    return true;
  }
  if (!canShareScreen() || document.querySelector("dialog:modal")) return false;
  // The bar is not part of a Live or a room in fullscreen.
  if (document.fullscreenElement)
    void document.exitFullscreen().catch(() => {});
  if (mayGoLive() && liveSeat === "ready") toggleShare();
  else openLivePanel(true);
  return true;
}

/** The camera button, where the bar shows it: the server allows a camera
 * and this device has one, or the camera runs. */
function cameraShortcut(): boolean {
  if (
    !useVoice.getState().camera &&
    (!callVoicePolicy().camera || !canUseCamera())
  )
    return false;
  pressCamera();
  return true;
}

/** The choice of voice activity or push-to-talk, as its chips switch it:
 * not where the call's server allows push-to-talk only (GEL-84). */
function switchVoiceInput(): boolean {
  if (!callVoicePolicy().voiceActivity) return false;
  const { voiceInput, patch } = useMediaSettings.getState();
  patch({ voiceInput: voiceInput === "ptt" ? "activity" : "ptt" });
  return true;
}

const ACTIONS: Record<
  Exclude<CallAction, "pushToTalk">,
  () => boolean | void
> = {
  mute: toggleMute,
  deafen: toggleDeafen,
  camera: cameraShortcut,
  live: liveShortcut,
  leave: leaveVoice,
  voiceInput: switchVoiceInput,
};

/** The call action a press starts, done; whether it was one. */
function run(
  event: Event,
  press: (Press & { repeat?: boolean; isComposing?: boolean }) | null,
): boolean {
  if (!press) return false;
  const action = callShortcut(
    press,
    useMediaSettings.getState().shortcuts,
    usePushToTalk.getState().active,
  );
  if (!action) return false;
  if (ACTIONS[action]() !== false) event.preventDefault();
  return true;
}

export function useCallShortcuts(active: boolean): void {
  useEffect(() => {
    if (!active) return;
    // A side button that started a call action: the browser would go back
    // or forward as it comes up, so its release is the shortcut's too.
    const taken = new Set<number>();
    const onKeyDown = (event: KeyboardEvent) =>
      run(event, {
        ...keyPress(event),
        repeat: event.repeat,
        isComposing: event.isComposing,
      });
    const onMouseDown = (event: MouseEvent) => {
      if (run(event, mousePress(event))) {
        event.preventDefault();
        taken.add(event.button);
      }
    };
    const onMouseUp = (event: MouseEvent) => {
      if (taken.delete(event.button)) event.preventDefault();
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("mousedown", onMouseDown);
    window.addEventListener("mouseup", onMouseUp);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("mousedown", onMouseDown);
      window.removeEventListener("mouseup", onMouseUp);
    };
  }, [active]);
}
