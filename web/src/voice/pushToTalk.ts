// Push-to-talk (issue #165): in this mode the microphone sends only while
// the bound key is held, and for the release delay after. A browser tab
// hears the key only while it has the focus. The session configures this while it is in a call, asks `pushToTalkOpen()` whether the
// microphone may send and is told through `onPushToTalkGate` when that
// changes. Mute and deafen stay the session's own and win over the key.

import { create } from "zustand";

import {
  bindingTypes,
  holdsPushToTalk,
  keyPress,
  mousePress,
  parseBinding,
  type KeyBinding,
} from "./shortcuts.ts";

export type VoiceInputMode = "activity" | "ptt";

export function asVoiceInputMode(value: unknown): VoiceInputMode {
  return value === "ptt" ? "ptt" : "activity";
}

export const PTT_RELEASE_DELAY_MAX = 1000;
export const PTT_RELEASE_DELAY_DEFAULT = 200;

export function clampReleaseDelay(value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value))
    return PTT_RELEASE_DELAY_DEFAULT;
  return Math.round(Math.min(PTT_RELEASE_DELAY_MAX, Math.max(0, value)));
}

type PushToTalkState = {
  /** Push-to-talk is on in a running call. */
  active: boolean;
  /** The key is down. */
  held: boolean;
  /** The microphone may send: the key is down or was released within the
   * delay. */
  open: boolean;
};

const off: PushToTalkState = {
  active: false,
  held: false,
  open: false,
};

export const usePushToTalk = create<PushToTalkState>(() => ({ ...off }));

/** `key` is a binding of voice/shortcuts.ts, as "F13" or "Control+KeyV". */
export type PushToTalkBinding = { key: string; releaseDelay: number };

let binding: PushToTalkBinding | null = null;
let gateListener: (() => void) | null = null;
let keyListener: ((down: boolean) => void) | null = null;
let pageHeld = false;
let touchHeld = false;
let releaseTimer: ReturnType<typeof setTimeout> | null = null;
let detachPage: (() => void) | null = null;

/** Whether the microphone may send as far as push-to-talk goes. */
export function pushToTalkOpen(): boolean {
  return binding === null || usePushToTalk.getState().open;
}

export function onPushToTalkGate(listener: (() => void) | null): void {
  gateListener = listener;
}

/** Told once per press and release, after the gate has followed a press. A
 * release counts as the key comes up, not after the delay. */
export function onPushToTalkKey(
  listener: ((down: boolean) => void) | null,
): void {
  keyListener = listener;
}

/** The binding while in a call with push-to-talk on, else null. A key of
 * "" is push-to-talk without a key: the microphone stays closed. */
export function configurePushToTalk(next: PushToTalkBinding | null): void {
  if (binding && next && binding.key === next.key) {
    binding = next;
    return;
  }
  if (binding === null && next === null) return;
  const wasOpen = pushToTalkOpen();
  end();
  if (next) begin(next);
  if (pushToTalkOpen() !== wasOpen) gateListener?.();
}

function end(): void {
  detachPage?.();
  detachPage = null;
  if (releaseTimer !== null) clearTimeout(releaseTimer);
  releaseTimer = null;
  pageHeld = false;
  touchHeld = false;
  binding = null;
  usePushToTalk.setState({ ...off });
}

function begin(next: PushToTalkBinding): void {
  binding = next;
  usePushToTalk.setState({ ...off, active: true });
  if (!next.key) return;
  detachPage = listenInPage(next.key);
}

function setHeld(source: "page" | "touch", down: boolean): void {
  if (!binding) return;
  if (source === "page") pageHeld = down;
  else touchHeld = down;
  const held = pageHeld || touchHeld;
  const state = usePushToTalk.getState();
  if (held === state.held) return;
  if (releaseTimer !== null) clearTimeout(releaseTimer);
  releaseTimer = null;
  if (held) {
    usePushToTalk.setState({ held: true, open: true });
    if (!state.open) gateListener?.();
  } else {
    usePushToTalk.setState({ held: false });
    if (binding.releaseDelay > 0)
      releaseTimer = setTimeout(close, binding.releaseDelay);
    else close();
  }
  keyListener?.(held);
}

function close(): void {
  releaseTimer = null;
  const state = usePushToTalk.getState();
  if (state.held || !state.open) return;
  usePushToTalk.setState({ open: false });
  gateListener?.();
}

/** The hold-to-talk button of a touch screen, held like the key. It works
 * without a key, too: a phone has none to bind. */
export function holdToTalk(down: boolean): void {
  setHeld("touch", down);
}

function typingInto(target: EventTarget | null): boolean {
  if (typeof HTMLElement === "undefined" || !(target instanceof HTMLElement))
    return false;
  return (
    target.isContentEditable ||
    target instanceof HTMLTextAreaElement ||
    (target instanceof HTMLInputElement &&
      !["checkbox", "radio", "range", "button", "submit"].includes(target.type))
  );
}

/** A binding that writes into the field it goes to is the user's text
 * there, not push-to-talk. */
function typingHere(binding: KeyBinding, target: EventTarget | null): boolean {
  return typingInto(target) && bindingTypes(binding);
}

/** The binding while this page has the focus: held while its key is down
 * with its modifiers, released as soon as its key comes up. */
function listenInPage(key: string): () => void {
  const binding = parseBinding(key);
  if (typeof window === "undefined" || !binding) return () => {};
  // The bound key does nothing else: Space would otherwise click a focused
  // button on every release, Tab move the focus, arrows scroll.
  const onKeyDown = (event: KeyboardEvent) => {
    if (
      !holdsPushToTalk(binding, keyPress(event)) ||
      typingHere(binding, event.target)
    )
      return;
    event.preventDefault();
    setHeld("page", true);
  };
  const onKeyUp = (event: KeyboardEvent) => {
    if (event.code !== binding.code) return;
    if (!typingHere(binding, event.target)) event.preventDefault();
    setHeld("page", false);
  };
  const onMouse = (down: boolean) => (event: MouseEvent) => {
    const press = mousePress(event);
    if (press?.code !== binding.code) return;
    if (down && !holdsPushToTalk(binding, press)) return;
    // The side buttons would otherwise go back and forward in history.
    event.preventDefault();
    setHeld("page", down);
  };
  const onMouseDown = onMouse(true);
  const onMouseUp = onMouse(false);
  const onBlur = () => setHeld("page", false);
  const onVisibility = () => {
    if (document.visibilityState === "hidden") setHeld("page", false);
  };
  window.addEventListener("keydown", onKeyDown, true);
  window.addEventListener("keyup", onKeyUp, true);
  window.addEventListener("mousedown", onMouseDown, true);
  window.addEventListener("mouseup", onMouseUp, true);
  window.addEventListener("blur", onBlur);
  document.addEventListener("visibilitychange", onVisibility);
  return () => {
    window.removeEventListener("keydown", onKeyDown, true);
    window.removeEventListener("keyup", onKeyUp, true);
    window.removeEventListener("mousedown", onMouseDown, true);
    window.removeEventListener("mouseup", onMouseUp, true);
    window.removeEventListener("blur", onBlur);
    document.removeEventListener("visibilitychange", onVisibility);
  };
}

/** Tests: back to no binding, without telling the session. */
export function resetPushToTalkForTests(): void {
  gateListener = null;
  keyListener = null;
  end();
}
