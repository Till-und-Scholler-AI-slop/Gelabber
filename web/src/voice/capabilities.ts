// What this client can capture and where it can play. One rule for every
// control: the browser answers through the APIs it has. Phone browsers have
// no getDisplayMedia, an insecure origin has no mediaDevices at all.

function browserCaptures(method: "getDisplayMedia" | "getUserMedia"): boolean {
  return (
    typeof navigator !== "undefined" &&
    typeof navigator.mediaDevices?.[method] === "function"
  );
}

/** Live: a display capture. */
export function canShareScreen(): boolean {
  return browserCaptures("getDisplayMedia");
}

/** A Live can carry sound: the browser offers it in its own picker, or
 * answers with video only. */
export function canShareAppAudio(): boolean {
  return canShareScreen();
}

/** The browser can leave this page's playback, and with it the call, out of
 * the sound of a shared screen (`restrictOwnAudio`). */
export function canLeaveOutOwnSound(): boolean {
  if (!canShareScreen()) return false;
  const supported: MediaTrackSupportedConstraints & {
    restrictOwnAudio?: boolean;
  } = navigator.mediaDevices.getSupportedConstraints?.() ?? {};
  return supported.restrictOwnAudio === true;
}

export function canUseCamera(): boolean {
  return browserCaptures("getUserMedia");
}

/** The speaker can be chosen only where audio elements have setSinkId. */
export function canChooseSpeaker(): boolean {
  return (
    typeof HTMLMediaElement !== "undefined" &&
    typeof HTMLMediaElement.prototype.setSinkId === "function"
  );
}

/** "Räumlicher Klang" (GEL-194) runs through Web Audio, which reaches a
 * chosen speaker only where audio elements have setSinkId. */
export function canPlaceVoices(audioOutputId: string): boolean {
  return (
    typeof AudioContext !== "undefined" &&
    (audioOutputId === "" || canChooseSpeaker())
  );
}

export type Capabilities = {
  screen: boolean;
  appAudio: boolean;
  camera: boolean;
};

/** The same rule for components. */
export function useCapabilities(): Capabilities {
  return {
    screen: canShareScreen(),
    appAudio: canShareAppAudio(),
    camera: canUseCamera(),
  };
}
