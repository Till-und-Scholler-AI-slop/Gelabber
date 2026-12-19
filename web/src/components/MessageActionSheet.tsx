import type { KeyboardEvent, ReactNode, RefObject } from "react";

import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import {
  BanIcon,
  CopyIcon,
  FlagIcon,
  LinkIcon,
  PencilIcon,
  PlusIcon,
  ReplyIcon,
  ShieldIcon,
  TrashIcon,
  UnreadIcon,
} from "./Icons.tsx";
import { Popover } from "./ui/Popover.tsx";

/** The quick row of the sheet, in this order. */
const QUICK_REACTIONS = ["👍", "❤️", "😂", "😮", "😢", "🎉"] as const;

/** What can be done with one message; a missing entry is not offered. */
export type MessageActions = {
  react?: (emoji: string) => void;
  /** The full emoji picker. */
  moreReactions?: () => void;
  /** `quiet` with Shift held: the reply starts without mentioning the
   * author (GEL-228). */
  reply?: (quiet: boolean) => void;
  edit?: () => void;
  copy?: () => void;
  /** The message's address, to send someone. */
  copyLink?: () => void;
  /** The conversation unread again from this message on (GEL-225). */
  markUnread?: () => void;
  /** To the server's moderators (GEL-136): someone else's message in a
   * server channel. */
  flag?: () => void;
  /** To the operator: only someone else's message. */
  report?: () => void;
  /** A moderator bans the account of an author who left (GEL-121). */
  banAuthor?: () => void;
  /** `skipConfirm` with Shift held, as on desktop. */
  remove?: (skipConfirm: boolean) => void;
};

/** Moves between the entries with the arrow keys, Pos1 and Ende. */
function moveFocus(event: KeyboardEvent<HTMLElement>) {
  const entries = [
    ...event.currentTarget.querySelectorAll<HTMLElement>(
      '[role="menuitem"]:not(:disabled)',
    ),
  ];
  const at = entries.indexOf(document.activeElement as HTMLElement);
  const next =
    event.key === "ArrowDown" || event.key === "ArrowRight"
      ? (at + 1) % entries.length
      : event.key === "ArrowUp" || event.key === "ArrowLeft"
        ? (at - 1 + entries.length) % entries.length
        : event.key === "Home"
          ? 0
          : event.key === "End"
            ? entries.length - 1
            : null;
  if (next === null || entries.length === 0) return;
  event.preventDefault();
  entries[next]?.focus();
}

/**
 * The entries: a row of quick reactions, then reply, edit, copy the text
 * and the link, mark unread, then flag, report, ban the author and delete
 * last. `mine`
 * marks the reactions the viewer already gave; picking one of those takes it
 * back. `link` is where the pressed link goes whose text is its own
 * (GEL-333). Every entry closes the menu through `onDone`.
 */
export function MessageActionItems({
  actions,
  link,
  mine = [],
  onDone,
}: {
  actions: MessageActions;
  link?: string;
  mine?: readonly string[];
  onDone: () => void;
}) {
  const t = useT(chat);
  const tc = useT(common);
  const run = (action: (() => void) | undefined) => () => {
    onDone();
    action?.();
  };
  const row = (
    label: string,
    icon: ReactNode,
    action?: (shift: boolean) => void,
    title?: string,
  ) =>
    action ? (
      <button
        type="button"
        role="menuitem"
        className="lr-message-menu-item"
        title={title}
        onClick={(event) => run(() => action(event.shiftKey))()}
      >
        {icon}
        {label}
      </button>
    ) : null;
  return (
    <div className="lr-message-menu" onKeyDown={moveFocus}>
      {link ? <p className="lr-message-menu-address">{link}</p> : null}
      {actions.react ? (
        <div
          className="lr-message-menu-reactions"
          role="group"
          aria-label={t("menu.react")}
        >
          {QUICK_REACTIONS.map((emoji) => {
            const given = mine.includes(emoji);
            return (
              <button
                key={emoji}
                type="button"
                role="menuitem"
                aria-label={
                  given
                    ? t("menu.removeReaction", { emoji })
                    : t("menu.reactWith", { emoji })
                }
                className={`lr-message-menu-emoji${given ? " is-mine" : ""}`}
                onClick={run(() => actions.react?.(emoji))}
              >
                <span aria-hidden="true">{emoji}</span>
              </button>
            );
          })}
          {actions.moreReactions ? (
            <button
              type="button"
              role="menuitem"
              aria-label={t("menu.otherReaction")}
              title={t("menu.otherReaction")}
              className="lr-message-menu-emoji"
              onClick={run(actions.moreReactions)}
            >
              <PlusIcon size={18} />
            </button>
          ) : null}
        </div>
      ) : null}
      {row(
        t("row.reply"),
        <ReplyIcon size={18} />,
        actions.reply,
        t("row.replyHint"),
      )}
      {row(t("row.edit"), <PencilIcon size={18} />, actions.edit)}
      {row(t("menu.copyText"), <CopyIcon size={18} />, actions.copy)}
      {row(t("link.copy"), <LinkIcon size={18} />, actions.copyLink)}
      {row(t("menu.markUnread"), <UnreadIcon size={18} />, actions.markUnread)}
      {actions.flag || actions.report || actions.banAuthor || actions.remove ? (
        <hr className="lr-message-menu-divider" />
      ) : null}
      {row(t("menu.flag"), <ShieldIcon size={18} />, actions.flag)}
      {row(t("menu.report"), <FlagIcon size={18} />, actions.report)}
      {actions.banAuthor ? (
        <button
          type="button"
          role="menuitem"
          className="lr-message-menu-item is-danger"
          onClick={run(actions.banAuthor)}
        >
          <BanIcon size={18} />
          {t("menu.banAccount")}
        </button>
      ) : null}
      {actions.remove ? (
        <button
          type="button"
          role="menuitem"
          className="lr-message-menu-item is-danger"
          title={t("menu.deleteHint")}
          onClick={(event) => run(() => actions.remove?.(event.shiftKey))()}
        >
          <TrashIcon size={18} />
          {tc("delete")}
        </button>
      ) : null}
    </div>
  );
}

/**
 * A message's actions: a menu at the "Mehr" button or the right click on
 * desktop, a bottom sheet after a long press on a phone.
 */
export function MessageActionSheet({
  open,
  onClose,
  anchor,
  author,
  actions,
  link,
  mine,
}: {
  open: boolean;
  onClose: () => void;
  anchor: RefObject<HTMLElement | null>;
  author: string;
  actions: MessageActions;
  link?: string;
  mine?: readonly string[];
}) {
  const t = useT(chat);
  return (
    <Popover
      open={open}
      onClose={onClose}
      anchor={anchor}
      label={t("menu.label", { name: author })}
      placement="bottom-end"
      role="menu"
      className="lr-message-menu-host"
    >
      <MessageActionItems
        actions={actions}
        link={link}
        mine={mine}
        onDone={onClose}
      />
    </Popover>
  );
}
