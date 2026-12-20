// What the call bar says beyond its controls: the one notice it shows about
// the own Live's sound, and what a screen reader hears when the call
// changes. Which of its two arrows has the call settings open, and whether
// the Live button has its menu or its list of watchers open.

import { create } from "zustand";

import { translate } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { liveCarriesCall } from "./localSourceAudio.ts";
import type { VoiceState } from "./session.ts";

/** The arrow the call settings open from, and the field they start on: the
 * microphone's or the headset's. */
export type CallSettingsTarget = "microphone" | "speaker";

export const useCallSettings = create<{
  open: CallSettingsTarget | null;
  /** Opened from the keyboard: the first field takes the focus and shows
   * its ring. Opened with the pointer the panel takes it, without a ring,
   * as the desktop app's does (GEL-515). */
  keyboard: boolean;
}>(() => ({ open: null, keyboard: false }));

export function openCallSettings(
  target: CallSettingsTarget | null,
  keyboard = false,
): void {
  useCallSettings.setState({ open: target, keyboard });
}

/** What the Live button has open: the menu to go live from, or, while live,
 * the list of watchers. A value for the other state opens nothing. */
export type LivePanel = "menu" | "watchers";

export const useLivePanel = create<{ open: LivePanel | null }>(() => ({
  open: null,
}));

export function openLivePanel(open: LivePanel | null): void {
  useLivePanel.setState({ open });
}

/** Whether a click came from the keyboard (Enter or Space on a button),
 * not a pointer. */
export function fromKeyboard(event: { detail: number }): boolean {
  return event.detail === 0;
}

export type NoticeContext = {
  /** In a call, with the sound of a Live switched on. */
  sharesSound: boolean;
};

/** The notice of a Live that sends the call's own sound, the one with
 * something to do about it ("Ton ausschalten"). */
export const CARRIES_CALL = "carries-call";

/** What the dock may have to say about the own Live's sound, most
 * important first. It shows one at a time; each is about a Live that
 * runs, never a warning ahead of one. */
export function dockNotices(
  voice: Pick<VoiceState, "sourceAudio" | "localScreen">,
  context: NoticeContext,
): { id: string; key: string; text: string }[] {
  const sound = voice.sourceAudio.s;
  const notices: { id: string; text: string | null }[] = [
    {
      id: CARRIES_CALL,
      text: liveCarriesCall(voice)
        ? translate(texts, "notice.soundCarriesCall")
        : null,
    },
    {
      id: "unavailable",
      text:
        sound === "unavailable"
          ? translate(texts, "notice.soundUnavailable")
          : null,
    },
    {
      id: "unsupported",
      text:
        sound === "unsupported"
          ? translate(texts, "notice.soundUnsupported")
          : null,
    },
    {
      id: "ended",
      text: sound === "ended" ? translate(texts, "notice.soundEnded") : null,
    },
    {
      // A browser hands sound over in its picker only: a Live that started
      // without it stays without it.
      id: "next-share",
      text:
        context.sharesSound && voice.localScreen && sound === "off"
          ? translate(texts, "notice.soundNextLive")
          : null,
    },
  ];
  return notices.flatMap(({ id, text }) =>
    text ? [{ id, key: `${id}:${text}`, text }] : [],
  );
}

export type CallMoment = Pick<
  VoiceState,
  "status" | "connection" | "channelName"
>;

/** What a screen reader hears when the call moves on from `before`, if
 * anything. */
export function callAnnouncement(
  before: CallMoment,
  now: CallMoment,
): string | null {
  if (now.connection === "failed")
    return before.connection === "failed"
      ? null
      : translate(texts, "announce.lost");
  if (now.status === "idle")
    return before.status === "joined"
      ? translate(texts, "announce.disconnected")
      : null;
  if (now.connection === "connected") {
    if (before.connection === "reconnecting")
      return translate(texts, "announce.restored");
    return before.connection !== "connected" ||
      before.channelName !== now.channelName
      ? now.channelName
        ? translate(texts, "announce.connectedTo", { channel: now.channelName })
        : translate(texts, "announce.connectedToVoice")
      : null;
  }
  if (now.connection === "reconnecting" && before.connection !== "reconnecting")
    return translate(texts, "announce.reconnecting");
  return null;
}
