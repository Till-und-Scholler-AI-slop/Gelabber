// A line the server wrote (GEL-90), in the place of a message's text: what
// happened, the way to it, and the time.

import { useContext } from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { systemText, type LinePerson } from "../messages/system.ts";
import { useDisplayName } from "../people/nicknames.ts";
import {
  asReply,
  type Message,
  type SystemMessage,
} from "../messages/types.ts";
import { useMentions } from "./mentionContext.ts";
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
  // Someone the pane knows shows by their current name, or the viewer's
  // nickname for them; anyone else by the name the line stored.
  const { members } = useMentions();
  const displayName = useDisplayName();
  const nameOf = (person: LinePerson) =>
    displayName({
      id: person.id,
      name:
        members.find((member) => member.id === person.id)?.name ?? person.name,
    });
  return (
    <p className="lr-message-system-text">
      <span id={textId}>
        {systemText(message.system, message.content, nameOf)}
      </span>{" "}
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
