// Whether the floating view shows (GEL-147), decided in the shell: in a
// call, with a Live of someone else that plays here, on any page but the
// call's, unless the viewer hid it for that Live, turned it off in the
// voice settings or has that Live in a window of its own (popout.ts). The
// view itself loads with the voice room's tiles. A Live that ends in the
// view says so in a quiet toast.

import { useNavigate } from "@tanstack/react-router";
import { useEffect, useRef, useSyncExternalStore } from "react";

import { useSession } from "../auth/session.ts";
import { notify } from "../components/toasts.ts";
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
import { isPoppedOut, usePopout } from "./popout.ts";
import { EMPTY_LIVE_PEOPLE, useVoiceRoster } from "./roster.ts";
import { useMediaSettings } from "./settings.ts";
import { choicesFor, useStageChoices } from "./stageView.ts";
import { useVoice, type VoiceState } from "./voiceStore.ts";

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
  const popout = usePopout((state) => state.open);
  const narrow = useNarrow();
  const { data: server } = useServer(call?.serverId);

  const onCallPage = call !== null && shownChannel === call.channelId;
  const lives = floatingLives(voice, user?.id, Object.keys(livePeople));
  const here = lives.filter(
    ({ owner }) => !isPoppedOut(popout, { userId: owner, kind: "s" }),
  );
  const live = floatingLiveOf(here, pinned, chosen);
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

  const shown =
    call && live && !onCallPage && enabled && hidden === null ? live : null;
  const nameOf = (owner: string) =>
    server?.members.find((candidate) => candidate.user_id === owner)?.name ??
    t("people.member");
  useEndNotice({
    call: call ? `${call.serverId}/${call.channelId}` : null,
    owner: shown?.owner ?? null,
    name: shown ? nameOf(shown.owner) : "",
    watched: lives,
    participants: voice.participants,
  });

  if (!call || !shown) return null;
  const name = nameOf(shown.owner);
  const step = (by: 1 | -1) =>
    chooseFloatingLive(steppedLive(here, shown.owner, by));
  return (
    <FloatingLivePart.Component
      live={shown}
      name={name}
      // The channel's name now, as the server list shows it after a
      // rename; the one it had at the join until the server loads.
      channel={
        server?.channels.find((candidate) => candidate.id === call.channelId)
          ?.name ??
        (voice.channelName || null)
      }
      position={{
        index: here.indexOf(shown) + 1,
        total: here.length,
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

/** How long after a Live left the view its end still counts as the
 * view's: the call can say that it stopped playing before it says that
 * it ended. */
const END_GRACE_MS = 1000;

type Shown = { call: string; owner: string; name: string };

/**
 * A Live that ends while the view shows it does not just vanish: a quiet
 * toast says so. Not when the viewer hid it, went back to the call or left
 * it, nor when it stopped playing here and still runs.
 */
function useEndNotice({
  call,
  owner,
  name,
  watched,
  participants,
}: {
  call: string | null;
  owner: string | null;
  name: string;
  /** The Lives that play here. */
  watched: readonly { owner: string }[];
  participants: VoiceState["participants"];
}): void {
  const t = useT(texts);
  const last = useRef<Shown | null>(null);
  const gone = useRef<{ shown: Shown; at: number } | null>(null);
  useEffect(() => {
    const was = last.current;
    last.current = call && owner ? { call, owner, name } : null;
    if (
      was &&
      was.owner !== owner &&
      was.call === call &&
      !watched.some((live) => live.owner === was.owner)
    )
      gone.current = { shown: was, at: Date.now() };
    const ended = gone.current;
    if (!ended) return;
    if (
      ended.shown.call !== call ||
      ended.shown.owner === owner ||
      Date.now() - ended.at > END_GRACE_MS
    ) {
      gone.current = null;
      return;
    }
    if (participants[ended.shown.owner]?.pubs.includes("s")) return;
    gone.current = null;
    notify(t("float.ended", { name: ended.shown.name }));
  }, [call, owner, name, watched, participants, t]);
}
