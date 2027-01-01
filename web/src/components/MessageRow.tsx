// One message in the list: content, reactions, own edit/delete, and the
// state of a send that is still on its way or did not arrive.

import {
  CatchBoundary,
  type ErrorComponentProps,
} from "@tanstack/react-router";
import {
  useCallback,
  useContext,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type FocusEvent,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  type ReactNode,
  type Ref,
} from "react";
import { flushSync } from "react-dom";
import { MessageContent } from "../messages/MessageContent.tsx";
import { useContentHidden } from "../messages/hiddenContent.ts";
import { useMarkUnread } from "../messages/readState.ts";
import { quickReactionsFor } from "../messages/quickReactions.ts";
import { setReplyTarget } from "../messages/replyTarget.ts";
import { BotLabel } from "./BotLabel.tsx";
import {
  hasText,
  setEditDraft,
  setFileEdit,
  takeEditFocus,
  useEditDraft,
  useEditDrafts,
  useFileEdit,
} from "./editDrafts.ts";
import { fieldMessage } from "../auth/rules.ts";
import { type Arrival } from "../messages/arrivals.ts";
import {
  discardAttempt,
  isUploading,
  type SendAttempt,
} from "../messages/pending.ts";
import { isPendingId } from "../servers/pendingId.ts";
import type { FileEdit } from "../messages/api.ts";
import { normaliseContent, validateContent } from "../messages/rules.ts";
import type {
  Attachment,
  Forward,
  Gif,
  Message,
  Reply,
} from "../messages/types.ts";
import { useDisplaySettings } from "../messages/displaySettings.ts";
import { asForward, asGif, asPreviewList, asReply } from "../messages/types.ts";
import { conversationPath, shareLink } from "../messages/appLinks.ts";
import { useOpenInApp } from "../messages/useOpenInApp.ts";
import { plainLine, pollLine } from "../messages/system.ts";
import { currentTimeFormat, useLocale } from "../i18n/locale.ts";
import { spokenExcerpt } from "../messages/excerpt.ts";
import {
  attachmentLabel,
  voiceExcerpt,
  voiceOf,
} from "../messages/voiceMessage.ts";
import { hidesLinkText } from "../messages/previews.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { GifMessageButton, GifStar } from "./GifPicker.tsx";
import { Avatar } from "./Avatar.tsx";
import { AvatarFrame } from "./AvatarFrame.tsx";
import { recordEmojiUse } from "../messages/emojiUsage.ts";
import { DraftField } from "./DraftField.tsx";
import { FileSummary } from "./FileSummary.tsx";
import { AddReactionButton, ReactionBar } from "./ReactionBar.tsx";
import { EmojiTray } from "./Tray.tsx";
import { useServerEmoji } from "./serverEmojiContext.ts";
import { emojiForDraft } from "../messages/emojiCodes.ts";
import { useReaction } from "./useReaction.ts";
import { useShiftHeld } from "./shiftHeld.ts";
import { LinkPreviews } from "./LinkPreviews.tsx";
import {
  BookmarkIcon,
  CloseIcon,
  ForwardIcon,
  MoreIcon,
  PaperclipIcon,
  PencilIcon,
  PlusIcon,
  PhoneIcon,
  PollIcon,
  ReplyIcon,
  SmileIcon,
  TrashIcon,
  UsersIcon,
  WarningIcon,
} from "./Icons.tsx";
import {
  MessageActionSheet,
  type MessageActions,
} from "./MessageActionSheet.tsx";
import {
  doubleTapGesture,
  longPressGesture,
  swallowNextClick,
} from "./longPress.ts";
import { useSwipeToReply } from "./useSwipeToReply.ts";
import { messageKey, type MessageKey } from "./messageKeys.ts";
import { Button } from "./ui/Button.tsx";
import { Checkbox } from "./ui/Checkbox.tsx";
import { copyText } from "../servers/clipboard.ts";
import { useKnownChannels } from "../servers/knownChannels.ts";
import { starterName } from "../servers/starterNames.ts";
import { notify, notifyError } from "./toasts.ts";
import { AttachmentList, type AltTextTarget } from "./Attachments.tsx";
import { useMentionRenderer } from "./mentionRenderer.tsx";
import { useMentions, useNamed } from "./mentionContext.ts";
import { useEmojiConversion, useWhenReady } from "./useEmojiConversion.ts";
import { useFormatting } from "./useFormatting.tsx";
import { useSuggestions } from "./useSuggestions.tsx";
import {
  byId,
  fromWire,
  namesIn,
  mentionsMe,
  readableEmoji,
  readableMentions,
  withTokens,
} from "../messages/mentions.ts";
import { plainText } from "../messages/markdown.ts";
import {
  AttemptActionsContext,
  AuthorFrames,
  AuthorStyles,
  BanAuthor,
  ConversationPath,
  CountsUnread,
  Bookmarking,
  Pinning,
  FlagsToModerators,
  JumpTo,
  FilesAbove,
} from "./messagePaneContext.ts";
import { personName } from "./personName.ts";
import { useShownPerson } from "../people/shownPerson.ts";
import { PersonButton } from "../people/PersonButton.tsx";
import { PLAIN_NAME } from "../people/nameStyle.ts";
import { ServerTagChip } from "./ServerTagChip.tsx";
import { StyledName } from "./StyledName.tsx";
import { PollCard } from "./PollCard.tsx";
import { SystemLine } from "./SystemLine.tsx";
import { openForward } from "./forwardTarget.ts";
import { copyLink } from "./copyLink.ts";
import { imageActions, type ImageActions } from "./imageActions.ts";
import { MessageTime } from "./MessageTime.tsx";
import { attachedPicture, pressedOn } from "./pressedOn.ts";
import { OpenViewer, type Viewed } from "./openViewer.ts";
import { openReport } from "../reports/reportTarget.ts";
import { useFoldedQuote } from "../blocks/quotes.ts";
import { InviteCards } from "./InviteCard.tsx";
import { formatClock, formatFull, formatWhen } from "./messageTime.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { blocks } from "../i18n/catalogs/blocks.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import { common } from "../i18n/catalogs/common.ts";
import { postName } from "../forums/postName.ts";

/** What a double tap leaves alone: it has a meaning of its own there. */
const TAPPED =
  "a, button, input, textarea, video, audio, img:not(.lr-server-emoji), [data-tap]";

