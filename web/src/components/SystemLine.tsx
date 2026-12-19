// A line the server wrote (GEL-90), in the place of a message's text: what
// happened, the way to it, and the time.

import { useContext } from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { systemText } from "../messages/system.ts";
import {
  asReply,
  type Message,
  type SystemMessage,
} from "../messages/types.ts";
import { JumpTo } from "./messagePaneContext.ts";
import { formatFull, formatWhen } from "./messageTime.ts";

export function SystemLine({
  message,
  textId,
  whenId,
}: {
  message: Message & { system: SystemMessage };
  textId: string;
  whenId: string;
}) {
  const t = useT(chat);
  const jumpTo = useContext(JumpTo);
  const poll = asReply(message.reply);
  return (
    <p className="lr-message-system-text">
      <span id={textId}>{systemText(message.system, message.content)}</span>{" "}
      {poll && !poll.deleted ? (
        <>
          <button
            type="button"
            className="lr-blocked-fold__show"
            onClick={() => jumpTo(poll.id)}
          >
            {t("poll.show")}
          </button>{" "}
        </>
      ) : null}
      <time
        id={whenId}
        dateTime={message.created_at}
        title={formatFull(message.created_at)}
        className="lr-message-time"
      >
        {formatWhen(message.created_at)}
      </time>
    </p>
  );
}
