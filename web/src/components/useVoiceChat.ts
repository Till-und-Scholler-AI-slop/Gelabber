// The chat of the voice channel on the page (GEL-211): how it is laid out
// and whether it shows (voiceChatState.ts), for VoiceChat.tsx.

import { useEffect, useEffectEvent, useRef } from "react";

import {
  resetMemberPanelOverChat,
  setMemberPanelChatRoom,
  useMemberPanelChosen,
  useMemberPanelKeptOverChat,
} from "./memberPanelState.ts";
import { usePageWidth, usePageWidths } from "./sidebarWidths.ts";
import {
  CHAT_DEFAULT,
  chatShown,
  leaveVoiceChatKino,
  setVoiceChatPage,
  setVoiceChatShown,
  takeVoiceChatAsk,
  useVoiceChatState,
  stageMin,
  voiceChatLayout,
  type VoiceChatLayout,
} from "./voiceChatState.ts";
import { useVoiceRoster } from "../voice/roster.ts";
import { useVoice } from "../voice/voiceStore.ts";

/** Which mount of a covering chat holds the history entry. */
let covers = 0;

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
  /** A message or a search to open the chat at waits for its pane. */
  wanted: boolean,
  /** The call of a direct message or a group (GEL-322), whose page has no
   * member list to fold away. */
  conversation = false,
): VoiceChatView {
  const chosen = useVoiceChatState((state) => state.width) ?? CHAT_DEFAULT;
  // Where only the member list's room lets the chat stand beside the
  // stage, the open chat folds the list away (memberPanelState.ts), rather
  // than take the stage's place; the list's button shows it again.
  // A busy room keeps a wider stage (design review F24): many people, or
  // a Live on it, which only the call shows (VoiceRoom.tsx, "Pictures
  // only inside").
  const inside = useVoice(
    (state) => state.status === "joined" && state.channelId === channelId,
  );
  const stage = useVoiceRoster((state) => {
    let people = 0;
    let live = false;
    for (const room of Object.values(state.byServer))
      for (const flags of Object.values(room))
        if (flags.channelId === channelId) people += 1;
    for (const channels of Object.values(state.live)) {
      const there = channels[channelId];
      if (there && Object.keys(there).length > 0) live = true;
    }
    return stageMin(people, inside && live);
  });
  const widths = usePageWidths();
  const foldable =
    !conversation &&
    widths.members &&
    voiceChatLayout(widths.withMembers, chosen, stage).mode === "panel" &&
    voiceChatLayout(widths.withoutMembers, chosen, stage).mode === "column";
  const open = useVoiceChatState((state) => state.open && !state.kino);
  const chatRoom = foldable && open;
  const members = useMemberPanelChosen();
  const kept = useMemberPanelKeptOverChat();
  useEffect(() => {
    setMemberPanelChatRoom(chatRoom);
    return () => setMemberPanelChatRoom(false);
  }, [chatRoom]);
  const folded = chatRoom && members && !kept;
  const current = usePageWidth();
  const page = folded ? widths.withoutMembers : current;
  const layout = voiceChatLayout(page, chosen, stage);
  const mode = layout.mode;
  // How it opens: beside the stage where folding the list makes room.
  const opening = foldable && members ? "column" : mode;
  const shown = useVoiceChatState((state) =>
    chatShown(
      conversation ? { ...state, open: state.openInCalls } : state,
      channelId,
      mode,
    ),
  );
  const asked = useVoiceChatState((state) => state.asked === channelId);
  useEffect(() => {
    if ((asked && takeVoiceChatAsk(channelId)) || wanted) {
      resetMemberPanelOverChat();
      setVoiceChatShown(channelId, opening, true, conversation);
    }
  }, [asked, wanted, channelId, opening, conversation]);
  useEffect(() => {
    setVoiceChatPage({ channelId, shown });
  }, [channelId, shown]);
  useEffect(() => () => setVoiceChatPage(null), [channelId]);
  // Where the chat takes the stage's place its button goes with the stage,
  // and the chat's own close button with the chat: the focus follows, to
  // the arrow back on a phone (design review F19).
  const before = useRef(shown);
  useEffect(() => {
    if (before.current === shown) return;
    before.current = shown;
    if (mode !== "panel") return;
    const targets = document.querySelectorAll<HTMLElement>(
      shown ? ".voice-chat-back, .voice-chat-close" : ".voice-chat-toggle",
    );
    [...targets]
      .find((target) => target.getClientRects().length > 0)
      ?.focus({ preventScroll: true });
  }, [shown, mode]);
  // Covering the stage, the chat is a step back: the back button (a
  // phone's, the browser's) closes it rather than leave the channel
  // (design review F15). An entry of our own with the router's state, so
  // the router sees no move, as ImageLightbox.tsx does.
  const covering = shown && mode === "panel";
  const uncover = useEffectEvent(() =>
    setVoiceChatShown(channelId, "panel", false),
  );
  useEffect(() => {
    if (!covering) return;
    const mount = ++covers;
    let popped = false;
    const onPop = () => {
      popped = true;
      uncover();
    };
    if (!window.history.state?.voiceChat)
      window.history.pushState(
        { ...window.history.state, voiceChat: true },
        "",
      );
    window.addEventListener("popstate", onPop);
    return () => {
      window.removeEventListener("popstate", onPop);
      // Later, and only if no new mount took the entry over meanwhile.
      if (!popped)
        window.setTimeout(() => {
          if (covers === mount && window.history.state?.voiceChat)
            window.history.back();
        }, 0);
    };
  }, [covering]);
  return {
    layout,
    shown,
    setShown: (next) => {
      // In Kino the chat waits for the stage to come back from it.
      if (next) leaveVoiceChatKino();
      resetMemberPanelOverChat();
      setVoiceChatShown(channelId, next ? opening : mode, next, conversation);
    },
  };
}