type MessageRowProps = {
  message: Message;
  continued: boolean;
  /** Just came in live: fades in once, as it mounts. */
  arrival?: Arrival;
  mine: boolean;
  canSend: boolean;
  /** May edit their own message; as `canSend` unless given. */
  canEdit?: boolean;
  /** May add reactions (`add_reactions`); independent of `canSend`. */
  canReact: boolean;
  canDelete: boolean;
  /** `manage_messages` in a server: takes away others' reactions (GEL-149). */
  canModerate?: boolean;
  /** A role preview (GEL-110): nothing in the row changes anything, not
   * even the user's own reactions, messages or alt texts. */
  readOnly?: boolean;
  /** The send attempt of a `tmp:` row. */
  attempt?: SendAttempt;
  /** `failed` runs if the server turns the change down. */
  onEdit: (content: string, failed: () => void, files: FileEdit) => void;
  /** Asks first, unless `skipConfirm` (Shift held). */
  onDelete: (skipConfirm: boolean) => void;
};

/** One message in the list. A row that throws while it draws shows a notice
 *  in its place with "Erneut versuchen"; the other rows stay (GEL-420). */
export function MessageRow(props: MessageRowProps) {
  const { message } = props;
  const openViewer = useContext(OpenViewer);
  const openFromHere = useCallback(
    (viewed: Viewed) =>
      openViewer("image" in viewed ? { ...viewed, from: message } : viewed),
    [openViewer, message],
  );
  return (
    <CatchBoundary
      getResetKey={() => `${message.id}:${message.revision ?? ""}`}
      errorComponent={({ reset }: ErrorComponentProps) => (
        <MessageRowFailed message={message} reset={reset} />
      )}
    >
      <OpenViewer.Provider value={openFromHere}>
        <MessageRowContent {...props} />
      </OpenViewer.Provider>
    </CatchBoundary>
  );
}

/** In the list's place of the row: focusable like a row (the list moves
 *  focus to rows), and quiet, as the list itself announces new rows. The
 *  author and the time show when they are readable. */
function MessageRowFailed({
  message,
  reset,
}: {
  message: Message;
  reset: () => void;
}) {
  const t = useT(chat);
  const tc = useT(common);
  const author: unknown = (message as { author?: { name?: unknown } }).author
    ?.name;
  const time =
    typeof message.created_at === "string"
      ? formatClock(message.created_at)
      : "";
  return (
    <div tabIndex={-1} className="lr-message-row lr-message-failed">
      <p>
        {typeof author === "string" && author ? (
          <span className="lr-message-failed-meta">
            {author}
            {time ? `, ${time}` : ""}
          </span>
        ) : null}
        <span>{t("row.failed")}</span>
      </p>
      <Button size="sm" variant="ghost" onClick={reset}>
        {tc("tryAgain")}
      </Button>
    </div>
  );
}

