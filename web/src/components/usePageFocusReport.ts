// What the page tells the server about the conversation in front of the
// user (GEL-125).

import { useParams } from "@tanstack/react-router";

import { useFocusReport } from "../ws/useLive.ts";
import { useViewedConversation } from "./voiceChatState.ts";

/**
 * Reports the focus with the conversation the page shows. A voice channel
 * whose chat is closed shows none (GEL-211): the server then does not take
 * a mention there as seen, and sends its push.
 */
export function usePageFocusReport(userId: string | null): void {
  useFocusReport(
    userId,
    useViewedConversation(useParams({ strict: false }).channelId) ?? null,
  );
}
