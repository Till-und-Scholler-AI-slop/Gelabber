// Whether the floating view shows (GEL-147), decided in the shell: in a
// call, with a Live of someone else that plays here, on any page but the
// call's, unless the viewer hid it for that Live or turned it off in the
// voice settings. The view itself loads with the voice room's tiles.

import { useNavigate } from "@tanstack/react-router";
import { useEffect, useSyncExternalStore } from "react";

import { useSession } from "../auth/session.ts";
import { useT } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { useServer } from "../servers/queries.ts";
import {
  chooseFloatingLive,
  floatingLiveOf,
  floatingLives,
  showFloatingLive,
  steppedLive,
  useFloatingLive,
} from "./floatingLive.ts";
import { FloatingLivePart } from "./floatingLivePart.ts";
import { EMPTY_LIVE_PEOPLE, useVoiceRoster } from "./roster.ts";
import { useMediaSettings } from "./settings.ts";
import { choicesFor, useStageChoices } from "./stageView.ts";
import { useVoice } from "./voiceStore.ts";

/** The narrow layout (index.css): the view docks under the header. */
const NARROW = "(max-width: 800px)";

function subscribeNarrow(change: () => void): () => void {
  const query = window.matchMedia(NARROW);
  query.addEventListener("change", change);
  return () => query.removeEventListener("change", change);
}

function useNarrow(): boolean {
  return useSyncExternalStore(
    subscribeNarrow,
    () => window.matchMedia(NARROW).matches,
  );
}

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
  const hidden = useFloatingLive((state) => state.hidden);
  const chosen = useFloatingLive((state) => state.chosen);
  const enabled = useMediaSettings((state) => state.liveFloat);
  const narrow = useNarrow();
  const { data: server } = useServer(call?.serverId);

  const onCallPage = call !== null && shownChannel === call.channelId;
  const lives = floatingLives(voice, user?.id, Object.keys(livePeople));
  const live = floatingLiveOf(lives, pinned, chosen);
  // "Ausblenden" lasts until that Live ends; a choice made in the view
  // until the chosen Live ends. Both go with the call.
  const hiddenOver =
    hidden !== null && !lives.some((candidate) => candidate.owner === hidden);
  const chosenOver =
    chosen !== null && !lives.some((candidate) => candidate.owner === chosen);
  useEffect(() => {
    if (hiddenOver) showFloatingLive();
  }, [hiddenOver]);
  useEffect(() => {
    if (chosenOver) chooseFloatingLive(null);
  }, [chosenOver]);

  if (!call || !live || onCallPage || !enabled || hidden !== null) return null;
  const member = server?.members.find(
    (candidate) => candidate.user_id === live.owner,
  );
  const name = member?.name ?? t("people.member");
  const step = (by: 1 | -1) =>
    chooseFloatingLive(steppedLive(lives, live.owner, by));
  return (
    <FloatingLivePart.Component
      live={live}
      name={name}
      position={{
        index: lives.indexOf(live) + 1,
        total: lives.length,
      }}
      docked={narrow}
      onStep={step}
      onBack={() =>
        void navigate({ to: "/s/$serverId/c/$channelId", params: call })
      }
      // A chunk that does not load leaves the sound as it was; the call's
      // page says what failed.
      failedFrame={() => null}
    />
  );
}
