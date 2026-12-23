// The call of a direct message or a group on its page (GEL-322). Outside the
// call the page is its messages, with "Anrufen" in the header, and "Anruf
// läuft" with "Beitreten" under it while others are in the call. In the call
// it is laid out like a voice channel's page: the stage, and the messages
// beside it, or in its place where there is no room for both.

import type { ReactNode } from "react";

import { PhoneIcon } from "../components/Icons.tsx";
import { SkeletonRows } from "../components/ui/Skeleton.tsx";
import { VoiceChatFrame } from "../components/VoiceChat.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { useMessageJump } from "../messages/messageJump.ts";
import { useSearchRequest } from "../messages/searchRequest.ts";
import { useConversationPlace } from "../voice/callPlace.ts";
import { joinCall } from "../voice/joinChannel.ts";
import { EMPTY_OCCUPANCY, useVoiceRoster } from "../voice/roster.ts";
import { useRingLink } from "../voice/useRingLink.ts";
import { VoiceRoomPart } from "../voice/voiceRoomPart.ts";
import { useVoice } from "../voice/voiceStore.ts";
import type { Conversation } from "./types.ts";

/** What the message pane of the page gets from here. */
export type PaneFrame = {
  title: ReactNode;
  actions: ReactNode;
  notice: ReactNode;
};

export function ConversationCall({
  conversation,
  name,
  title,
  actions,
  pane,
}: {
  conversation: Conversation;
  /** As the user sees it. */
  name: string;
  /** What the page's header starts and ends with. */
  title: ReactNode;
  actions: ReactNode;
  pane: (frame: PaneFrame) => ReactNode;
}) {
  const { id } = conversation;
  const place = useConversationPlace(conversation);
  const inside = useVoice(
    (state) => state.status === "joined" && state.channelId === id,
  );
  const jumpWanted = useMessageJump((state) => state.jump?.channelId === id);
  const searchWanted = useSearchRequest(
    (state) => state.request?.channelId === id,
  );
  useRingLink(id, id, name);
  if (!inside || !place)
    return (
      <div className="lr-channel-content flex min-w-0 flex-1 flex-col overflow-hidden">
        <div className="relative min-h-0 flex-1">
          <div
            data-testid="message-pane"
            className="absolute inset-0 flex min-h-0 flex-col"
          >
            {pane({
              title,
              actions: (
                <>
                  <CallButton conversation={conversation} name={name} />
                  {actions}
                </>
              ),
              notice: <RunningCall id={id} name={name} />,
            })}
          </div>
        </div>
      </div>
    );
  return (
    <VoiceChatFrame
      conversation
      channelId={id}
      channelName={name}
      wanted={jumpWanted || searchWanted}
      members={actions}
      stage={(toggle) => {
        const buttons = (
          <>
            {toggle}
            {actions}
          </>
        );
        const frame = (body: ReactNode) => (
          <>
            <header className="lr-channel-header">
              {title}
              <span className="lr-channel-header-spacer" />
              {buttons}
            </header>
            <div className="min-h-0 flex-1 overflow-y-auto">{body}</div>
          </>
        );
        return (
          <VoiceRoomPart.Component
            server={place}
            channelId={id}
            channelName={name}
            title={title}
            actions={buttons}
            fallback={frame(<SkeletonRows count={3} avatars />)}
            failedFrame={frame}
          />
        );
      }}
      chat={(chatActions, chatTitle) =>
        pane({ title: chatTitle, actions: chatActions, notice: null })
      }
    />
  );
}

/** How many people are in the conversation's call. */
function useCallCount(id: string): number {
  return useVoiceRoster(
    (state) => Object.keys(state.byServer[id] ?? EMPTY_OCCUPANCY).length,
  );
}

/** "Anrufen": joins the user and rings the others. While a call runs,
 * "Beitreten" stands in its place (`RunningCall`). */
function CallButton({
  conversation,
  name,
}: {
  conversation: Conversation;
  name: string;
}) {
  const t = useT(texts);
  const { id } = conversation;
  const running = useCallCount(id) > 0;
  // A v0.31 server says nothing about calls and has none (remove in v0.33).
  const callable = conversation.callable === true;
  const blocked = conversation.kind === "dm" && conversation.blocked === true;
  if (!callable || blocked || running) return null;
  return (
    <button
      type="button"
      className="lr-header-icon"
      aria-label={t("call.start")}
      title={t("call.start")}
      onClick={() =>
        joinCall({ serverId: id, channelId: id, channelName: name, ring: true })
      }
    >
      <PhoneIcon size={18} />
    </button>
  );
}

/** "Anruf läuft · 2 Personen" and the way in, for who is not in it. */
function RunningCall({ id, name }: { id: string; name: string }) {
  const t = useT(texts);
  const count = useCallCount(id);
  if (count === 0) return null;
  return (
    <div className="lr-inline-notice">
      <PhoneIcon size={16} />
      <span role="status">
        {t("call.running")} · {t("call.runningCount", { count })}
      </span>
      <button
        type="button"
        onClick={() =>
          joinCall({ serverId: id, channelId: id, channelName: name })
        }
      >
        {t("room.join")}
      </button>
    </div>
  );
}