function MessageRowContent({
  message,
  continued,
  arrival,
  mine,
  canSend: sends,
  canEdit: edits = sends,
  canReact: reacts,
  canDelete: deletes,
  canModerate: moderates = false,
  readOnly = false,
  attempt,
  onEdit,
  onDelete,
}: MessageRowProps) {
  const canSend = sends && !readOnly;
  const canEdit = edits && !readOnly;
  const canReact = reacts && !readOnly;
  const canDelete = deletes && !readOnly;
  const canModerate = moderates && !readOnly;
  const t = useT(chat);
  const tc = useT(common);
  const pending = isPendingId(message.id);
  // Kept from the mount: a later render, or the same row scrolled back
  // into view, does not play it again.
  const [arrivedAs] = useState(arrival);
  const { members, roles, channels, me } = useMentions();
  const serverEmoji = useServerEmoji();
  const mentioned = !mine && mentionsMe(message, me);
  const renderMention = useMentionRenderer(message);
  // Its words and times are in the language and on the clock it was made in.
  const { locale, timeFormat } = useLocale();
  const excerpt = useMemo(
    () =>
      spokenExcerpt(message, { members, roles, channels, emoji: serverEmoji }),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `locale` and `timeFormat` remake it
    [message, members, roles, channels, serverEmoji, locale, timeFormat],
  );
  // Kept by message id outside the row (editDrafts.ts): the row unmounts
  // when it scrolls out of the virtual window.
  const openDraft = useEditDraft(message.id);
  const editing = openDraft !== undefined;
  const draft = openDraft ?? message.content;
  const setDraft = (text: string | null) =>
    setEditDraft(message.channel_id, message.id, text);
  const fileEdit = useFileEdit(message.id);
  /** The save would leave nothing of the message: it asks to delete it. */
  const emptied =
    editing &&
    !normaliseContent(draft) &&
    !asGif(message.gif) &&
    message.attachments.every((file) => fileEdit.removed.includes(file.id));
  /** Whether the editor takes focus when it opens: not when the row comes
   *  back into view with its edit still open. */
  const [editFocus, setEditFocus] = useState(false);
  /** The same, asked for from outside the row (↑ in the composer). */
  const focusAsked = useEditDrafts((state) => state.focus === message.id);
  const editInput = useRef<HTMLTextAreaElement>(null);
  const formatting = useFormatting(editInput);
  const [editEmoji, setEditEmoji] = useState(false);
  const editSuggestions = useSuggestions(draft, (text, caret) => {
    // At once, as in the composer.
    flushSync(() => setDraft(text));
    editInput.current?.setSelectionRange(caret, caret);
  });
  const sentNames = useMemo(
    () => namesIn(message.content, members, roles, channels),
    [message.content, members, roles, channels],
  );
  const emojiCodes = useEmojiConversion(editing ? draft : "", serverEmoji);
  const picked = useMemo(
    () => new Map([...sentNames, ...editSuggestions.picked]),
    [sentNames, editSuggestions.picked],
  );
  const named = useNamed(editing ? draft : "", picked);
  const wireDraft = emojiCodes.convert(withTokens(draft, named));
  const rowRef = useRef<HTMLDivElement>(null);
  // An article named by its author and time and described by its text, so
  // the list's arrow keys announce the message they land on (GEL-438).
  const id = useId();
  const whoId = `${id}who`;
  const authorStyle =
    useContext(AuthorStyles).get(message.author.id) ?? PLAIN_NAME;
  const frame = useContext(AuthorFrames).get(message.author.id);
  // What goes out (a forward, a report) keeps the account's name; what
  // the viewer reads shows the author as the viewer sees them: by their
  // nickname for them (GEL-313) or the server's (GEL-91), today's for an
  // old message too.
  const author = useShownPerson()(message.author);
  const authorName = author.accountName;
  const shownAuthor = author.name;
  const textId = `${id}text`;
  const whenId = `${id}when`;
  const editOpener = useRef<HTMLElement | null>(null);
  // The edit button is not drawn while the editor is open, so the one that
  // opened it is gone by then: the ref finds the one drawn again.
  const editButton = useRef<HTMLButtonElement>(null);
  const openedFromEditButton = useRef(false);
  const restoreEditFocus = useRef(false);
  useLayoutEffect(() => {
    if (!editing && restoreEditFocus.current) {
      restoreEditFocus.current = false;
      const opener = editOpener.current;
      const target =
        openedFromEditButton.current && editButton.current
          ? editButton.current
          : opener?.isConnected
            ? opener
            : rowRef.current;
      target?.focus({ preventScroll: true });
    }
  }, [editing]);
  useLayoutEffect(() => {
    if (editing && editFocus) focusAtEnd(editInput.current);
  }, [editing, editFocus]);
  useLayoutEffect(() => {
    if (!editing || !focusAsked || !takeEditFocus(message.id)) return;
    // The focus goes to the row afterwards.
    openedFromEditButton.current = false;
    editOpener.current = null;
    focusAtEnd(editInput.current);
  }, [editing, focusAsked, message.id]);
  const finishEditing = () => {
    restoreEditFocus.current = true;
    // The next opening says anew whether it takes the keyboard.
    setEditFocus(false);
    setEditEmoji(false);
    formatting.close();
    setDraft(null);
  };
  // `keepOpen`: picked with Shift, the picker stays for the next one.
  const insertEmoji = (emoji: string, keepOpen: boolean) => {
    if (!keepOpen) setEditEmoji(false);
    recordEmojiUse(emoji, "insert");
    const input = editInput.current;
    const start = input?.selectionStart ?? draft.length;
    const end = input?.selectionEnd ?? draft.length;
    const before = draft.slice(0, start);
    const text = emojiForDraft(emoji, before);
    setDraft(before + text + draft.slice(end));
    requestAnimationFrame(() => {
      if (!keepOpen) input?.focus();
      input?.setSelectionRange(start + text.length, start + text.length);
    });
  };

  const startEdit = () => {
    restoreEditFocus.current = false;
    // Back to the edit button afterwards, or to the row when the edit came
    // from the action sheet.
    const active = document.activeElement;
    openedFromEditButton.current =
      active !== null && active === editButton.current;
    editOpener.current =
      active instanceof HTMLElement && rowRef.current?.contains(active)
        ? active
        : rowRef.current;
    setEditFocus(true);
    setEditEmoji(false);
    setDraft(fromWire(message.content, members, roles, channels, serverEmoji));
  };
  const saveEdit = () => {
    // "Abbrechen" there comes back to the editor, which stays open.
    if (emptied) {
      onDelete(false);
      return;
    }
    // The row shows the change at once. Turned down, it rolls back, and the
    // editor opens again with what was typed instead of losing it; focus
    // comes along only if the reader is not busy elsewhere by then.
    const typed = draft;
    onEdit(
      wireDraft,
      () => {
        const active = document.activeElement;
        setEditFocus(
          !active ||
            active === document.body ||
            Boolean(rowRef.current?.contains(active)),
        );
        restoreEditFocus.current = false;
        setDraft(typed);
        setFileEdit(message.id, fileEdit);
      },
      fileEdit,
    );
    finishEditing();
  };
  const saveReady = useWhenReady(emojiCodes.ready, draft, saveEdit);

  const moreButton = useRef<HTMLButtonElement>(null);
  // The actions menu, at the "Mehr" button or for the whole row (sheet).
  const [menu, setMenu] = useState<"more" | "row" | null>(null);
  /** What it was opened on, and whether a finger did. */
  const [menuOn, setMenuOn] = useState<{
    held?: boolean;
    link?: string;
    image?: ImageActions;
  }>({});
  const [gesture] = useState(() =>
    longPressGesture(({ on }) => {
      navigator.vibrate?.(10);
      swallowNextClick();
      setMenuOn({
        held: true,
        link: on?.link,
        image: on?.image && imageActions(on.image),
      });
      setMenu("row");
    }),
  );
  const reaction = useReaction(message, canReact);

  const when = formatWhen(message.created_at);
  const error =
    editing && normaliseContent(draft) ? validateContent(wireDraft) : null;
  // A `tmp:` row is being sent until its attempt says otherwise.
  const sendState = pending ? (attempt?.status ?? "sending") : null;
  const showDelete = canDelete && !pending && !editing;
  // Shift offers "Löschen" in the bar of an own message (GEL-177); a
  // moderator deletes others' messages from the menu.
  const shiftDelete = useShiftHeld(mine && showDelete) && menu === null;
  const gif = asGif(message.gif);
  // A message that is only a picture link shows the picture alone, as an
  // image upload does (GEL-159); the edit form still has the address.
  const previews = useDisplaySettings((state) => state.link_previews)
    ? message.previews
    : undefined;
  const linkOnly = hidesLinkText(message.content, asPreviewList(previews));
  const description = (!editing && !linkOnly && excerpt) || undefined;
  const showEdit = mine && canEdit && !pending && !editing && hasText(message);
  const offerReactions = canReact && !pending && !editing;
  const [taps] = useState(doubleTapGesture);
  const canReply = canSend && !pending && !editing;
  // Someone else's message goes to the operator (GEL-131); a role preview
  // changes nothing, so it files nothing either.
  const canReport = !mine && !readOnly && !pending && !editing;
  const flags = useContext(FlagsToModerators);
  const canFlag = canReport && flags;
  // An author who left the server (not in its member list) is banned from
  // here; a member's row keeps its menu as it was (GEL-121).
  const banAuthor = useContext(BanAuthor);
  const canBanAuthor =
    banAuthor !== null &&
    canReport &&
    !message.author.deleted &&
    !message.author.webhook &&
    !byId(members).has(message.author.id.toLowerCase());
  const reply = asReply(message.reply);
  const forward = asForward(message.forward);
  const editAlt =
    mine && !pending && !readOnly && !message.forward
      ? { messageId: message.id, channelId: message.channel_id }
      : undefined;
  const addReaction = useRef<HTMLButtonElement>(null);

  const conversation = useContext(ConversationPath);
  const counts = useContext(CountsUnread);
  const markUnread = useMarkUnread();
  const pinning = useContext(Pinning);
  const bookmarking = useContext(Bookmarking);
  const mark = bookmarking?.marks.get(message.id);
  const canSave = bookmarking !== null && !message.system && !readOnly;
  /** As its editor shows it, and every emoji of a server as `:name:`. */
  const readable = (content: string) =>
    readableEmoji(fromWire(content, members, roles, channels), serverEmoji);
  const copy = async () => {
    const text = message.poll
      ? message.content
      : (plainLine(message) ?? readable(message.content));
    if (await copyText(text)) notify(translate(chat, "row.copied"));
    else notifyError(new Error(translate(chat, "row.copyFailed")));
  };
  const menuActions: MessageActions =
    pending || editing
      ? {}
      : {
          react: offerReactions ? reaction.toggle : undefined,
          moreReactions: offerReactions
            ? () => reaction.setPicking("all")
            : undefined,
          viewReactions:
            reaction.reactions.length > 0
              ? () => reaction.setViewing(reaction.reactions[0]!.emoji)
              : undefined,
          reply: canReply
            ? (quiet) => setReplyTarget(message.channel_id, message, !quiet)
            : undefined,
          forward:
            conversation && !readOnly && !message.poll && !message.system
              ? () =>
                  openForward({
                    id: message.id,
                    path: conversation,
                    author: authorName,
                    excerpt:
                      excerpt ||
                      message.attachments.map(attachmentLabel).join(", "),
                    files: message.attachments.length > 0,
                    textOnly: message.attachments.length === 0 && !gif,
                  })
              : undefined,
          edit: showEdit ? startEdit : undefined,
          copy: message.content ? () => void copy() : undefined,
          copyLink: conversation
            ? () => void copyLink(conversation, message.id)
            : undefined,
          pin:
            pinning && !message.system && !pinning.pinned.has(message.id)
              ? () => pinning.set(message, true)
              : undefined,
          unpin: pinning?.pinned.has(message.id)
            ? () => pinning.set(message, false)
            : undefined,
          save:
            canSave && !mark ? () => bookmarking.save(message.id) : undefined,
          unsave:
            canSave && mark ? () => bookmarking.remove(message.id) : undefined,
          remind:
            canSave && !mark?.remind_at
              ? () => bookmarking.remind(message.id)
              : undefined,
          changeReminder:
            canSave && mark?.remind_at
              ? () => bookmarking.remind(message.id)
              : undefined,
          // Only in a pane: leaving it ends the hold (unreadHold.ts).
          markUnread:
            conversation && counts
              ? () =>
                  void markUnread(message.channel_id, message.id).catch(
                    (error) =>
                      notifyError(
                        error,
                        translate(chat, "menu.notMarkedUnread"),
                      ),
                  )
              : undefined,
          report:
            canReport || canFlag
              ? () =>
                  openReport({
                    kind: "message",
                    id: message.id,
                    author: { id: message.author.id, name: authorName },
                    excerpt:
                      plainLine(message) ??
                      (readable(message.content) ||
                        message.attachments.map(attachmentLabel).join(", ")),
                    to: [
                      ...(canFlag ? (["moderators"] as const) : []),
                      ...(canReport ? (["operator"] as const) : []),
                    ],
                  })
              : undefined,
          banAuthor: canBanAuthor
            ? () =>
                banAuthor({ id: message.author.id, name: message.author.name })
            : undefined,
          remove: showDelete ? onDelete : undefined,
        };
  // What "Antworten" does, by a swipe; a system line has only the menu's.
  const swipe = useSwipeToReply(
    rowRef,
    canReply && !message.system
      ? () => setReplyTarget(message.channel_id, message)
      : undefined,
  );
  const swipeIcon =
    swipe && swipe !== "ready" ? (
      <span className="lr-message-swipe" aria-hidden="true">
        <ReplyIcon size={20} />
      </span>
    ) : null;
  const hasMenu =
    !pending &&
    !editing &&
    (offerReactions ||
      canReply ||
      showEdit ||
      showDelete ||
      canReport ||
      conversation !== null ||
      Boolean(message.content));
  const myReactions = reaction.reactions
    .filter((entry) => entry.mine)
    .map((entry) => entry.emoji);

  // A finger held on the row opens the sheet; a right click the menu, on an
  // attached picture with its own entries (GEL-132). A link, any other
  // picture and selected text keep the browser's.
  // Not in what the row opens over the page (the menu, the emoji picker's
  // dialog): React passes their events up to the row too.
  const ownTarget = (event: { currentTarget: Element; target: EventTarget }) =>
    event.target instanceof Element &&
    event.currentTarget.contains(event.target) &&
    event.target.closest("dialog") === event.currentTarget.closest("dialog");
  const runKey = (key: MessageKey) => {
    switch (key.does) {
      case "reply":
        return menuActions.reply?.(key.quiet);
      case "edit":
        return menuActions.edit?.();
      case "react":
        return menuActions.moreReactions?.();
      case "copy":
        return menuActions.copy?.();
      case "delete":
        return menuActions.remove?.(key.skipConfirm);
      case "menu":
        if (!hasMenu) return;
        setMenuOn({});
        // At the row, which then gets the focus back.
        return setMenu("row");
    }
  };
  // A click on the message focuses it too, without a ring that shows which
  // message Entf would delete: its keys then do nothing. Asked as the focus
  // comes, for a key press turns the ring on.
  const ringed = useRef(false);
  const onFocus = (event: FocusEvent<HTMLDivElement>) => {
    if (event.target === event.currentTarget)
      ringed.current = event.currentTarget.matches(":focus-visible");
  };
  // Only on the message itself: what it holds (the editor, a link, the
  // menu) keeps its keys.
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (
      event.target !== event.currentTarget ||
      event.defaultPrevented ||
      event.nativeEvent.isComposing
    )
      return;
    // Alt+Enter (GEL-225).
    if (
      event.key === "Enter" &&
      event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.shiftKey &&
      menuActions.markUnread
    ) {
      event.preventDefault();
      menuActions.markUnread();
      return;
    }
    const key = messageKey(event);
    if (!key || !ringed.current) return;
    // Also one this message does not offer: C closes no voice chat here.
    event.preventDefault();
    // A held key acts once, not on the next message after a deleted one.
    if (!event.repeat) runKey(key);
  };
  const endTouch = () => {
    gesture.end();
    taps.stop();
  };
  const menuHandlers = hasMenu
    ? {
        onPointerDown: (event: PointerEvent<HTMLDivElement>) => {
          if (
            !ownTarget(event) ||
            // A held finger on a person opens their menu (GEL-313).
            (event.target as Element).closest("textarea, input, [data-person]")
          )
            return;
          const touch = {
            pointerType: event.pointerType,
            isPrimary: event.isPrimary,
            x: event.clientX,
            y: event.clientY,
          };
          if ((event.target as Element).closest(TAPPED)) taps.stop();
          else taps.down({ ...touch, at: event.timeStamp });
          gesture.down({
            ...touch,
            on: pressedOn(event.target as Element, message),
          });
        },
        onPointerMove: (event: PointerEvent<HTMLDivElement>) => {
          const point = { x: event.clientX, y: event.clientY };
          gesture.move(point);
          taps.move(point);
        },
        onPointerUp: (event: PointerEvent<HTMLDivElement>) => {
          gesture.end();
          // Two quick taps give the default reaction, or take it back
          // (GEL-100).
          if (!taps.up(event.timeStamp) || !offerReactions) return;
          navigator.vibrate?.(10);
          reaction.toggle(useInterfacePreferences.getState().defaultReaction);
        },
        onPointerCancel: endTouch,
        onPointerLeave: endTouch,
        onContextMenu: (event: MouseEvent<HTMLDivElement>) => {
          if (!ownTarget(event)) return;
          // Already open, e.g. by the long press before a browser's own
          // contextmenu for the same finger.
          if (menu !== null) {
            event.preventDefault();
            return;
          }
          const pointer = (
            event.nativeEvent as Partial<globalThis.PointerEvent>
          ).pointerType;
          // Android's own long press: the gesture above answers it.
          if (pointer === "touch" || pointer === "pen") {
            event.preventDefault();
            return;
          }
          const image = attachedPicture(event.target as Element, message);
          if (
            !image &&
            ((event.target as Element).closest(
              "a, img, video, audio, input, textarea",
            ) ||
              String(window.getSelection() ?? "").trim())
          )
            return;
          event.preventDefault();
          setMenuOn({ image: image && imageActions(image) });
          setMenu("more");
        },
      }
    : {};

  const actions = hasMenu ? (
    <span className="lr-message-actions">
      {offerReactions
        ? quickReactionsFor(reaction.userId, message.channel_id).map(
            (emoji) => {
              const given = myReactions.includes(emoji);
              const label = given
                ? t("menu.removeReaction", { emoji })
                : t("menu.reactWith", { emoji });
              return (
                <button
                  key={emoji}
                  type="button"
                  className={`lr-message-action lr-message-quick${given ? " is-mine" : ""}`}
                  aria-label={label}
                  title={label}
                  aria-pressed={given}
                  aria-disabled={reaction.busy(emoji) || undefined}
                  onClick={() => reaction.toggle(emoji)}
                >
                  <span aria-hidden="true">{emoji}</span>
                </button>
              );
            },
          )
        : null}
      {offerReactions && reaction.userId ? (
        <AddReactionButton buttonRef={addReaction} reaction={reaction} />
      ) : null}
      {canReply ? (
        <IconButton
          label={t("row.reply")}
          title={t("row.replyHint")}
          onClick={(event) =>
            setReplyTarget(message.channel_id, message, !event.shiftKey)
          }
        >
          <ReplyIcon size={14} />
        </IconButton>
      ) : null}
      {showEdit ? (
        <IconButton
          wide
          buttonRef={editButton}
          label={t("row.editLabel")}
          title={t("row.edit")}
          onClick={startEdit}
        >
          <PencilIcon size={14} />
        </IconButton>
      ) : null}
      {shiftDelete ? (
        // No tab stop: pressing Shift (also for Shift+Tab) must not change
        // where the keyboard is. The menu has "Löschen" for the keyboard.
        <button
          type="button"
          tabIndex={-1}
          title={t("menu.deleteHint")}
          aria-label={tc("delete")}
          className="lr-message-action is-danger"
          onClick={(event) => onDelete(event.shiftKey)}
        >
          <TrashIcon size={14} />
        </button>
      ) : null}
      <IconButton
        buttonRef={moreButton}
        label={t("row.moreLabel")}
        menu={menu === "more"}
        onClick={() => {
          setMenuOn({});
          setMenu(menu === "more" ? null : "more");
        }}
      >
        <MoreIcon size={14} />
      </IconButton>
    </span>
  ) : null;
  const sheet = hasMenu ? (
    <MessageActionSheet
      open={menu !== null}
      onClose={() => setMenu(null)}
      anchor={menu === "row" ? rowRef : moreButton}
      author={shownAuthor}
      actions={menuActions}
      {...menuOn}
      mine={myReactions}
    />
  ) : null;
  const status = sendState ? <SendStatus state={sendState} /> : null;
  const failure = attempt ? <SendFailure attempt={attempt} /> : null;
  const edited = message.edited_at ? (
    <span
      className="lr-message-edited"
      title={t("row.editedAt", { when: formatFull(message.edited_at) })}
    >
      {t("row.edited")}
    </span>
  ) : null;
  // A message that is only a picture link hides its text (GEL-159); the
  // mark that it was edited stays, on a line of its own.
  const editedAlone =
    linkOnly && edited ? <div className="lr-message-text">{edited}</div> : null;
  const rowClass = [
    "lr-message-row group flex items-start gap-3",
    continued ? "lr-message-continued" : "",
    sendState === "sending" || sendState === "queued" ? "is-sending" : "",
    sendState === "failed" ? "is-failed" : "",
    mentioned ? "is-mentioned" : "",
  ].join(" ");

  if (message.system)
    return (
      <div
        ref={rowRef}
        tabIndex={-1}
        role="article"
        aria-labelledby={`${textId} ${whenId}`}
        className={rowClass}
        data-arrival={arrivedAs}
        onFocus={onFocus}
        onKeyDown={onKeyDown}
        {...menuHandlers}
      >
        <span className="lr-message-system-icon">
          {message.system.kind === "member_joined" ? (
            <PersonButton
              person={message.author}
              known={message.author}
              picture
              className="flex"
            >
              <Avatar
                id={message.author.id}
                name={message.author.name}
                url={author.avatarUrl}
              />
            </PersonButton>
          ) : message.system.kind.startsWith("group_") ? (
            <UsersIcon size={14} />
          ) : message.system.kind === "call" ? (
            <PhoneIcon size={14} />
          ) : (
            <PollIcon size={14} />
          )}
        </span>
        <div className="min-w-0 flex-1">
          <SystemLine
            message={{ ...message, system: message.system }}
            textId={textId}
            whenId={whenId}
          />
          <ReactionBar
            message={message}
            canReact={canReact}
            canModerate={canModerate}
            readOnly={readOnly}
            reaction={reaction}
            addButton={addReaction}
          />
        </div>
        {actions}
        {sheet}
      </div>
    );
  const savedMark = mark ? (
    <span
      role="img"
      aria-label={t("bookmarks.title")}
      title={t("bookmarks.title")}
      className={`lr-message-saved${currentTimeFormat() === "h12" ? " is-beside-time" : ""}`}
    >
      <BookmarkIcon size={12} />
    </span>
  ) : null;
  const poll = message.poll ? (
    <PollCard
      message={{ ...message, poll: message.poll }}
      questionId={textId}
      canVote={canReact}
      canEnd={mine || canModerate}
      readOnly={readOnly}
    />
  ) : null;

  if (continued && !editing) {
    return (
      <div
        ref={rowRef}
        tabIndex={-1}
        role="article"
        aria-labelledby={whoId}
        aria-description={description}
        className={rowClass}
        data-arrival={arrivedAs}
        data-swipe={swipe}
        onFocus={onFocus}
        onKeyDown={onKeyDown}
        {...menuHandlers}
      >
        {savedMark}
        <span className="lr-message-gutter" aria-hidden="true">
          {sendState ? null : (
            <MessageTime at={message.created_at}>
              {formatClock(message.created_at)}
            </MessageTime>
          )}
        </span>
        <div className="min-w-0 flex-1">
          <span id={whoId} className="sr-only">
            {shownAuthor}
            <BotLabel of={message.author} />, {when}
          </span>
          {poll ??
            (message.content && !linkOnly ? (
              <div id={textId} className="lr-message-text">
                <MessageContent
                  content={message.content}
                  renderMention={renderMention}
                />
                {edited}
              </div>
            ) : (
              editedAlone
            ))}
          {gif ? (
            <GifMessage gif={gif} canStar={!pending && !readOnly} />
          ) : null}
          <RowFiles message={message} editAlt={editAlt} />
          <LinkPreviews
            messageId={message.id}
            previews={previews}
            canRemove={canDelete && !pending}
          />
          {pending || poll ? null : <InviteCards content={message.content} />}
          <ReactionBar
            message={message}
            canReact={canReact}
            canModerate={canModerate}
            readOnly={readOnly}
            reaction={reaction}
            addButton={addReaction}
          />
          {status ? <p className="lr-message-status-line">{status}</p> : null}
          {failure}
        </div>
        {actions}
        {sheet}
        {swipeIcon}
      </div>
    );
  }

  return (
    <div
      ref={rowRef}
      tabIndex={-1}
      role="article"
      aria-labelledby={`${whoId} ${whenId}`}
      aria-description={description}
      className={rowClass}
      data-arrival={arrivedAs}
      data-swipe={swipe}
      onFocus={onFocus}
      onKeyDown={onKeyDown}
      {...menuHandlers}
    >
      {savedMark}
      <PersonButton
        person={message.author}
        known={message.author}
        picture
        className="lr-message-avatar"
      >
        <AvatarFrame
          decoration={frame?.avatar_decoration}
          accent={frame?.accent_color}
        >
          <Avatar
            id={message.author.id}
            name={message.author.name}
            url={author.avatarUrl}
          />
        </AvatarFrame>
      </PersonButton>
      <div className="min-w-0 flex-1">
        {reply ? <ReplyHeader replyId={message.id} reply={reply} /> : null}
        {forward ? <ForwardHeader forward={forward} /> : null}
        <div className="lr-message-line">
          <div className="lr-message-head flex flex-wrap items-baseline gap-2">
            <span id={whoId} className="lr-message-author">
              <PersonButton person={message.author} known={message.author}>
                <StyledName style={authorStyle}>{shownAuthor}</StyledName>
              </PersonButton>
              <BotLabel of={message.author} />
            </span>
            {authorStyle.tag ? (
              <ServerTagChip tag={authorStyle.tag} tabIndex={-1} />
            ) : null}
            <span id={whenId} className="contents">
              {status ?? (
                <MessageTime
                  at={message.created_at}
                  className="lr-message-time"
                  clock={formatClock(message.created_at)}
                >
                  {when}
                </MessageTime>
              )}
            </span>
          </div>
          {editing ? (
            <form
              className="lr-message-edit"
              onSubmit={(event) => {
                event.preventDefault();
                if (error) return;
                saveReady();
              }}
            >
              {editSuggestions.list}
              {formatting.docked}
              <DraftField
                ref={editInput}
                invalid={Boolean(error)}
                value={draft}
                named={named}
                {...editSuggestions.fieldProps}
                onChange={(e) => {
                  setDraft(e.target.value);
                  editSuggestions.track(e.target);
                  formatting.track(e.target);
                }}
                onSelect={(event) => {
                  editSuggestions.fieldProps.onSelect(event);
                  formatting.track(event.currentTarget);
                }}
                onBlur={(event) => {
                  editSuggestions.fieldProps.onBlur();
                  formatting.onBlur(event);
                }}
                onKeyDown={(event) => {
                  if (
                    editSuggestions.onKeyDown(event) ||
                    formatting.onKeyDown(event)
                  )
                    return;
                  if (event.key === "Escape") {
                    event.preventDefault();
                    if (editEmoji) setEditEmoji(false);
                    else finishEditing();
                  }
                  if (
                    event.key === "Enter" &&
                    !event.shiftKey &&
                    !event.nativeEvent.isComposing
                  ) {
                    event.preventDefault();
                    if (!error) saveReady();
                  }
                }}
                rows={2}
                aria-label={t("row.editLabel")}
              />
              {formatting.floating}
              <EditAttachments
                attachments={message.attachments}
                edit={fileEdit}
                onChange={(next) => setFileEdit(message.id, next)}
              />
              {error ? (
                <p className="lr-field-error">
                  {fieldMessage("content", error)}
                </p>
              ) : null}
              <div className="lr-message-edit-actions">
                <span>{t("row.editHint")}</span>
                {formatting.button}
                <button
                  type="button"
                  title={t("composer.insertEmoji")}
                  aria-label={t("composer.insertEmoji")}
                  aria-expanded={editEmoji}
                  onClick={() => setEditEmoji((was) => !was)}
                >
                  <SmileIcon size={16} />
                </button>
                <button type="button" onClick={finishEditing}>
                  {tc("cancel")}
                </button>
                <button type="submit" disabled={Boolean(error)}>
                  {tc("save")}
                </button>
              </div>
            </form>
          ) : poll ? (
            poll
          ) : (message.content || !gif) && !linkOnly ? (
            <div id={textId} className="lr-message-text">
              <MessageContent
                content={message.content}
                renderMention={renderMention}
              />
              {edited}
            </div>
          ) : (
            editedAlone
          )}
        </div>
        {/* Outside the form: Enter in the picker's search would submit it
            and save the half-edited message. */}
        {editing && editEmoji ? (
          <EmojiTray
            label={t("composer.insertEmoji")}
            onClose={() => {
              setEditEmoji(false);
              editInput.current?.focus();
            }}
            onSelect={insertEmoji}
          />
        ) : null}
        {editing ? editSuggestions.dialog : null}
        {!editing && gif ? (
          <GifMessage gif={gif} canStar={!pending && !readOnly} />
        ) : null}
        {!editing ? <RowFiles message={message} editAlt={editAlt} /> : null}
        {!editing ? (
          <LinkPreviews
            messageId={message.id}
            previews={previews}
            canRemove={canDelete && !pending}
          />
        ) : null}
        {!editing && !pending && !poll ? (
          <InviteCards content={message.content} />
        ) : null}
        {!editing && (
          <ReactionBar
            message={message}
            canReact={canReact}
            canModerate={canModerate}
            readOnly={readOnly}
            reaction={reaction}
            addButton={addReaction}
          />
        )}
        {failure}
      </div>
      {actions}
      {sheet}
      {swipeIcon}
    </div>
  );
}

