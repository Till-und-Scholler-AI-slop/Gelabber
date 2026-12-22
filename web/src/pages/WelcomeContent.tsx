// A server's welcome text as it reads (GEL-156), on the overview and as the
// preview in the server settings: a message's formatting and the server's
// emoji, but it names nobody.

import { useMemo } from "react";

import { mentionRenderer } from "../components/mentionRenderer.tsx";
import { ServerEmojiContext } from "../components/serverEmojiContext.ts";
import { MessageContent } from "../messages/MessageContent.tsx";
import type { ServerDetail } from "../servers/types.ts";
// The text's look: neither page may have loaded it.
import "../components/chat.css";

export function WelcomeContent({
  server,
  text,
}: {
  server: ServerDetail;
  text: string;
}) {
  const renderMention = useMemo(
    () => mentionRenderer([], [], undefined, text),
    [text],
  );
  return (
    <div className="lr-message-text">
      <ServerEmojiContext.Provider value={server.emoji}>
        <MessageContent content={text} renderMention={renderMention} />
      </ServerEmojiContext.Provider>
    </div>
  );
}
