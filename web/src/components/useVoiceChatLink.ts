// A voice channel's address with `#chat` opens its chat (GEL-511): where a
// tap on a notification of the chat's message leads when it opens the app,
// from the service worker (public/sw.js) or a push the browser shows
// itself. The running app is led there by pwa/start.ts.

import { useLocation, useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";

import { VOICE_CHAT_FRAGMENT } from "../messages/notify.ts";
import { askForVoiceChat } from "./voiceChatState.ts";

/**
 * On the page of the voice channel `channelId`: an address that asks for
 * the chat opens it, then drops the fragment, so the way back or a reload
 * shows the page as it was left.
 */
export function useVoiceChatLink(channelId: string): void {
  const linked = useLocation({
    select: (l) =>
      l.hash === VOICE_CHAT_FRAGMENT ? `${l.pathname}${l.searchStr}` : null,
  });
  const navigate = useNavigate();
  useEffect(() => {
    if (linked === null) return;
    // The chat opens once the router has written the address: where it
    // covers the stage it adds a step of its own to the history
    // (useVoiceChat.ts), which the replace must not overwrite.
    void navigate({ href: linked, replace: true, resetScroll: false }).then(
      () => askForVoiceChat(channelId),
    );
  }, [linked, channelId, navigate]);
}
