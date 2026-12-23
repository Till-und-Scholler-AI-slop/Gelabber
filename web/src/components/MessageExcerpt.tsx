import { messageExcerpt, type Names } from "../messages/excerpt.ts";
import type { Message } from "../messages/types.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { BotLabel } from "./BotLabel.tsx";
import { formatFull, formatWhen } from "./messageTime.ts";
import { personName } from "./personName.ts";

/** Which message a question is about. */
function MessageExcerpt({
  message,
  names,
}: {
  message: Message;
  names: Names;
}) {
  const t = useT(chat);
  const text = messageExcerpt(message, names);
  // A voice message is named by its excerpt already.
  const files = message.attachments.filter((file) => !file.voice).length;
  return (
    <div className="lr-message-excerpt">
      <p>
        <strong>
          {personName(message.author)}
          <BotLabel of={message.author} />
        </strong>{" "}
        <time
          dateTime={message.created_at}
          title={formatFull(message.created_at)}
        >
          {formatWhen(message.created_at)}
        </time>
      </p>
      {text ? <p className="lr-message-excerpt-text">{text}</p> : null}
      {files > 0 ? <p>{t("delete.attachments", { count: files })}</p> : null}
    </div>
  );
}

/** What "Nachricht löschen?" says under its title: which message goes, that
 *  it goes for good, and how to skip the question. */
export function DeleteQuestion(props: { message: Message; names: Names }) {
  const t = useT(chat);
  return (
    <div className="lr-message-question">
      <MessageExcerpt {...props} />
      <p className="text-lr-muted">{t("delete.message")}</p>
      <p className="lr-delete-hint">{t("delete.skipHint")}</p>
    </div>
  );
}

/** What "Nachricht anpinnen?" says under its title (GEL-116). */
export function PinQuestion(props: { message: Message; names: Names }) {
  const t = useT(chat);
  return (
    <div className="lr-message-question">
      <MessageExcerpt {...props} />
      <p className="text-lr-muted">{t("pins.question")}</p>
    </div>
  );
}
