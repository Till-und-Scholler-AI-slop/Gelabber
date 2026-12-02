// Whether the floating view shows (GEL-147), decided in the shell: in a
// call, with a Live that plays here or the own Live, on any page but the
// call's. The view itself loads with the voice room's tiles.

import { useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";

import { useSession } from "../auth/session.ts";
import { lazyPart } from "../components/lazyPart.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { useServer } from "../servers/queries.ts";
import {
  floatingLiveOf,
  floatingLives,
  reopenFloatingLive,
  useFloatingLive,
} from "./floatingLive.ts";
import { EMPTY_LIVE_PEOPLE, useVoiceRoster } from "./roster.ts";
import { choicesFor, useStageChoices } from "./stageView.ts";
import { useVoice } from "./voiceStore.ts";

const FloatingLivePart = lazyPart(
  () => import("./FloatingLive.tsx").then((module) => module.FloatingLive),
  () => translate(texts, "error.roomLoadFailed"),
);

export function FloatingLiveHost({
  shownChannel,
}: {
  /** The channel whose page is on screen, or null. */
  shownChannel: string | null;
}) {
  const t = useT(texts);
  const navigate = useNavigate();
  const user = useSession((state) => state.user);
  const voice = useVoice();
  const call =
    voice.status === "joined" && voice.serverId && voice.channelId
      ? { serverId: voice.serverId, channelId: voice.channelId }
      : null;
  const livePeople = useVoiceRoster((state) =>
    call
      ? (state.live[call.serverId]?.[call.channelId] ?? EMPTY_LIVE_PEOPLE)
      : EMPTY_LIVE_PEOPLE,
  );
  const pinned = useStageChoices((state) =>
    call
      ? choicesFor(state, `${call.serverId}/${call.channelId}`).pinned
      : null,
  );
  const closed = useFloatingLive((state) => state.closed);
  const { data: server } = useServer(call?.serverId);

  const onCallPage = call !== null && shownChannel === call.channelId;
  const lives = floatingLives(voice, user?.id, Object.keys(livePeople));
  const live = floatingLiveOf(lives, pinned);
  // "Schließen" lasts until that Live ends or the call's page was shown.
  const closedOver =
    closed !== null &&
    (onCallPage || !lives.some((candidate) => candidate.owner === closed));
  useEffect(() => {
    if (closedOver) reopenFloatingLive();
  }, [closedOver]);

  if (!call || !live || onCallPage || live.owner === closed) return null;
  const member = server?.members.find(
    (candidate) => candidate.user_id === live.owner,
  );
  const name = live.own
    ? t("people.you", {
        name: member?.name ?? user?.name ?? t("names.you"),
      })
    : (member?.name ?? t("people.member"));
  return (
    <FloatingLivePart.Component
      live={live}
      name={name}
      onBack={() =>
        void navigate({ to: "/s/$serverId/c/$channelId", params: call })
      }
      // A chunk that does not load leaves the sound as it was; the call's
      // page says what failed.
      failedFrame={() => null}
    />
  );
}