/** The files of a message being edited. One taken off stays, struck through,
 *  until the edit is saved, and can be put back (GEL-108); the others can
 *  become a spoiler or stop being one (GEL-112). */
function EditAttachments({
  attachments,
  edit,
  onChange,
}: {
  attachments: readonly Attachment[];
  edit: FileEdit;
  onChange: (edit: FileEdit) => void;
}) {
  const t = useT(chat);
  const { removed, spoilers } = edit;
  const mark = (file: Attachment, spoiler: boolean) => {
    const next = { ...spoilers, [file.id]: spoiler };
    if (spoiler === Boolean(file.spoiler)) delete next[file.id];
    onChange({ removed, spoilers: next });
  };
  if (attachments.length === 0) return null;
  return (
    <ul
      className="lr-composer-attachments lr-message-edit-files"
      aria-label={t("composer.attachmentsLabel")}
    >
      {attachments.map((file) => {
        const gone = removed.includes(file.id);
        return (
          <li
            key={file.id}
            className={`lr-composer-attachment${gone ? " is-removed" : ""}`}
          >
            {gone ? (
              <FileSummary
                file={file}
                name={<s>{file.filename}</s>}
                note={t("row.fileRemoved")}
              />
            ) : (
              <FileSummary file={file}>
                <Checkbox
                  className="lr-message-edit-spoiler"
                  label={t("attachment.markSpoiler")}
                  aria-label={`${t("attachment.markSpoiler")}: ${file.filename}`}
                  checked={spoilers[file.id] ?? Boolean(file.spoiler)}
                  onChange={(event) => mark(file, event.target.checked)}
                />
              </FileSummary>
            )}
            <button
              type="button"
              onClick={() =>
                onChange({
                  spoilers,
                  removed: gone
                    ? removed.filter((id) => id !== file.id)
                    : [...removed, file.id],
                })
              }
              aria-label={t(
                gone ? "row.keepFileLabel" : "composer.removeFileLabel",
                { name: file.filename },
              )}
              title={t(gone ? "row.keepFile" : "composer.removeFile")}
            >
              {gone ? <PlusIcon size={14} /> : <CloseIcon size={14} />}
            </button>
          </li>
        );
      })}
    </ul>
  );
}

