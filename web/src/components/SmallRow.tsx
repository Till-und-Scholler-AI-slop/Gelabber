// A message as a row in a list beside or over the chat: a hit, a pin, a
// mention, something saved. Pressing it goes to the message; its other
// actions show under the pointer and with keyboard focus.
import type { ReactNode, Ref } from "react";

import type { MessageAuthor } from "../messages/types.ts";
import { Avatar } from "./Avatar.tsx";
import { BotLabel } from "./BotLabel.tsx";
import { formatFull, formatWhen } from "./messageTime.ts";
import { personName } from "./personName.ts";
import { IconButton } from "./ui/IconButton.tsx";
import "./smallRow.css";

export type SmallRowAction = {
  label: string;
  icon: ReactNode;
  disabled?: boolean;
  onSelect: () => void;
};

export function SmallRow({
  author,
  at,
  place,
  label,
  onOpen,
  openRef,
  actions = [],
  children,
  files,
}: {
  author: MessageAuthor;
  at: string;
  /** Where it is, when not in the open conversation. */
  place?: string;
  /** What pressing the row does, with the text it shows. */
  label: string;
  /** Absent where it leads nowhere any more. */
  onOpen?: () => void;
  openRef?: Ref<HTMLButtonElement>;
  actions?: readonly SmallRowAction[];
  /** The message's text. */
  children: ReactNode;
  /** Under the text: its files, which open by themselves, or what is to be
   * said about it. */
  files?: ReactNode;
}) {
  const body = (
    <>
      <span className="lr-small-row__head">
        <strong>
          {personName(author)}
          <BotLabel of={author} />
        </strong>
        {place ? <span className="lr-small-row__place">{place}</span> : null}
        <time dateTime={at} title={formatFull(at)}>
          {formatWhen(at)}
        </time>
      </span>
      <span className="lr-small-row__text">{children}</span>
    </>
  );
  return (
    <article className="lr-small-row">
      <Avatar
        id={author.id}
        name={author.name}
        url={author.avatar_url}
        size="sm"
        decorative
      />
      <div className="lr-small-row__main">
        {onOpen ? (
          <button
            type="button"
            ref={openRef}
            className="lr-small-row__open"
            aria-label={label}
            onClick={onOpen}
          >
            {body}
          </button>
        ) : (
          body
        )}
        {files}
      </div>
      {actions.length > 0 ? (
        <div className="lr-small-row__actions">
          {actions.map((action) => (
            <IconButton
              key={action.label}
              size="xs"
              label={action.label}
              icon={action.icon}
              disabled={action.disabled}
              onClick={action.onSelect}
            />
          ))}
        </div>
      ) : null}
    </article>
  );
}
