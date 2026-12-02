// The chat of the voice channel on the page (GEL-211): how it is laid out
// and whether it shows (voiceChatState.ts), for VoiceChat.tsx.

import { useEffect, useRef } from "react";

import { usePageWidth } from "./sidebarWidths.ts";
import {
  CHAT_DEFAULT,
  chatShown,
  setVoiceChatPage,
  setVoiceChatShown,
  takeVoiceChatAsk,
  useVoiceChatState,
  voiceChatLayout,
  type VoiceChatLayout,
} from "./voiceChatState.ts";

export type VoiceChatView = {
  layout: VoiceChatLayout;
  shown: boolean;
  setShown: (shown: boolean) => void;
};

/**
 * The chat of the voice channel on the page: how it is laid out and whether
 * it shows. Tells the rest of the client which conversation is in front
 * (voiceChatState.ts `viewedConversation`), and opens the chat when a toast
 * or a notification asked for it.
 */
export function useVoiceChat(
  channelId: string,
  /** A message to open the chat at waits for its pane. */
  wanted: boolean,
): VoiceChatView {
  const page = usePageWidth();
  const chosen = useVoiceChatState((state) => state.width);
  const layout = voiceChatLayout(page, chosen ?? CHAT_DEFAULT);
  const mode = layout.mode;
  const shown = useVoiceChatState((state) => chatShown(state, channelId, mode));
  const asked = useVoiceChatState((state) => state.asked === channelId);
  useEffect(() => {
    if ((asked && takeVoiceChatAsk(channelId)) || wanted)
      setVoiceChatShown(channelId, mode, true);
  }, [asked, wanted, channelId, mode]);
  useEffect(() => {
    setVoiceChatPage({ channelId, shown });
  }, [channelId, shown]);
  useEffect(() => () => setVoiceChatPage(null), [channelId]);
  // Where the chat takes the stage's place its button goes with the stage,
  // and the chat's own close button with the chat: the focus follows.
  const before = useRef(shown);
  useEffect(() => {
    if (before.current === shown) return;
    before.current = shown;
    if (mode !== "panel") return;
    document
      .querySelector<HTMLElement>(
        shown ? ".voice-chat-close" : ".voice-chat-toggle",
      )
      ?.focus({ preventScroll: true });
  }, [shown, mode]);
  return {
    layout,
    shown,
    setShown: (next) => setVoiceChatShown(channelId, mode, next),
  };
}
