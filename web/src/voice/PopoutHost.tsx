// The window of popout.ts as the app shell keeps it: it outlives the stage,
// so the picture stays out while the viewer browses other channels, and it
// closes with its picture, the call and the session.

import { useEffect, useRef } from "react";
import { createPortal } from "react-dom";

import { CollapseIcon } from "../components/Icons.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { useCallPlace } from "./callPlace.ts";
import { play, popIn, usePopout, usePopoutOver } from "./popout.ts";
import { useVoice } from "./voiceStore.ts";
import { usePictureWakeLock } from "./wakeLock.ts";
import "./popout.css";

export function PopoutHost() {
  const t = useT(texts);
  const open = usePopout((state) => state.open);
  const over = usePopoutOver();
  const stream = useVoice((voice) =>
    open ? (voice.remote[open.userId]?.[open.kind] ?? null) : null,
  );
  const serverId = useVoice((voice) => voice.serverId);
  const channelId = useVoice((voice) => voice.channelId);
  const server = useCallPlace(open ? serverId : null, channelId);
  useEffect(() => {
    if (over) popIn();
  }, [over]);
  // Signing out takes the shell away, and the window with it.
  useEffect(() => popIn, []);
  const surface = open?.surface;
  useEffect(() => surface?.show(stream), [surface, stream]);

  if (!open?.surface.page || over) return null;
  const name =
    server?.members.find((member) => member.user_id === open.userId)?.name ??
    t("people.member");
  return (
    <PopoutPage
      page={open.surface.page}
      stream={stream}
      label={open.kind === "s" ? t("room.liveTile", { name }) : name}
    />
  );
}

function PopoutPage({
  page,
  stream,
  label,
}: {
  page: Window;
  stream: MediaStream | null;
  label: string;
}) {
  const t = useT(texts);
  const video = useRef<HTMLVideoElement>(null);
  // The window's own lock: the tab behind it may be hidden.
  const playing = usePictureWakeLock(stream, true, page);
  useEffect(() => {
    if (video.current) play(video.current, stream);
  }, [stream]);
  return createPortal(
    <main className="voice-popout">
      <title>{`${label} – Gelabber`}</title>
      <video ref={video} aria-label={label} playsInline muted {...playing} />
      <p className="voice-popout-name">{label}</p>
      <button type="button" className="voice-popout-back" onClick={popIn}>
        <CollapseIcon size={16} />
        {t("tile.popIn")}
      </button>
    </main>,
    page.document.body,
  );
}
