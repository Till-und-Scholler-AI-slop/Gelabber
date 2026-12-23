import { useEffect } from "react";

import { isStoredAvatar } from "../auth/avatarUrl.ts";
import { useT } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { isDmTopic } from "../messages/notify.ts";
import {
  hidesContent,
  useNotificationPrivacy,
} from "../messages/notificationPrivacy.ts";
import { APP_ICON, pictureData } from "../pwa/notifications.ts";
import { useCallPlace } from "./callPlace.ts";
import { useVoice } from "./voiceStore.ts";

const SERVER_ICON = /^\/api\/server-icons\/[\w./-]+$/;

/**
 * What the system's media controls say about the running call: the voice
 * channel and its server, or the conversation, with the picture (GEL-350).
 * They show on a locked screen, so with the notifications' content hidden,
 * or while that is not known, they say only that a call runs. Mute and
 * hang-up are the session's (`bindMediaSession` in session.ts).
 */
export function useCallMediaMetadata(): void {
  const t = useT(texts);
  const joined = useVoice((s) => s.status === "joined");
  const serverId = useVoice((s) => (joined ? s.serverId : null));
  const channelId = useVoice((s) => (joined ? s.channelId : null));
  const channelName = useVoice((s) => s.channelName);
  const place = useCallPlace(serverId, channelId);
  const { data, error } = useNotificationPrivacy();
  const hidden = hidesContent({ data, error, isInvalidated: false });
  const general = t("call.inGelabber");
  const channel =
    place?.channels.find((candidate) => candidate.id === channelId)?.name ??
    channelName ??
    general;
  const conversation =
    serverId !== null && channelId !== null && isDmTopic(serverId, channelId);
  const title = hidden ? general : channel;
  const artist = hidden || conversation ? "" : (place?.name ?? "");
  const picture = hidden ? null : (place?.icon_url ?? null);

  useEffect(() => {
    const media = navigator.mediaSession as MediaSession | undefined;
    if (!joined || !media || typeof MediaMetadata === "undefined") return;
    let current = true;
    const show = (src: string) => {
      media.metadata = new MediaMetadata({ title, artist, artwork: [{ src }] });
    };
    show(APP_ICON);
    if (picture && (isStoredAvatar(picture) || SERVER_ICON.test(picture)))
      void pictureData(picture).then((src) => {
        if (current && src) show(src);
      });
    return () => {
      current = false;
      media.metadata = null;
    };
  }, [joined, title, artist, picture]);
}
