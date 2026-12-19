import { deleteExcerpt, type Names } from "../messages/excerpt.ts";
import type { Message } from "../messages/types.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { formatFull, formatWhen } from "./messageTime.ts";
import { personName } from "./personName.ts";

/** What "Nachricht löschen?" says under its title: which message goes, that
 *  it goes for good, and how to skip the question. */
export function DeleteExcerpt({
  message,
  names,
}: {
  message: Message;
  names: Names;
}) {
  const t = useT(chat);
  const text = deleteExcerpt(message, names);
  // A voice message is named by its excerpt already.
  const files = message.attachments.filter((file) => !file.voice).length;
  return (
    <div className="lr-delete-question">
      <div className="lr-delete-excerpt">
        <p>
          <strong>{personName(message.author)}</strong>{" "}
          <time
            dateTime={message.created_at}
            title={formatFull(message.created_at)}
          >
            {formatWhen(message.created_at)}
          </time>
        </p>
        {text ? <p className="lr-delete-excerpt-text">{text}</p> : null}
        {files > 0 ? <p>{t("delete.attachments", { count: files })}</p> : null}
      </div>
      <p className="text-lr-muted">{t("delete.message")}</p>
      <p className="lr-delete-hint">{t("delete.skipHint")}</p>
    </div>
  );
}
