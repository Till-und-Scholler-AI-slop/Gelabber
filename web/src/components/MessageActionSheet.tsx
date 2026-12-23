import {
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";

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
  ShareIcon,
  ShieldIcon,
  SmileIcon,
  TrashIcon,
  UnreadIcon,
} from "./Icons.tsx";
import type { Copied, ImageActions, Share } from "./imageActions.ts";
import { moveFocus } from "./menuKeys.ts";
import { notify, notifyError } from "./toasts.ts";
import { Popover } from "./ui/Popover.tsx";

/** The quick row of the sheet, in this order. */
const QUICK_REACTIONS = ["👍", "❤️", "😂", "😮", "😢", "🎉"] as const;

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
  flag?: () => void;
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
  const [state, setState] = useState<"ready" | "loading" | "again">("ready");
  const sharing = useRef<AbortController | null>(null);
  useEffect(() => {
    const running = sharing;
    return () => running.current?.abort();
  }, []);
  const run = async () => {
    if (state === "loading") return;
    const { signal } = (sharing.current = new AbortController());
    setState("loading");
    const shared = await share(signal);
    if (signal.aborted) return;
    if (shared === "again") return setState("again");
    onDone();
    if (shared === "failed")
      notifyError(new Error(translate(chat, "image.shareFailed")));
  };
  const label = {
    ready: "image.share",
    loading: "image.shareLoading",
    again: "image.shareAgain",
  } as const;
  return (
    <button
      type="button"
      role="menuitem"
      className="lr-message-menu-item"
      aria-disabled={state === "loading" || undefined}
      onClick={() => void run()}
    >
      <ShareIcon size={18} />
      <span aria-live="polite">{t(label[state])}</span>
    </button>
  );
}

/**
 * The entries: a row of quick reactions, what the pressed picture offers
 * (`image`, GEL-132), then reply, forward, edit, view the reactions, copy
 * the text and the link, pin, save, remind, mark unread, then flag, report,
 * ban the author and delete last. `mine` marks the reactions the viewer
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
  const pressed =
    image || link ? (
      <>
        {image ? (
          <>
            {row(
              t("image.copy"),
              <CopyIcon size={18} />,
              image.copy && (() => void image.copy?.().then(toast)),
            )}
            {row(
              t("link.copy"),
              <LinkIcon size={18} />,
              image.copyLink && (() => void image.copyLink?.().then(toast)),
            )}
            {row(
              t("lightbox.openOriginal"),
              <ExternalIcon size={18} />,
              image.open,
            )}
            {row(t("image.save"), <DownloadIcon size={18} />, image.save)}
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
              <LinkIcon size={18} />,
              () => void copyAddress(link),
            )}
            {row(t("link.open"), <ExternalIcon size={18} />, () =>
              openLink(link, openInApp),
            )}
          </div>
        ) : null}
        <hr className="lr-message-menu-divider" />
      </>
    ) : null;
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
              <PlusIcon size={18} />
            </button>
          ) : null}
        </div>
      ) : null}
      {held ? null : pressed}
      {row(
        t("row.reply"),
        <ReplyIcon size={18} />,
        actions.reply,
        t("row.replyHint"),
      )}
      {row(t("forward.action"), <ForwardIcon size={18} />, actions.forward)}
      {row(t("row.edit"), <PencilIcon size={18} />, actions.edit)}
      {row(
        t("menu.viewReactions"),
        <SmileIcon size={18} />,
        actions.viewReactions,
      )}
      {row(t("menu.copyText"), <CopyIcon size={18} />, actions.copy)}
      {row(
        image || link ? t("menu.copyMessageLink") : t("link.copy"),
        <LinkIcon size={18} />,
        actions.copyLink,
      )}
      {row(t("menu.pin"), <PinIcon size={18} />, actions.pin)}
      {row(t("menu.unpin"), <PinIcon size={18} />, actions.unpin)}
      {row(t("bookmarks.save"), <BookmarkIcon size={18} />, actions.save)}
      {row(t("bookmarks.unsave"), <BookmarkIcon size={18} />, actions.unsave)}
      {row(t("bookmarks.remindMe"), <ClockIcon size={18} />, actions.remind)}
      {row(
        t("bookmarks.changeReminder"),
        <ClockIcon size={18} />,
        actions.changeReminder,
      )}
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