function focusAtEnd(input: HTMLTextAreaElement | null) {
  input?.focus();
  input?.setSelectionRange(input.value.length, input.value.length);
}

/** In place of the time while a message is on its way or did not arrive. */
function SendStatus({ state }: { state: SendAttempt["status"] }) {
  const t = useT(chat);
  if (state === "sending")
    return (
      <span className="lr-message-status is-sending">
        <span className="lr-message-spinner" aria-hidden="true" />
        {t("row.sending")}
      </span>
    );
  if (state === "queued")
    return <span className="lr-message-status">{t("row.queued")}</span>;
  return (
    <span className="lr-message-status is-failed">
      <WarningIcon size={13} />
      {t("row.notSent")}
    </span>
  );
}

/** Why a message was not sent, and what to do about it, on its row. One
 *  whose files go up, or that waits and goes by itself, can only be
 *  cancelled; the message itself on its way cannot. */
function SendFailure({ attempt }: { attempt: SendAttempt }) {
  const t = useT(chat);
  const actions = useContext(AttemptActionsContext);
  const uploading = actions !== null && isUploading(attempt);
  if (attempt.status === "sending" && !uploading) return null;
  if (attempt.status !== "failed")
    return (
      <div className="lr-message-failure-actions">
        <Button
          size="sm"
          variant="ghost"
          onClick={() =>
            uploading ? actions.cancel(attempt) : discardAttempt(attempt.id)
          }
        >
          {t("row.cancel")}
        </Button>
      </div>
    );
  return (
    <div className="lr-message-failure">
      <p>{attempt.error}</p>
      <div className="lr-message-failure-actions">
        {attempt.retry && actions ? (
          <Button
            size="sm"
            variant="secondary"
            disabled={attempt.files.length > 0 && !actions.canSendFiles}
            onClick={() => actions.retry(attempt)}
          >
            {t("row.resend")}
          </Button>
        ) : null}
        {/* A GIF alone has nothing to write on; its text comes back with it.
            A voice message takes no text. */}
        {(attempt.gif && !attempt.content) ||
        attempt.files.some(voiceOf) ||
        !actions ? null : (
          <Button
            size="sm"
            variant="ghost"
            onClick={() => actions.edit(attempt)}
          >
            {t("row.edit")}
          </Button>
        )}
        <Button
          size="sm"
          variant="ghost"
          onClick={() => discardAttempt(attempt.id)}
        >
          {t("row.discard")}
        </Button>
      </div>
    </div>
  );
}

