// A line the server wrote (GEL-90), in the place of a message's text: what
// happened, the way to it or to who it is about, and the time.

import { useContext } from "react";

import { useSession } from "../auth/session.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { systemText, type LinePerson } from "../messages/system.ts";
import { PersonButton } from "../people/PersonButton.tsx";
import { useShownPerson } from "../people/shownPerson.ts";
import {
  asReply,
  type Message,
  type SystemMessage,
} from "../messages/types.ts";
import { useMentions } from "./mentionContext.ts";
import { JumpTo } from "./messagePaneContext.ts";
import { MessageTime } from "./MessageTime.tsx";
import { formatWhen } from "./messageTime.ts";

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
  // Someone the pane knows shows by their current name, as the viewer
  // sees them here; anyone else by the name the line stored.
  const { members } = useMentions();
  const shown = useShownPerson();
  const viewer = useSession((state) => state.user?.id);
  const nameOf = (person: LinePerson) =>
    shown({
      id: person.id,
      name:
        members.find((member) => member.id === person.id)?.name ?? person.name,
    }).name;
  return (
    <p className="lr-message-system-text">
      <span id={textId}>
        {message.system.kind === "member_joined" ? (
          <MemberJoined author={message.author} />
        ) : (
          systemText(message, nameOf, viewer)
        )}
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
      <MessageTime
        id={whenId}
        at={message.created_at}
        className="lr-message-time"
      >
        {formatWhen(message.created_at)}
      </MessageTime>
    </p>
  );
}

/** "Anna ist dem Server beigetreten." (GEL-138); the name opens the profile. */
function MemberJoined({ author }: { author: Message["author"] }) {
  const { name } = useShownPerson()(author);
  // The placeholder stands for itself, so the sentence splits around it.
  const [before, after] = translate(chat, "system.memberJoined", {
    name: "{name}",
  }).split("{name}");
  return (
    <>
      {before}
      <PersonButton
        person={author}
        known={author}
        className="lr-message-system-name"
      >
        {name}
      </PersonButton>
      {after}
    </>
  );
}
