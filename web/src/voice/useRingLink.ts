// A voice channel's address with `#ring` (GEL-202), or a conversation's with
// a call (GEL-322): where a tap on the push of a ring leads, from the service
// worker (public/sw.js) or a notification the browser shows itself.

import { useLocation, useNavigate } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";

import { useBlocks } from "../blocks/queries.ts";
import { answerCall } from "../dms/api.ts";
import { isDmTopic, RING_FRAGMENT } from "../messages/notify.ts";
import { answerRing } from "../servers/api.ts";
import { joinCall } from "./joinChannel.ts";
import { useVoiceRoster } from "./roster.ts";

/**
 * On the page of the voice channel, or of the conversation, which is its own
 * `serverId`: an address that answers a ring drops
 * the fragment, then joins the call if the server knows the ring. Anyone can
 * send such an address, and without a ring it opens the page and no more.
 * The join waits until this client knows who is in a call and whom the user
 * blocks, which a join asks about (joinChannel.ts).
 */
export function useRingLink(
  serverId: string,
  channelId: string,
  channelName: string,
): void {
  const linked = useLocation({
    select: (l) =>
      l.hash === RING_FRAGMENT ? `${l.pathname}${l.searchStr}` : null,
  });
  const navigate = useNavigate();
  /** The answer whose call is to be joined, a new one for each tap. */
  const [answered, setAnswered] = useState<{ channelId: string } | null>(null);
  const joined = useRef<typeof answered>(null);
  const rosterKnown = useVoiceRoster((s) => s.byServer[serverId] !== undefined);
  const blocksKnown = useBlocks().isFetched;

  useEffect(() => {
    if (linked === null) return;
    void navigate({ href: linked, replace: true, resetScroll: false });
    const answer = isDmTopic(serverId, channelId)
      ? answerCall(channelId, true).catch(() => false)
      : answerRing(channelId);
    void answer.then((open) => {
      if (open) setAnswered({ channelId });
    });
  }, [linked, serverId, channelId, navigate]);

  useEffect(() => {
    if (!rosterKnown || !blocksKnown || joined.current === answered) return;
    joined.current = answered;
    if (answered?.channelId === channelId)
      joinCall({ serverId, channelId, channelName });
  }, [answered, rosterKnown, blocksKnown, serverId, channelId, channelName]);
}
