// A voice message in the chat (GEL-309): play, waveform, length and the
// download. What plays, and where, is in messages/voicePlayer.ts.

import { useMemo, type KeyboardEvent, type ReactNode } from "react";

import { attachmentDownloadUrl } from "../messages/api.ts";
import { isPendingId } from "../servers/pendingId.ts";
import type { Attachment, Voice } from "../messages/types.ts";
import {
  clock,
  decodeWaveform,
  voiceExcerpt,
  voiceLength,
} from "../messages/voiceMessage.ts";
import {
  pauseVoice,
  playVoice,
  seekVoice,
  useVoicePlayer,
} from "../messages/voicePlayer.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { useDownload } from "./download.ts";
import { CheckIcon, DownloadIcon, PauseIcon, PlayIcon } from "./Icons.tsx";
import { Waveform } from "./Waveform.tsx";
import "./voiceMessage.css";

const STEP_MS = 5_000;

export function VoiceMessage({
  attachment,
  voice,
  upload,
  unplayable,
}: {
  attachment: Attachment;
  voice: Voice;
  /** Where its upload stands; nothing once it is sent. */
  upload: ReactNode;
  /** In its place where the browser fails to play it. */
  unplayable: ReactNode;
}) {
  const t = useT(chat);
  const { id } = attachment;
  const playing = useVoicePlayer((state) => state.playing === id);
  const position = useVoicePlayer((state) => state.positions[id] ?? 0);
  const failed = useVoicePlayer((state) => id in state.failed);
  const levels = useMemo(() => decodeWaveform(voice.waveform), [voice]);
  const download = useDownload();
  if (failed) return unplayable;
  const pending = isPendingId(id);
  const seek = (ms: number) =>
    seekVoice(id, Math.min(voice.duration_ms, Math.max(0, ms)));
  const onKeyDown = (event: KeyboardEvent) => {
    const to = {
      ArrowLeft: position - STEP_MS,
      ArrowRight: position + STEP_MS,
      Home: 0,
      End: voice.duration_ms,
    }[event.key];
    if (to === undefined) return;
    // Not also the list's own arrow keys (messageListKeys.ts).
    event.preventDefault();
    seek(to);
  };
  const seconds = position / 1000;
  return (
    <div
      role="group"
      aria-label={voiceExcerpt(voice.duration_ms)}
      className="lr-voice-message"
    >
      <button
        type="button"
        className="lr-voice-play"
        disabled={pending}
        aria-label={t(playing ? "voiceMessage.pause" : "voiceMessage.play")}
        title={t(playing ? "voiceMessage.pause" : "voiceMessage.play")}
        onClick={() => (playing ? pauseVoice() : void playVoice(id))}
      >
        {playing ? <PauseIcon size={18} /> : <PlayIcon size={18} />}
      </button>
      {/* Before the slider, which keeps the arrow keys that move between
          the controls of a message; drawn at the end. */}
      {pending ? null : (
        <a
          className="lr-voice-download"
          href={attachmentDownloadUrl(id)}
          download={attachment.filename}
          aria-label={t("attachment.download")}
          title={t("attachment.download")}
          {...download.link}
        >
          {download.started ? (
            <CheckIcon size={16} />
          ) : (
            <DownloadIcon size={16} />
          )}
        </a>
      )}
      {pending ? (
        <span className="lr-voice-track">
          <Waveform levels={levels} />
        </span>
      ) : (
        <span
          role="slider"
          tabIndex={0}
          className="lr-voice-track"
          aria-label={t("voiceMessage.position")}
          aria-valuemin={0}
          aria-valuemax={Math.round(voice.duration_ms / 1000)}
          aria-valuenow={Math.round(seconds)}
          aria-valuetext={clock(seconds)}
          onKeyDown={onKeyDown}
          onClick={(event) => {
            const box = event.currentTarget.getBoundingClientRect();
            const share = (event.clientX - box.left) / box.width;
            seek(share * voice.duration_ms);
          }}
        >
          <Waveform
            levels={levels}
            played={Math.min(1, position / voice.duration_ms)}
          />
        </span>
      )}
      <span className="lr-voice-time">
        {playing || position > 0
          ? clock(seconds)
          : voiceLength(voice.duration_ms)}
      </span>
      <span className="sr-only" role="status">
        {download.started ? t("attachment.downloadStarted") : ""}
      </span>
      {upload}
    </div>
  );
}
