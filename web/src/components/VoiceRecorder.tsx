// The voice messages of the composer (GEL-309): the microphone button, and
// the bar in place of the field while one is recorded. A click records until
// "Senden" or "Verwerfen"; a finger holds the button and sends by letting go.
// Keyed by its channel: leaving the conversation drops the recording.

import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  useSyncExternalStore,
  type KeyboardEvent,
  type RefObject,
} from "react";

import { translate, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { voice as voiceTexts } from "../i18n/catalogs/voice.ts";
import type { ReplyTarget } from "../messages/drafts.ts";
import { useSendMessage } from "../messages/queries.ts";
import { setReplyTarget } from "../messages/replyTarget.ts";
import type { MessageAuthor } from "../messages/types.ts";
import { clock } from "../messages/voiceMessage.ts";
import { pauseVoice } from "../messages/voicePlayer.ts";
import {
  canRecordVoice,
  createVoiceRecorder,
  type RecorderState,
} from "../messages/voiceRecorder.ts";
import { useVoice } from "../voice/voiceStore.ts";
import { MicIcon, SendIcon, TrashIcon } from "./Icons.tsx";
import { notifyError } from "./toasts.ts";
import { useHoldToRecord } from "./useHoldToRecord.ts";
import { Waveform } from "./Waveform.tsx";
import "./voiceMessage.css";

const HINT_MS = 4_000;
/** Less than this was no message: the finger let go at once. */
const SHORTEST_MS = 300;
const LEVEL_MS = 100;
const SILENCE: readonly number[] = Array.from({ length: 50 }, () => 0);

function reportFailure(error: unknown): void {
  const name = error instanceof DOMException ? error.name : "";
  notifyError(
    new Error(
      name === "NotAllowedError" || name === "SecurityError"
        ? translate(voiceTexts, "mic.blocked")
        : [
              "NotFoundError",
              "OverconstrainedError",
              "NotReadableError",
              "AbortError",
            ].includes(name)
          ? translate(voiceTexts, "mic.notFound")
          : translate(chat, "voiceMessage.failed"),
    ),
  );
}

export function VoiceRecorder({
  channelId,
  author,
  offered,
  replyTo,
  field,
  onSent,
}: {
  channelId: string;
  author: MessageAuthor;
  /** Nothing is written or attached: a voice message stands alone. */
  offered: boolean;
  replyTo: ReplyTarget | undefined;
  /** The composer's field, which gets the keyboard back. */
  field: RefObject<HTMLTextAreaElement | null>;
  onSent: () => void;
}) {
  const t = useT(chat);
  const tVoice = useT(voiceTexts);
  const [able] = useState(canRecordVoice);
  const [recorder] = useState(() => createVoiceRecorder(reportFailure));
  const state = useSyncExternalStore(
    recorder.subscribe,
    recorder.getState,
    recorder.getState,
  );
  const inCall = useVoice((call) => call.status === "joined");
  const send = useSendMessage(channelId, author);
  const [hint, setHint] = useState<{ text: string } | null>(null);
  const sendButton = useRef<HTMLButtonElement>(null);

  useEffect(() => () => recorder.discard(), [recorder]);
  useEffect(() => {
    if (!inCall) return;
    if (recorder.getState().phase === "opening") recorder.discard();
    else recorder.stop("call");
  }, [inCall, recorder]);
  useEffect(() => {
    if (!hint) return;
    const timer = setTimeout(() => setHint(null), HINT_MS);
    return () => clearTimeout(timer);
  }, [hint]);

  const start = () => {
    setHint(null);
    // It would be heard in the recording.
    pauseVoice();
    void recorder.start();
  };
  const submit = () => {
    const file = recorder.take();
    if (!file) return;
    setReplyTarget(channelId, null);
    onSent();
    file.then(
      (recorded) => send.mutate({ content: "", files: [recorded], replyTo }),
      reportFailure,
    );
  };
  const askToHold = () => setHint({ text: t("voiceMessage.holdHint") });

  const { hold, drop, props } = useHoldToRecord({
    disabled: inCall,
    onHold: start,
    onRelease: (away) => {
      const now = recorder.getState();
      const tooShort =
        now.phase === "opening" ||
        (now.phase === "recording" &&
          performance.now() - now.since < SHORTEST_MS);
      if (!away && !tooShort) return submit();
      recorder.discard();
      if (!away) askToHold();
    },
    onCancel: () => {
      if (recorder.getState().phase === "opening") askToHold();
      recorder.discard();
    },
    onTap: askToHold,
  });
  const held = hold !== "none";

  // The browser asks for the microphone. The finger goes there, and the page
  // may never hear that it let go of the button.
  const asked = useEffectEvent(() => {
    drop();
    recorder.discard();
    askToHold();
  });
  const openingHeld = held && state.phase === "opening";
  useEffect(() => {
    if (!openingHeld) return;
    const onBlur = () => asked();
    window.addEventListener("blur", onBlur);
    return () => window.removeEventListener("blur", onBlur);
  }, [openingHeld]);

  const active = state.phase !== "idle";
  const bar = active && !held;
  useEffect(() => {
    if (!bar) return;
    const writing = field.current;
    sendButton.current?.focus();
    return () => {
      // Not away from where the user has gone meanwhile.
      if (document.activeElement === document.body) writing?.focus();
    };
  }, [bar, field]);

  if (!able) return null;
  const stopped =
    state.phase !== "stopped"
      ? null
      : state.why === "limit"
        ? t("voiceMessage.limit")
        : state.why === "call"
          ? t("voiceMessage.inCall")
          : tVoice("mic.notFound");
  const note =
    hold === "away"
      ? t("voiceMessage.releaseHint")
      : (stopped ?? (held ? t("voiceMessage.slideHint") : null));
  return (
    <>
      <span className="sr-only" role="status">
        {hint?.text ??
          note ??
          (state.phase === "recording" ? t("voiceMessage.recording") : "")}
      </span>
      {active ? (
        <div
          role="group"
          aria-label={t("voiceMessage.record")}
          tabIndex={-1}
          className={`lr-voice-bar${hold === "away" ? " is-away" : ""}`}
          onKeyDown={(event: KeyboardEvent) => {
            // Enter still down from the microphone button is no "Senden".
            if (event.repeat && event.key === "Enter") event.preventDefault();
            if (event.key !== "Escape") return;
            event.preventDefault();
            event.stopPropagation();
            recorder.discard();
          }}
        >
          {held ? null : (
            <button
              type="button"
              className="lr-composer-icon"
              aria-label={t("voiceMessage.discard")}
              title={t("voiceMessage.discard")}
              onClick={recorder.discard}
            >
              <TrashIcon size={18} />
            </button>
          )}
          <Recording state={state} />
          {note ? <p className="lr-voice-note">{note}</p> : null}
          {held ? null : (
            <button
              ref={sendButton}
              type="button"
              className="lr-composer-send"
              aria-label={t("composer.send")}
              title={t("composer.send")}
              // There is nothing to send yet; it keeps the keyboard.
              aria-disabled={state.phase === "opening" ? "true" : undefined}
              onClick={submit}
            >
              <SendIcon size={17} />
            </button>
          )}
        </div>
      ) : null}
      {held || (offered && !active) ? (
        <button
          type="button"
          className="lr-composer-icon lr-voice-button"
          aria-label={t("voiceMessage.record")}
          title={inCall ? t("voiceMessage.inCall") : t("voiceMessage.record")}
          // Focusable while off, so the reason can be read.
          aria-disabled={inCall ? "true" : undefined}
          aria-description={inCall ? t("voiceMessage.inCall") : undefined}
          onClick={() =>
            inCall ? setHint({ text: t("voiceMessage.inCall") }) : start()
          }
          {...props}
        >
          {hold === "away" ? <TrashIcon size={18} /> : <MicIcon size={18} />}
        </button>
      ) : null}
      {hint && offered && !active ? (
        <span className="lr-voice-hint" aria-hidden="true">
          {hint.text}
        </span>
      ) : null}
    </>
  );
}

/** The red dot, the running time and what the microphone hears. */
function Recording({ state }: { state: RecorderState }) {
  const [live, setLive] = useState({ ms: 0, levels: SILENCE });
  useEffect(() => {
    if (state.phase !== "recording") return;
    const { since, level } = state;
    const timer = setInterval(
      () =>
        setLive(({ levels }) => ({
          ms: performance.now() - since,
          levels: [...levels.slice(1), level()],
        })),
      LEVEL_MS,
    );
    return () => clearInterval(timer);
  }, [state]);
  return (
    <>
      <span
        className={`lr-voice-dot${state.phase === "recording" ? " is-on" : ""}`}
        aria-hidden="true"
      />
      <span className="lr-voice-time" role="timer">
        {clock((state.phase === "stopped" ? state.ms : live.ms) / 1000)}
      </span>
      {state.phase === "stopped" ? null : <Waveform levels={live.levels} />}
    </>
  );
}