/** The quote of the message `reply` answers; `replyId` is the answer's. */
function ReplyHeader({ replyId, reply }: { replyId: string; reply: Reply }) {
  const t = useT(chat);
  const tb = useT(blocks);
  const jumpTo = useContext(JumpTo);
  const { members, roles } = useMentions();
  const serverEmoji = useServerEmoji();
  const channels = useKnownChannels(reply.excerpt?.includes("<#") ?? false);
  const showQuote = useFoldedQuote(replyId, reply.author?.id);
  if (reply.deleted || !reply.author)
    return (
      <p className="lr-reply-header is-deleted">
        <ReplyIcon size={13} />
        <span>
          {t(reply.unavailable ? "row.replyUnavailable" : "row.replyDeleted")}
        </span>
      </p>
    );
  if (showQuote)
    return (
      <p className="lr-reply-header is-blocked">
        <ReplyIcon size={13} />
        <span>{tb("quote.folded")}</span>
        <button
          type="button"
          className="lr-blocked-fold__show"
          onClick={showQuote}
        >
          {tb("folded.show")}
        </button>
      </p>
    );
  const summary = reply.joined
    ? t("row.replyJoined")
    : reply.has_poll
      ? pollLine(reply.excerpt ?? "")
      : (reply.excerpt &&
          readableMentions(
            plainText(reply.excerpt),
            members,
            roles,
            channels,
            serverEmoji,
          )) ||
        (reply.has_gif
          ? "GIF" // i18n-ok
          : reply.voice_ms !== undefined
            ? voiceExcerpt(reply.voice_ms)
            : reply.has_attachment
              ? t("row.replyAttachment")
              : "");
  return (
    <button
      type="button"
      className="lr-reply-header"
      onClick={() => jumpTo(reply.id)}
      aria-label={t("row.replyLabel", {
        name: personName(reply.author),
        summary,
      })}
    >
      <ReplyIcon size={13} />
      <span className="lr-reply-author">
        {personName(reply.author)}
        <BotLabel of={reply.author} />
      </span>
      <span className="lr-reply-excerpt">
        {summary}
        {reply.excerpt && (reply.has_attachment || reply.has_gif) ? (
          <PaperclipIcon size={12} />
        ) : null}
      </span>
    </button>
  );
}

