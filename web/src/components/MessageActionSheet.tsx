import { useId, useState, type ReactNode, type RefObject } from "react";

import { translate, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { openLink } from "../messages/externalLinks.tsx";
import { useOpenInApp } from "../messages/useOpenInApp.ts";
import { copyAddress } from "./copyLink.ts";
import {
  BanIcon,
  BookmarkIcon,
  ClockIcon,
  CopyIcon,
  DownloadIcon,
  ExternalIcon,
  FlagIcon,
  ForwardIcon,
  LinkIcon,
  PencilIcon,
  PinIcon,
  PlusIcon,
  ReplyIcon,
  MoreIcon,
  ChevronIcon,
  ShareIcon,
  SmileIcon,
  TrashIcon,
  UnreadIcon,
} from "./Icons.tsx";
import type { Copied, ImageActions, Share } from "./imageActions.ts";
import { QUICK_REACTIONS } from "../messages/quickReactions.ts";
import { moveFocus } from "./menuKeys.ts";
import { notify, notifyError } from "./toasts.ts";
import { Popover } from "./ui/Popover.tsx";
import { useSharing } from "./useSharing.ts";

/** What can be done with one message; a missing entry is not offered. */
export type MessageActions = {
  react?: (emoji: string) => void;
  /** The full emoji picker. */
  moreReactions?: () => void;
  /** Who reacted with what (GEL-100): only where someone did. */
  viewReactions?: () => void;
  /** `quiet` with Shift held: the reply starts without mentioning the
   * author (GEL-228). */
  reply?: (quiet: boolean) => void;
  /** Into other conversations (GEL-151). */
  forward?: () => void;
  edit?: () => void;
  copy?: () => void;
  /** The message's address, to send someone. */
  copyLink?: () => void;
  /** Pins the message for the conversation (GEL-116), or with `unpin` takes
   * its pin away. */
  pin?: () => void;
  unpin?: () => void;
  /** Saves the message for later (GEL-120), or takes it out of the saved
   * ones; for the account alone. */
  save?: () => void;
  unsave?: () => void;
  /** Asks when to remind of the message. */
  remind?: () => void;
  /** The same for one that has a reminder. */
  changeReminder?: () => void;
  /** The conversation unread again from this message on (GEL-225). */
  markUnread?: () => void;
  /** To the server's moderators (GEL-136): someone else's message in a
   * server channel. */
  /** To the operator: only someone else's message. */
  report?: () => void;
  /** A moderator bans the account of an author who left (GEL-121). */
  banAuthor?: () => void;
  /** `skipConfirm` with Shift held, as on desktop. */
  remove?: (skipConfirm: boolean) => void;
};

const toast = ({ text, failed }: Copied) =>
  failed ? notifyError(new Error(text)) : notify(text);

/** "Teilen…". The menu stays open while the picture loads: the entry says so,
 * and that the browser wants another tap. Closing it calls the sharing off. */
function ShareEntry({ share, onDone }: { share: Share; onDone: () => void }) {
  const t = useT(chat);
  const { state, run } = useSharing(share, (ended) => {
    if (ended === "again") return;
    onDone();
    if (ended === "failed")
      notifyError(new Error(translate(chat, "image.shareFailed")));
  });
  const label = {
    ready: "image.share",
    loading: "image.shareLoading",
    again: "image.shareAgain",
  } as const;
  return (
    <button
      type="button"
      role="menuitem"
      className="shell-menu-item"
      aria-disabled={state === "loading" || undefined}
      onClick={() => void run()}
    >
      <ShareIcon size={16} />
      <span className="shell-menu-label" aria-live="polite">
        {t(label[state])}
      </span>
    </button>
  );
}

/**
 * The entries: a row of quick reactions, what the pressed picture offers
 * (`image`, GEL-132), then reply, forward, edit, copy and save, the rest
 * behind "Mehr", and delete last. `mine` marks the reactions the viewer
 * already gave; picking one of those takes it back. `held`: a finger opened
 * the menu (GEL-343). What it was on then comes first, the picture before
 * the `link` it stands for, and a picture can be shared. Every entry closes
 * the menu through `onDone`.
 */
export function MessageActionItems({
  actions,
  held = false,
  link,
  image,
  mine = [],
  onDone,
}: {
  actions: MessageActions;
  held?: boolean;
  link?: string;
  image?: ImageActions;
  mine?: readonly string[];
  onDone: () => void;
}) {
  const t = useT(chat);
  const tc = useT(common);
  const openInApp = useOpenInApp();
  const addressId = useId();
  const run = (action: (() => void) | undefined) => () => {
    onDone();
    action?.();
  };
  const row = (
    label: string,
    icon: ReactNode,
    action?: (shift: boolean) => void,
    title?: string,
    danger = false,
  ) =>
    action ? (
      <button
        key={label}
        type="button"
        role="menuitem"
        className={`shell-menu-item${danger ? " is-danger" : ""}`}
        title={title}
        onClick={(event) => run(() => action(event.shiftKey))()}
      >
        {icon}
        <span className="shell-menu-label">{label}</span>
      </button>
    ) : null;
  const pressed =
    image || link ? (
      <>
        {image ? (
          <>
            {row(
              t("image.copy"),
              <CopyIcon size={16} />,
              image.copy && (() => void image.copy?.().then(toast)),
            )}
            {row(
              t("link.copy"),
              <LinkIcon size={16} />,
              image.copyLink && (() => void image.copyLink?.().then(toast)),
            )}
            {row(
              t("lightbox.openOriginal"),
              <ExternalIcon size={16} />,
              image.open,
            )}
            {row(t("image.save"), <DownloadIcon size={16} />, image.save)}
            {held && image.share ? (
              <ShareEntry share={image.share} onDone={onDone} />
            ) : null}
          </>
        ) : null}
        {link ? (
          <div role="group" aria-labelledby={addressId}>
            <p id={addressId} className="lr-message-menu-address">
              {link}
            </p>
            {row(
              t("link.copy"),
              <LinkIcon size={16} />,
              () => void copyAddress(link),
            )}
            {row(t("link.open"), <ExternalIcon size={16} />, () =>
              openLink(link, openInApp),
            )}
          </div>
        ) : null}
        <hr className="shell-menu-separator" />
      </>
    ) : null;
  // What is wanted less often, behind "Mehr".
  const [unfolded, setUnfolded] = useState(false);
  const onRest = (group: HTMLDivElement | null) => {
    if (unfolded) group?.querySelector<HTMLElement>("[role=menuitem]")?.focus();
  };
  const rest = [
    row(
      t("menu.viewReactions"),
      <SmileIcon size={16} />,
      actions.viewReactions,
    ),
    row(
      image || link ? t("menu.copyMessageLink") : t("link.copy"),
      <LinkIcon size={16} />,
      actions.copyLink,
    ),
    row(t("bookmarks.remindMe"), <ClockIcon size={16} />, actions.remind),
    row(
      t("bookmarks.changeReminder"),
      <ClockIcon size={16} />,
      actions.changeReminder,
    ),
    row(t("menu.markUnread"), <UnreadIcon size={16} />, actions.markUnread),
    row(t("menu.pin"), <PinIcon size={16} />, actions.pin),
    row(t("menu.unpin"), <PinIcon size={16} />, actions.unpin),
    row(t("menu.report"), <FlagIcon size={16} />, actions.report),
    row(
      t("menu.banAccount"),
      <BanIcon size={16} />,
      actions.banAuthor,
      undefined,
      true,
    ),
  ].filter((entry) => entry !== null);
  return (
    <div className="lr-message-menu" onKeyDown={moveFocus}>
      {held ? pressed : null}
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
              <PlusIcon size={16} />
            </button>
          ) : null}
        </div>
      ) : null}
      {held ? null : pressed}
      {row(
        t("row.reply"),
        <ReplyIcon size={16} />,
        actions.reply,
        t("row.replyHint"),
      )}
      {row(t("forward.action"), <ForwardIcon size={16} />, actions.forward)}
      {row(t("row.edit"), <PencilIcon size={16} />, actions.edit)}
      {row(t("menu.copyText"), <CopyIcon size={16} />, actions.copy)}
      {row(t("bookmarks.save"), <BookmarkIcon size={16} />, actions.save)}
      {row(t("bookmarks.unsave"), <BookmarkIcon size={16} />, actions.unsave)}
      {rest.length === 0 ? null : unfolded || rest.length < 3 ? (
        <div ref={onRest} role="none">
          {rest}
        </div>
      ) : (
        <button
          type="button"
          role="menuitem"
          aria-expanded={false}
          className="shell-menu-item"
          onClick={() => setUnfolded(true)}
        >
          <MoreIcon size={16} />
          <span className="shell-menu-label">{t("menu.more")}</span>
          <ChevronIcon size={14} />
        </button>
      )}
      {actions.remove ? <hr className="shell-menu-separator" /> : null}
      {actions.remove ? (
        <button
          type="button"
          role="menuitem"
          className="shell-menu-item is-danger"
          title={t("menu.deleteHint")}
          onClick={(event) => run(() => actions.remove?.(event.shiftKey))()}
        >
          <TrashIcon size={16} />
          <span className="shell-menu-label">
            {tc("delete")}
            {held ? null : <small>{t("menu.shift")}</small>}
          </span>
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
  held,
  link,
  image,
  mine,
}: {
  open: boolean;
  onClose: () => void;
  anchor: RefObject<HTMLElement | null>;
  author: string;
  actions: MessageActions;
  held?: boolean;
  link?: string;
  image?: ImageActions;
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
        held={held}
        link={link}
        image={image}
        mine={mine}
        onDone={onClose}
      />
    </Popover>
  );
}