function RowFiles({
  message,
  editAlt,
}: {
  message: Message;
  editAlt?: AltTextTarget;
}) {
  const t = useT(forums);
  const files = message.attachments;
  const above = useContext(FilesAbove) === message.id;
  return above && files.length > 0 ? (
    <p className="lr-files-above">{t("card.files", { count: files.length })}</p>
  ) : (
    <AttachmentList attachments={files} editAlt={editAlt} />
  );
}

/** "#allgemein" or "hilfe › Titel", the post's title unless it is `hidden`;
 * null for a direct message. */
function originName(
  origin: NonNullable<Forward["origin"]>,
  hidden: boolean,
): string | null {
  if (!origin.server_id) return null;
  const name = origin.channel_name ?? "";
  return origin.forum_name
    ? postName(origin.forum_name, hidden ? "" : name)
    : `#${starterName(name, origin.channel_starter_key)}`;
}

/** "Weitergeleitet", where from and when it was written. The place only for
 *  a reader who sees it there, as the server decides. */
function ForwardHeader({ forward }: { forward: Forward }) {
  const t = useT(chat);
  const openInApp = useOpenInApp();
  const { created_at, origin } = forward;
  const hidden = useContentHidden(
    origin?.server_id ?? null,
    origin?.forum_id ?? null,
  );
  return (
    <p className="lr-reply-header lr-forward-header">
      <ForwardIcon size={13} />
      <span className="lr-reply-excerpt">
        {t("forward.label")}
        {origin ? `, ${originName(origin, hidden) ?? t("forward.dm")}` : null}
        {", "}
        <MessageTime at={created_at}>{formatWhen(created_at)}</MessageTime>
      </span>
      {origin ? (
        <button
          type="button"
          onClick={() =>
            openInApp(
              shareLink(
                "",
                conversationPath(
                  origin.server_id
                    ? {
                        serverId: origin.server_id,
                        channelId: origin.channel_id,
                      }
                    : { dmId: origin.channel_id },
                ),
                origin.message_id,
              ),
            )
          }
        >
          {t("forward.open")}
        </button>
      ) : null}
    </p>
  );
}

function GifMessage({ gif, canStar }: { gif: Gif; canStar: boolean }) {
  return (
    <div className="lr-gif-cell lr-message-gif-cell">
      <GifMessageButton gif={gif} />
      {canStar ? (
        <GifStar
          gif={gif}
          onFailed={(text) => {
            if (text) notifyError(new Error(text));
          }}
        />
      ) : null}
    </div>
  );
}

function IconButton({
  buttonRef,
  label,
  title = label,
  onClick,
  children,
  menu,
  wide = false,
}: {
  buttonRef?: Ref<HTMLButtonElement>;
  label: string;
  /** The tooltip, when it says less than the name (GEL-250). */
  title?: string;
  onClick: (event: MouseEvent<HTMLButtonElement>) => void;
  children: ReactNode;
  /** Opens a menu: whether it is open. */
  menu?: boolean;
  /** Not in a narrow window. */
  wide?: boolean;
}) {
  return (
    <button
      ref={buttonRef}
      type="button"
      title={title}
      aria-label={label}
      aria-haspopup={menu === undefined ? undefined : "menu"}
      aria-expanded={menu}
      onClick={onClick}
      className={`lr-message-action${wide ? " is-wide-only" : ""}`}
    >
      {children}
    </button>
  );
}
