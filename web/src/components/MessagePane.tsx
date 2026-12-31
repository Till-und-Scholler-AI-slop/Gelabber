// Text-channel body: virtualised history, optimistic composer, own
// edit/delete. A send writes the pending overlay first, so the row is
// painted in the same frame; the server answer swaps the `tmp:` id, an
// error retains an independently recoverable send attempt.

import {
  memo,
  useCallback,
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { BlockedFold } from "../blocks/BlockedFold.tsx";
import { QuoteFoldContext, useQuoteFolds } from "../blocks/quotes.ts";
import { askReminder } from "../bookmarks/dialogStore.ts";
import {
  changeBookmark,
  useMarks,
  type BookmarkChange,
} from "../bookmarks/queries.ts";
import { useBlockedRuns } from "../blocks/useBlockedRuns.ts";
import type { WideSearch } from "../messages/MessageSearch.tsx";
import { MessageContextView } from "../messages/MessageContext.tsx";
import {
  clearMessageJump,
  peekMessageJump,
  popPlace,
  pushPlace,
  restoreOf,
  useMessageJump,
  type Anchor,
  type Place,
} from "../messages/messageJump.ts";
import {
  readBoundary,
  useMarkManyRead,
  useMarkRead,
  useReadState,
} from "../messages/readState.ts";
import { useUnreadHeld } from "../messages/unreadHold.ts";
import { opensInWindow, useUnreadWindow } from "../messages/unreadWindow.ts";
import {
  onlineManager,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import {
  scopeGeneration,
  stampHolds,
  takeStamp,
  useUserId,
} from "../auth/scope.ts";
import { serverKeys } from "../servers/queries.ts";
import type { Server } from "../servers/types.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { confirmWithUndo } from "./confirmedActions.ts";
import { useSession } from "../auth/session.ts";
import { useLocalDay } from "../lib/localDay.ts";
import { arrivals, type Arrival } from "../messages/arrivals.ts";
import {
  arrivedSince,
  markKey,
  confirmedPendingIds,
  isContinued,
  readMarkOf,
  unreadAnchor,
  visibleMessages,
  type ReadMark,
} from "../messages/pages.ts";
import {
  nonePending,
  displayPending,
  type SendAttempt,
  removePending,
  stopUpload,
  usePendingMessages,
} from "../messages/pending.ts";
import {
  useDeleteMessage,
  useEditMessage,
  useMessages,
  useSendMessage,
  type MessageEdit,
} from "../messages/queries.ts";
import { isSavedCopy } from "../saved/copy.ts";
import { isAudioType, isImageType, isVideoType } from "../messages/rules.ts";
import type { Names } from "../messages/excerpt.ts";
import type { PinListProps } from "../messages/PinnedMessages.tsx";
import { pinsKey, setPin, usePins } from "../messages/pins.ts";
import { hasTextPreview } from "../messages/textPreview.ts";
import type { Message } from "../messages/types.ts";
import { asGif } from "../messages/types.ts";
import { voiceOf } from "../messages/voiceMessage.ts";
import { stopVoicePlayback } from "../messages/voicePlayer.ts";
import { gifBox } from "../gifs/api.ts";
import { Avatar } from "./Avatar.tsx";
import { confirmAction } from "./confirm.ts";
import { notifyError } from "./toasts.ts";
import { personName } from "./personName.ts";
import { picturesHeight } from "./imageBox.ts";
import { ArrowDownIcon, BackIcon, HashIcon, SpeakerIcon } from "./Icons.tsx";
import { Button } from "./ui/Button.tsx";
import { SkeletonRows } from "./ui/Skeleton.tsx";
import { useAfterSkeleton } from "./ui/useAfterSkeleton.ts";
import { KeepPlace } from "./keepPlace.ts";
import { OpenViewer, type Viewed } from "./openViewer.ts";
import { Viewer } from "./Viewer.tsx";
import { useServerEmoji } from "./serverEmojiContext.ts";
import { MentionContext, useMentions } from "./mentionContext.ts";
import type { ChannelOption } from "../messages/channelLinks.ts";
import {
  fromWire,
  type MentionMember,
  type MentionMembers,
  type MentionRole,
} from "../messages/mentions.ts";
import type { NotificationTarget } from "./notificationTarget.ts";
import "./chat.css";
import { Composer } from "./Composer.tsx";
import { LookUp } from "./LookUp.tsx";
import { LookUpButton } from "./LookUpButton.tsx";
import { ConversationMenu, type NameMenuOf } from "./ConversationName.tsx";
import type { MenuEntry } from "./rowMenuEntries.ts";
import { closeLookUp, openLookUp } from "./memberPanelState.ts";
import { useLookUpPlace } from "./useLookUpPlace.ts";
import { ScheduledLine } from "../scheduled/ScheduledLine.tsx";
import { MessageRow } from "./MessageRow.tsx";
import { DeleteQuestion, PinQuestion } from "./MessageExcerpt.tsx";
import {
  clearEditDrafts,
  editLast,
  openEdit,
  saveEdit,
  setEditDraft,
} from "./editDrafts.ts";
import {
  AttemptActionsContext,
  ConversationPath,
  JumpTo,
  Bookmarking,
  Pinning,
  NameMenu,
  type AttemptActions,
  type ComposerHandle,
} from "./messagePaneContext.ts";
import { dayBreak, dayLabel, formatWhen } from "./messageTime.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { useTextCommands } from "./useTextCommands.ts";
import { useMessageScroll } from "./useMessageScroll.ts";
import { useMessageListKeys } from "./messageListKeys.ts";
import { paneJump } from "./shellShortcuts.ts";
import { holdsText } from "./composerFocus.ts";
import { usePaneSearch } from "./usePaneSearch.ts";

const NO_MEMBERS: readonly MentionMember[] = [];
const NO_ROLES: readonly MentionRole[] = [];
const NO_CHANNELS: readonly ChannelOption[] = [];
const NO_ITEMS: Message[] = [];
const NO_PLACES: readonly Place[] = [];
const subscribeOnline = (changed: () => void) =>
  onlineManager.subscribe(changed);
const isOnline = () => onlineManager.isOnline();
/** Where "Neu" stands, to compare two marks. */
export function MessagePane({
  title,
  notice,
  actions,
  channelId,
  channelName,
  about,
  path,
  canSend: maySend,
  canEdit: mayEdit = maySend,
  readOnlyNote,
  preview,
  canReact: mayReact,
  canSendFiles: maySendFiles = false,
  textOnly,
  canModerate: mayModerate = false,
  canPin: mayPin = false,
  canMentionEveryone = false,
  mention = "#",
  voice = false,
  members = NO_MEMBERS,
  lookUpNames,
  mentionable,
  roles = NO_ROLES,
  channels = NO_CHANNELS,
  notify,
  menu,
  peer,
  start,
  begin,
  wideSearch,
  footer,
  composer: composerSlot,
  onDraftChange,
  onDraftStop,
}: {
  /** Header content left of the search button: icon and channel name. */
  title: ReactNode;
  /** Optional strip below the header, e.g. the live hint. */
  notice?: ReactNode;
  /** Extra header buttons right of the search, e.g. the member list toggle. */
  actions?: ReactNode;
  channelId: string;
  channelName: string;
  /** What the conversation is about, at the top of its details. */
  about?: ReactNode;
  /** The conversation's address (`appLinks.conversationPath`). */
  path: string;
  canSend: boolean;
  /** May edit their own messages; a closed post takes no new ones, but its
   * edits (GEL-272). As `canSend` unless given. */
  canEdit?: boolean;
  /** Why the user does not write here, where `canSend` is false and the
   * channel says why (GEL-92). */
  readOnlyNote?: string;
  /** A role preview (GEL-110): no row changes anything, the user's own
   * messages and reactions included; where the role `writes`, the
   * composer's field shows, disabled, over `readOnlyNote`. */
  preview?: { writes: boolean };
  /** May add reactions; in a server channel `add_reactions`, which a
   * member can hold without `send_messages` (GEL-329). */
  canReact: boolean;
  canSendFiles?: boolean;
  /** A message request (#563): the composer offers text alone. */
  textOnly?: boolean;
  canModerate?: boolean;
  /** May pin and unpin messages (GEL-116). */
  canPin?: boolean;
  /** Offer `@everyone` / `@here` in a server channel's suggestions. */
  canMentionEveryone?: boolean;
  /** `#` for a server channel, `@` for a DM, none for a group, which is
   * named by its name alone (GEL-311). */
  mention?: "#" | "@" | "";
  /** The chat of a voice channel (GEL-211): named without the `#`. */
  voice?: boolean;
  /** Who can be mentioned here: the server's members, a DM's two people. */
  members?: MentionMembers;
  /** Asks who a draft can mean while `members` is `partial`. */
  lookUpNames?: (text: string) => void;
  /** Who the `@…` suggestions offer, when not all of `members`: in a
   * channel limited to roles, those who can read it. */
  mentionable?: readonly MentionMember[];
  /** The server's roles, for role mentions (GEL-107). */
  roles?: readonly MentionRole[];
  /** The server's channels, for `#name` links (GEL-338). */
  channels?: readonly ChannelOption[];
  /** Whose notifications the menu of the name sets. */
  notify?: NotificationTarget;
  /** What that menu offers after them. */
  menu?: readonly MenuEntry[];
  /** A DM's other person, shown where its history begins. */
  peer?: {
    id: string;
    name: string;
    avatar_url: string | null;
    deleted?: boolean;
  };
  /** Under the line where the history begins: a server channel's audience
   * and next step (GEL-103), a DM's relation and actions (GEL-289);
   * `empty` while it has no messages. */
  start?: (empty: boolean) => ReactNode;
  /** In place of the lines where the history begins: a post's title
   * (GEL-272). */
  begin?: ReactNode;
  /** What the search covers beyond this conversation (GEL-137); without it
   * the search stays in the conversation. */
  wideSearch?: WideSearch;
  footer?: ReactNode;
  /** In place of the composer: a message request's answer bar (#563). */
  composer?: ReactNode;
  onDraftChange?: (value: string) => void;
  onDraftStop?: () => void;
}) {
  const t = useT(chat);
  const tc = useT(common);
  const user = useSession((s) => s.user);
  const query = useMessages(channelId, true);
  // What this device kept of the conversation (GEL-339): to read, and not
  // to answer or change until the server has said what is there now.
  const saved = isSavedCopy(query);
  const online = useSyncExternalStore(subscribeOnline, isOnline);
  const canSend = maySend && !saved;
  const canEdit = mayEdit && !saved;
  const canReact = mayReact && !saved;
  const canSendFiles = maySendFiles && !saved;
  const canModerate = mayModerate && !saved;
  const canPin = mayPin && !saved;
  const readOnly = preview !== undefined || saved;
  const searchScope = `${user?.id ?? "anonymous"}:${channelId}`;
  // Open edits stay while their rows scroll out of view, not past the
  // conversation or the account.
  useEffect(() => () => clearEditDrafts(channelId), [channelId, user?.id]);
  useEffect(() => stopVoicePlayback, [channelId]);
  const paneRef = useRef<HTMLDivElement>(null);
  const {
    tab: lookUpTab,
    beside,
    covers: lookUpCovers,
  } = useLookUpPlace(searchScope, paneRef);
  const search = usePaneSearch({
    channelId,
    scope: searchScope,
    wide: wideSearch,
    members,
    open: lookUpTab !== null,
    onOpen: () => openLookUp(searchScope, "all"),
  });
  const { setText: setSearchText } = search;
  // Per channel and account, like the search: a switch closes it.
  const [viewer, setViewer] = useState<{
    scope: string;
    viewed: Viewed;
    /** Its message was in the list; gone from it again means deleted. */
    listed?: boolean;
  } | null>(null);
  const openViewer = useCallback(
    (viewed: Viewed) => setViewer({ scope: searchScope, viewed }),
    [searchScope],
  );
  const panesRef = useRef<HTMLDivElement>(null);
  // The opening row is gone: the topmost row in view, so a keyboard user
  // stays in the list instead of on <body>.
  const focusList = useCallback(() => {
    const log = panesRef.current?.querySelector<HTMLElement>('[role="log"]');
    if (!log) return;
    const top = log.getBoundingClientRect().top;
    const row = [...log.querySelectorAll<HTMLElement>(".lr-message-row")].find(
      (candidate) => candidate.getBoundingClientRect().bottom > top,
    );
    row?.focus({ preventScroll: true });
  }, []);
  // A reply's original: scrolled to in the list, or shown in its context.
  // `focus`: the keyboard's focus goes along.
  const [focusRequest, setFocusRequest] = useState<{
    id: string;
    n: number;
    focus: boolean;
  } | null>(null);
  // A message asked for from outside (the overview's "Geteilt", a link)
  // opens in its context, as a search hit does. Read around `id`, framing
  // `target`, opened at `at` when going back to a place in a context.
  const [contextTarget, setContextTarget] = useState<{
    scope: string;
    id: string;
    target?: string;
    at?: Anchor;
    /** Counts the openings: going back to the same place opens anew. */
    n: number;
  } | null>(() => {
    const id = peekMessageJump(channelId);
    return id ? { scope: searchScope, id, n: 0 } : null;
  });
  const openContext = useCallback(
    (id: string, target?: string, at?: Anchor) =>
      setContextTarget((previous) => ({
        scope: searchScope,
        id,
        target,
        at,
        n: (previous?.n ?? 0) + 1,
      })),
    [searchScope],
  );
  // Where the reader was before each jump, per channel and account: what
  // "Zurück zur vorherigen Stelle" goes back to (GEL-314).
  const [back, setBack] = useState<{
    scope: string;
    places: readonly Place[];
  }>({ scope: searchScope, places: [] });
  const places = back.scope === searchScope ? back.places : NO_PLACES;
  // The row on top of the list and of the context view, as last scrolled.
  const listPlace = useRef<Anchor | null>(null);
  const contextPlace = useRef<Anchor | null>(null);
  // A row of the list to show at a place again.
  const [restoreRequest, setRestoreRequest] = useState<
    (Anchor & { n: number }) | null
  >(null);
  useEffect(() => clearMessageJump(channelId), [channelId]);
  const showingContext = contextTarget?.scope === searchScope;
  // Esc marks this conversation read, Shift+Esc its whole server (#245),
  // which says so with "Rückgängig" (GEL-225). Only an Esc nothing else
  // used: a dialog, a menu, the search, an edit or the mention list
  // closing takes it first.
  const markManyRead = useMarkManyRead();
  // The server's name for the notice, read when it is needed: a pane that
  // watched the server list would render again whenever it arrives.
  const queryClient = useQueryClient();
  const userId = useUserId();
  const markReadNow = (server = false) => {
    const serverId = notify?.serverId;
    if (!server || !serverId) {
      void markManyRead({ channel: channelId }).catch(() => {});
      return;
    }
    const name = queryClient
      .getQueryData<Server[]>(serverKeys.list(userId, scopeGeneration()))
      ?.find((row) => row.id === serverId)?.name;
    void markManyRead({ server: serverId })
      .then((undo) => {
        if (name)
          confirmWithUndo(
            translate(notifications, "done.markedRead", { name }),
            undo,
          );
      })
      .catch((error: unknown) =>
        notifyError(error, translate(shell, "rowMenu.notMarkedRead")),
      );
  };
  const lookUpToggle = useRef<HTMLButtonElement>(null);
  const hideLookUp = () => {
    closeLookUp(searchScope);
    setSearchText("");
    // In the history's place it hid the header with the button.
    requestAnimationFrame(() =>
      lookUpToggle.current?.focus({ preventScroll: true }),
    );
  };
  const onEscape = useEffectEvent((server: boolean) => {
    if (lookUpTab !== null) hideLookUp();
    else markReadNow(server);
  });
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (
        event.key !== "Escape" ||
        event.defaultPrevented ||
        event.isComposing ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey ||
        document.querySelector("dialog:modal, details[open]")
      )
        return;
      onEscape(event.shiftKey);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  // Where "Neu" goes: the read position when the channel was opened, kept
  // while reading so the divider does not jump.
  const { data: readRows, isError: readStateFailed } = useReadState();
  const readRow = readRows?.find((row) => row.channel_id === channelId);
  const [newAfter, setNewAfter] = useState<ReadMark | null | undefined>(
    undefined,
  );
  // Set while the list shows the stretch around the first unread message
  // instead of the conversation's end (GEL-1045).
  const [windowMark, setWindowMark] = useState<ReadMark | null>(null);
  const history = saved ? undefined : query.data;
  const stretch = useUnreadWindow(
    channelId,
    windowMark,
    history,
    !query.isFetching,
  );
  if (windowMark && stretch.over) setWindowMark(null);
  // The read state came after the messages: their end is on screen, and stays
  // there until the stretch is read.
  const [readKnownFirst] = useState(readRows !== undefined);
  const [endStays, setEndStays] = useState(false);
  const opensAway = windowMark !== null && !stretch.over;
  const awaited = opensAway && endStays && !stretch.items;
  const windowed = opensAway && !awaited;
  // How many were unread then, for the bar; null once they are read.
  const [unreadCount, setUnreadCount] = useState<number | null>(null);
  if (newAfter === undefined && (readRows || readStateFailed)) {
    const count = readRow?.unread_count ?? 0;
    const mark = readMarkOf(readRow, count);
    setNewAfter(mark);
    setUnreadCount(mark ? count : null);
    if (opensInWindow(history, mark, count)) {
      setWindowMark(mark);
      setEndStays(!readKnownFirst && query.data !== undefined);
    }
  }
  if (unreadCount !== null && readRow?.unread_count === 0) setUnreadCount(null);
  // Marked unread here (GEL-225): "Neu" moves to where it is unread now.
  const held = useUnreadHeld(channelId);
  if (held && readRow && newAfter !== undefined) {
    const mark = readMarkOf(readRow, readRow.unread_count);
    if (markKey(mark) !== markKey(newAfter)) setNewAfter(mark);
  }
  // Whether the list opened at the first unread row rather than the end.
  const [openedAtUnread, setOpenedAtUnread] = useState(false);
  const [unreadJump, setUnreadJump] = useState(0);
  const contextEdit = useEditMessage(channelId);
  const contextRemove = useDeleteMessage(channelId);
  const [atLatest, setAtLatest] = useState(false);
  const [atEnd, setAtEnd] = useState(false);
  const trackEnd = useCallback(
    (now: boolean) => {
      // Scrolled away before the stretch came: the reader stays where they are.
      if (awaited && atEnd && !now) setWindowMark(null);
      setAtEnd(now);
    },
    [awaited, atEnd, setWindowMark],
  );
  const [latestRequest, setLatestRequest] = useState(0);
  // To the newest message, out of a context too: nothing to go back to.
  const toLatest = useCallback(() => {
    if (lookUpCovers) closeLookUp(searchScope);
    setContextTarget(null);
    setWindowMark(null);
    setBack({ scope: searchScope, places: [] });
    setLatestRequest((value) => value + 1);
  }, [searchScope, lookUpCovers, setWindowMark]);
  const attempts = usePendingMessages((s) => s.attempts);
  const channelAttempts = useMemo(
    () =>
      Object.values(attempts).filter(
        (attempt) => attempt.channelId === channelId,
      ),
    [attempts, channelId],
  );
  const attemptsById = useMemo(
    () => new Map(channelAttempts.map((attempt) => [attempt.id, attempt])),
    [channelAttempts],
  );
  const author = useMemo(
    () =>
      user
        ? { id: user.id, name: user.name, avatar_url: user.avatar_url }
        : null,
    [user],
  );
  const resend = useSendMessage(
    channelId,
    author ?? { id: "", name: "", avatar_url: null },
  ).mutate;
  const composer = useRef<ComposerHandle>(null);
  const attemptActions = useMemo<AttemptActions>(
    () => ({
      retry: (attempt) =>
        resend({ content: attempt.content, attemptId: attempt.id }),
      edit: (attempt) => composer.current?.takeBack(attempt),
      cancel: (attempt) => {
        const stopped = stopUpload(attempt.id);
        // A voice message has no draft to go back to: its row offers to send
        // it again or drop it.
        if (stopped && !stopped.files.some(voiceOf))
          composer.current?.takeBack(stopped);
      },
      canSendFiles,
    }),
    [resend, canSendFiles],
  );
  const pending = usePendingMessages(
    (s) => s.byChannel[channelId] ?? nonePending,
  );
  const items = useMemo(
    () => visibleMessages(query.data?.pages ?? [], pending),
    [query.data?.pages, pending],
  );
  // What the list shows: `items` is the conversation's end all the while.
  const shown = windowed ? (stretch.items ?? NO_ITEMS) : items;
  const listed = useCallback(
    (id: string) =>
      shown.some((message) => message.id === id) ||
      items.some((message) => message.id === id),
    [shown, items],
  );
  /** Before the list goes to a row only the conversation's end has. */
  const leaveWindowFor = useCallback(
    (id: string) => {
      if (!shown.some((message) => message.id === id)) setWindowMark(null);
    },
    [shown, setWindowMark],
  );
  const goTo = useCallback(
    (id: string, focus = false) => {
      // Beside the chat the hits stay; in its place they make room, and
      // the look-up opens at them again.
      if (lookUpCovers) closeLookUp(searchScope);
      if (listed(id)) {
        setContextTarget(null);
        leaveWindowFor(id);
        setFocusRequest((previous) => ({
          id,
          n: (previous?.n ?? 0) + 1,
          focus,
        }));
      } else openContext(id);
    },
    [leaveWindowFor, listed, lookUpCovers, openContext, searchScope],
  );
  // The list at this row, this far from the top: back from a jump, or
  // handed over by a context view that reached the newest message.
  const showInList = useCallback(
    (anchor: Anchor) => {
      setContextTarget(null);
      leaveWindowFor(anchor.id);
      setRestoreRequest((previous) => ({
        ...anchor,
        n: (previous?.n ?? 0) + 1,
      }));
    },
    [leaveWindowFor],
  );
  // A jump the reader can go back from: a reply's original, a link. Where
  // the reader is now goes on the stack first.
  const jumpTo = useCallback(
    (id: string) => {
      const inContext = showingContext;
      // The same hit once more: the way back stays the one before it.
      if (inContext && (contextTarget?.target ?? contextTarget?.id) === id) {
        goTo(id, true);
        return;
      }
      const anchor = inContext ? contextPlace.current : listPlace.current;
      const place: Place =
        inContext && anchor && contextTarget
          ? {
              at: "context",
              target: contextTarget.target ?? contextTarget.id,
              ...anchor,
            }
          : inContext || atLatest || !anchor
            ? { at: "latest" }
            : { at: "list", ...anchor };
      setBack({ scope: searchScope, places: pushPlace(places, place) });
      goTo(id, true);
    },
    [atLatest, contextTarget, goTo, places, searchScope, showingContext],
  );
  const goBack = () => {
    const popped = popPlace(places);
    if (!popped) return;
    setBack({ scope: searchScope, places: popped.rest });
    const shown = restoreOf(popped.place, listed);
    if (shown.show === "latest") {
      setContextTarget(null);
      setWindowMark(null);
      setLatestRequest((value) => value + 1);
    } else if (shown.show === "list") showInList(shown);
    else {
      openContext(shown.id, shown.target, shown);
    }
    // The pill goes with the last place: stay in the list rather than on
    // <body>, once it shows that place.
    if (popped.rest.length === 0 && shown.show !== "context")
      requestAnimationFrame(focusList);
  };
  // Asked for while the pane is open too: a link to a message of this
  // conversation.
  const takeJump = useEffectEvent(() => {
    const id = peekMessageJump(channelId);
    if (!id) return;
    clearMessageJump(channelId);
    jumpTo(id);
  });
  useEffect(() => useMessageJump.subscribe(() => takeJump()), []);
  const serverEmoji = useServerEmoji();
  // ↑ in the empty composer.
  const editLastOwn = () => {
    const id = canSend
      ? editLast(
          channelId,
          items,
          user?.id,
          members,
          roles,
          channels,
          serverEmoji,
        )
      : null;
    if (id) goTo(id);
    return id !== null;
  };
  const pinsQuery = usePins(channelId);
  const pins = pinsQuery.data;
  const pinning = useMemo(
    () =>
      canPin && pins
        ? {
            pinned: new Set(pins.pins.map((pin) => pin.message.id)),
            set: (message: Message, on: boolean) =>
              void changePin(queryClient, message, on, {
                members,
                roles,
                channels,
                emoji: serverEmoji,
              }),
          }
        : null,
    [canPin, pins, queryClient, members, roles, channels, serverEmoji],
  );
  const marks = useMarks().data;
  const bookmarking = useMemo(
    () =>
      marks
        ? {
            marks,
            save: (id: string) =>
              void setBookmark(queryClient, id, { do: "save" }),
            remove: (id: string) =>
              void setBookmark(queryClient, id, { do: "remove" }),
            remind: (id: string) =>
              askReminder(id, marks.get(id)?.remind_at ?? null),
          }
        : null,
    [marks, queryClient],
  );
  const textCommands = useTextCommands({
    // Turned down, its result waits in the message's editor, as a row's
    // own save does.
    edit: (id, content) =>
      saveEdit(contextEdit, id)(content, () => {
        const text = fromWire(content, members, roles, channels, serverEmoji);
        openEdit(channelId, id, text, false);
      }),
    items,
    me: user?.id,
    canReact,
    folds: !peer,
    onEdited: goTo,
    onReacted: toLatest,
  });
  // A saved copy ends where it was stored: nothing newer to go to.
  const awayFromLatest = opensAway || (!atEnd && !saved && items.length > 0);
  const overlay = showingContext || lookUpCovers;
  const pills =
    !lookUpCovers && (places.length > 0 || showingContext || awayFromLatest);
  // Umschalt+Bild↑ to the first unread message, as "Springen" does; with
  // nothing unread it does nothing. Umschalt+Bild↓ and Strg/⌘+Ende to the
  // newest, as its pill does (GEL-213).
  const toFirstUnread = () => {
    if (
      !windowed &&
      opensInWindow(history, newAfter ?? null, unreadCount ?? 0)
    ) {
      setWindowMark(newAfter ?? null);
      setEndStays(false);
    }
    setUnreadJump((value) => value + 1);
  };
  const jumpByKey = useEffectEvent((jump: "firstUnread" | "latest") => {
    if (jump === "latest") toLatest();
    else if (unreadCount !== null && !overlay) toFirstUnread();
  });
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (
        event.defaultPrevented ||
        event.isComposing ||
        document.querySelector("dialog:modal")
      )
        return;
      const jump = paneJump(event, {
        inText: holdsText(document.activeElement),
      });
      if (!jump) return;
      event.preventDefault();
      jumpByKey(jump);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  // "Anzeigen" under the composer: to the row that was not sent, and onto
  // its first action once the list rendered it there.
  const showAttempt = useCallback(
    (id: string) => {
      goTo(id);
      const index = items.findIndex((message) => message.id === id);
      let frames = 10;
      const focusAction = () => {
        const action = panesRef.current?.querySelector<HTMLElement>(
          `[role="log"] [data-index="${index}"] .lr-message-failure button:not(:disabled)`,
        );
        if (action) action.focus({ preventScroll: true });
        else if (--frames > 0) requestAnimationFrame(focusAction);
      };
      if (index >= 0) requestAnimationFrame(focusAction);
    },
    [goTo, items],
  );

  // The newest row when the reader left the end: what others wrote since
  // is counted on the way back.
  const [awayFrom, setAwayFrom] = useState<string | null>(null);
  const newestId = items.at(-1)?.id;
  if (atLatest && awayFrom !== null) setAwayFrom(null);
  else if (!atLatest && awayFrom === null && newestId) setAwayFrom(newestId);
  const arrived = awayFrom ? arrivedSince(items, awayFrom, user?.id) : 0;
  const hasOlder = windowed ? stretch.hasOlder : Boolean(query.hasNextPage);
  const opensAt = unreadAnchor(shown, newAfter ?? null, hasOlder);
  const firstUnread = opensAt.kind === "row" ? shown[opensAt.index] : undefined;

  // Close the picture or text with its message when that is deleted. A result
  // of the search may not be in the loaded list: only "was there, now gone".
  if (viewer) {
    const { viewed } = viewer;
    const id = "file" in viewed ? viewed.file.attachment.id : viewed.image.id;
    const listed = shown.some((message) =>
      message.attachments.some((attachment) => attachment.id === id),
    );
    if (listed && !viewer.listed) setViewer({ ...viewer, listed });
    else if (!listed && viewer.listed) setViewer(null);
  }

  const latest = readBoundary(items);
  const read = useMarkRead(
    channelId,
    latest?.id,
    atLatest && !lookUpCovers,
    !saved && !query.isFetching && (!query.error || query.isFetchNextPageError),
  );

  useEffect(() => displayPending(channelId), [channelId]);
  useEffect(() => {
    const pages = query.data?.pages ?? [];
    for (const id of confirmedPendingIds(pages, pending)) {
      removePending(channelId, id);
    }
  }, [channelId, pending, query.data?.pages]);
  const fetchNextPage = query.fetchNextPage;
  const hasNextPage = query.hasNextPage;
  const isFetchingNextPage = query.isFetchingNextPage;
  // Not while the history is read: an older page would cancel a read again
  // of the loaded pages (a gap, a reconnect), whose newest rows then stay
  // stale. The list asks once that read ended (GEL-507).
  const reading = query.isFetching || saved;
  const onLoadOlder = useCallback(() => {
    if (hasNextPage && !reading && !query.isFetchNextPageError)
      void fetchNextPage();
  }, [hasNextPage, reading, fetchNextPage, query.isFetchNextPageError]);
  const mentions = useMemo(
    () => ({
      members,
      mentionable: mentionable ?? members,
      roles,
      channels,
      me: user?.id,
      keywords: canMentionEveryone,
      lookUp: lookUpNames,
    }),
    [
      members,
      mentionable,
      roles,
      channels,
      user?.id,
      canMentionEveryone,
      lookUpNames,
    ],
  );

  const quoteFolds = useQuoteFolds(!peer);

  const nameMenu = useMemo<NameMenuOf | null>(
    () =>
      notify
        ? ({ anchor, onClose }) => (
            <ConversationMenu
              target={notify}
              path={path}
              extra={menu}
              anchor={anchor}
              onClose={onClose}
            />
          )
        : null,
    [notify, path, menu],
  );
  const pinList: PinListProps = {
    channelId,
    query: pinsQuery,
    names: { members, roles, channels, emoji: serverEmoji },
    fold: !peer,
    onJump: jumpTo,
    onUnpin: pinning ? (message) => pinning.set(message, false) : undefined,
  };

  return (
    <MentionContext.Provider value={mentions}>
      <QuoteFoldContext.Provider value={quoteFolds}>
        <div
          ref={paneRef}
          className="lr-message-pane flex min-h-0 flex-1"
          data-look-up={
            lookUpTab === null ? undefined : beside ? "beside" : "covers"
          }
        >
          <div className="lr-message-pane__chat">
            <header className="lr-channel-header">
              <NameMenu.Provider value={nameMenu}>{title}</NameMenu.Provider>
              <LookUpButton
                ref={lookUpToggle}
                open={lookUpTab !== null}
                news={pins?.unseen}
                onClick={() =>
                  lookUpTab !== null
                    ? hideLookUp()
                    : (openLookUp(searchScope, pins?.unseen ? "pins" : "all"),
                      search.focus())
                }
              />
              {actions}
            </header>
            {notice}
            {read.error ? (
              <p className="lr-inline-notice" role="status">
                <span>{t("pane.readNotSaved")}</span>
                <button type="button" onClick={read.retry}>
                  {tc("tryAgain")}
                </button>
              </p>
            ) : null}
            <OpenViewer.Provider value={openViewer}>
              <ConversationPath.Provider value={path}>
                <JumpTo.Provider value={jumpTo}>
                  <AttemptActionsContext.Provider value={attemptActions}>
                    <Pinning.Provider value={pinning}>
                      <Bookmarking.Provider value={bookmarking}>
                        <div
                          ref={panesRef}
                          className="lr-pane-body relative flex min-h-0 flex-1 flex-col"
                        >
                          {unreadCount !== null &&
                          openedAtUnread &&
                          !overlay ? (
                            <section
                              className="lr-unread-bar"
                              aria-label={t("unread.messages")}
                            >
                              <p>
                                <strong>
                                  {t("pane.newMessages", {
                                    count: unreadCount,
                                    // The server counts up to 100.
                                    n:
                                      unreadCount > 99
                                        ? "99+"
                                        : String(unreadCount),
                                  })}
                                </strong>
                                {firstUnread
                                  ? ` ${t("pane.unreadSince", { when: formatWhen(firstUnread.created_at) })}`
                                  : null}
                              </p>
                              <Button
                                size="sm"
                                variant="secondary"
                                onClick={toFirstUnread}
                              >
                                {t("pane.jump")}
                              </Button>
                              <Button
                                size="sm"
                                variant="ghost"
                                aria-keyshortcuts="Escape"
                                onClick={() => {
                                  markReadNow();
                                  // The bar goes with the unread messages: stay in the
                                  // list rather than on <body>.
                                  focusList();
                                }}
                              >
                                {t("pane.markRead")}
                                <kbd aria-hidden="true">Esc{/* i18n-ok */}</kbd>
                              </Button>
                            </section>
                          ) : null}
                          <div
                            className={`flex min-h-0 flex-1 flex-col ${overlay ? "invisible" : ""}`}
                            inert={overlay}
                            aria-hidden={overlay || undefined}
                          >
                            <MessageList
                              key={searchScope}
                              active={!overlay}
                              focusRequest={focusRequest}
                              restoreRequest={restoreRequest}
                              placeRef={listPlace}
                              channelId={channelId}
                              items={shown}
                              onAtLatest={setAtLatest}
                              onAtEnd={trackEnd}
                              latestRequest={latestRequest}
                              underPills={pills}
                              pillSpace={places.length > 0}
                              meId={user?.id}
                              newAfter={awaited ? undefined : newAfter}
                              unreadJump={unreadJump}
                              onOpened={setOpenedAtUnread}
                              attempts={attemptsById}
                              fold={!peer}
                              historyStart={
                                begin ?? (
                                  <HistoryStart
                                    mention={mention}
                                    voice={voice}
                                    channelName={channelName}
                                    peer={peer}
                                  >
                                    {start?.(items.length === 0)}
                                  </HistoryStart>
                                )
                              }
                              canModerate={canModerate}
                              readOnly={readOnly}
                              canSend={canSend}
                              canEdit={canEdit}
                              canReact={canReact}
                              hasOlder={hasOlder}
                              hasNewer={windowed}
                              loadingOlder={
                                windowed
                                  ? stretch.loadingOlder
                                  : isFetchingNextPage
                              }
                              reading={windowed ? stretch.fetching : reading}
                              onLoadOlder={
                                windowed ? stretch.loadOlder : onLoadOlder
                              }
                              onLoadNewer={
                                stretch.canLoadNewer
                                  ? stretch.loadNewer
                                  : undefined
                              }
                              ready={
                                windowed
                                  ? stretch.items !== undefined
                                  : !query.isPending
                              }
                              saved={saved && !windowed}
                              loadError={
                                windowed
                                  ? stretch.error
                                  : query.error
                                    ? query.isFetchNextPageError
                                      ? "paging"
                                      : "history"
                                    : null
                              }
                              onRetry={() => {
                                if (windowed) stretch.retry();
                                else if (query.isFetchNextPageError)
                                  void fetchNextPage();
                                else void query.refetch();
                              }}
                            />
                          </div>
                          {showingContext && !lookUpCovers ? (
                            <div className="lr-search-overlay absolute inset-0 flex min-h-0 flex-col">
                              <MessageContextView
                                key={contextTarget.n}
                                channelId={channelId}
                                messageId={contextTarget.id}
                                target={contextTarget.target}
                                at={contextTarget.at}
                                placeRef={contextPlace}
                                listed={listed}
                                onJoin={showInList}
                                underPills
                                renderMessage={(message) => (
                                  <ListRow
                                    message={message}
                                    meId={user?.id}
                                    canSend={canSend}
                                    canEdit={canEdit}
                                    canReact={canReact}
                                    canModerate={canModerate}
                                    readOnly={readOnly}
                                    edit={contextEdit.mutateAsync}
                                    remove={contextRemove.mutate}
                                  />
                                )}
                              />
                            </div>
                          ) : null}
                          {pills ? (
                            <div className="lr-jump-pills">
                              {places.length > 0 ? (
                                <button
                                  type="button"
                                  onClick={goBack}
                                  className="lr-jump-pill lr-jump-back"
                                  aria-label={t("pane.toPrevious")}
                                  title={t("pane.toPrevious")}
                                >
                                  <BackIcon size={15} />
                                  <span>{t("pane.toPrevious")}</span>
                                </button>
                              ) : null}
                              {showingContext || awayFromLatest ? (
                                <button
                                  type="button"
                                  onClick={toLatest}
                                  className={`lr-jump-pill lr-jump-latest${arrived > 0 && !showingContext ? " has-news" : ""}`}
                                >
                                  <ArrowDownIcon size={15} />
                                  <span>
                                    {arrived === 0 || showingContext
                                      ? t("pane.toLatest")
                                      : t("pane.newMessages", {
                                          count: arrived,
                                          n: String(arrived),
                                        })}
                                  </span>
                                </button>
                              ) : null}
                            </div>
                          ) : null}
                        </div>
                      </Bookmarking.Provider>
                    </Pinning.Provider>
                  </AttemptActionsContext.Provider>
                </JumpTo.Provider>
              </ConversationPath.Provider>
            </OpenViewer.Provider>
            <Viewer
              viewed={viewer?.scope === searchScope ? viewer.viewed : null}
              onClose={() => setViewer(null)}
              onJump={jumpTo}
              fallbackFocus={focusList}
            />
            {footer}
            <ScheduledLine channelId={channelId} />
            <div className="lr-toast-space" />
            {composerSlot ?? (
              <Composer
                key={user?.id ?? "anonymous"}
                handle={composer}
                channelId={channelId}
                channelName={channelName}
                canSend={canSend}
                readOnlyNote={
                  saved
                    ? t(online ? "pane.savedCopy" : "pane.savedCopyOffline")
                    : readOnlyNote
                }
                preview={!saved && (preview?.writes ?? false)}
                canSendFiles={canSendFiles}
                textOnly={textOnly}
                mention={voice ? "" : mention}
                voice={voice}
                post={begin !== undefined}
                author={author}
                attempts={channelAttempts}
                onSent={toLatest}
                onShowAttempt={showAttempt}
                onEditLast={editLastOwn}
                textCommands={textCommands}
                serverId={notify?.serverId}
                onDraftChange={onDraftChange}
                onDraftStop={onDraftStop}
              />
            )}
          </div>
          {lookUpTab === null ? null : (
            <OpenViewer.Provider value={openViewer}>
              <LookUp
                key={searchScope}
                search={search}
                searchLabel={t(
                  !search.searchesWide
                    ? "pane.searchLabel"
                    : wideSearch?.scope.in === "dms"
                      ? "pane.searchLabelDms"
                      : "pane.searchLabelServer",
                )}
                wide={wideSearch}
                beside={beside}
                onClose={hideLookUp}
                channelId={channelId}
                fold={!peer}
                onJump={jumpTo}
                about={about}
                tab={lookUpTab}
                onTab={(tab) => openLookUp(searchScope, tab)}
                pins={pinList}
              />
            </OpenViewer.Provider>
          )}
        </div>
      </QuoteFoldContext.Provider>
    </MentionContext.Provider>
  );
}

export function MessageList({
  active,
  channelId,
  items,
  meId,
  newAfter,
  canModerate,
  readOnly = false,
  canSend,
  canEdit,
  canReact,
  hasOlder,
  hasNewer = false,
  loadingOlder,
  reading,
  onLoadOlder,
  onLoadNewer,
  ready,
  saved = false,
  loadError,
  onRetry,
  onAtLatest,
  onAtEnd,
  latestRequest,
  underPills = false,
  pillSpace = false,
  focusRequest,
  restoreRequest,
  placeRef,
  unreadJump,
  onOpened,
  attempts,
  fold,
  historyStart,
}: {
  active: boolean;
  channelId: string;
  items: Message[];
  meId: string | undefined;
  /** Last read message when the channel opened; "Neu" goes after it.
   *  `undefined` while the read state is not known yet. */
  newAfter: ReadMark | null | undefined;
  canModerate: boolean;
  /** A role preview (GEL-110): no row changes anything. */
  readOnly?: boolean;
  canSend: boolean;
  canEdit?: boolean;
  canReact: boolean;
  hasOlder: boolean;
  /** The last row is not the conversation's newest. */
  hasNewer?: boolean;
  loadingOlder: boolean;
  /** A read of the history is in flight, an older page or not. */
  reading: boolean;
  onLoadOlder: () => void;
  /** Reads on below the last row; absent while nothing is missing there. */
  onLoadNewer?: () => void;
  ready: boolean;
  /** The rows are what this device kept, not read from the server yet. */
  saved?: boolean;
  loadError: "history" | "paging" | "newer" | null;
  onRetry: () => void;
  onAtLatest: (value: boolean) => void;
  onAtEnd?: (value: boolean) => void;
  latestRequest: number;
  /** The jump pills lie over the list. */
  underPills?: boolean;
  /** The way back stays at the end of the list too: room under the last
   * row, so it covers none. The pill to the newest is gone there. */
  pillSpace?: boolean;
  /** Scroll to this loaded row and highlight it (a reply's original). */
  focusRequest: { id: string; n: number; focus?: boolean } | null;
  /** Show this loaded row this far from the top again. */
  restoreRequest?: (Anchor & { n: number }) | null;
  /** Written with the row on top and its distance from the top. */
  placeRef?: { current: Anchor | null };
  /** Bumped by "Springen": back to the first unread row. */
  unreadJump: number;
  /** Whether the list opened at the first unread row, once it decided. */
  onOpened: (atUnread: boolean) => void;
  /** Send attempts by the `tmp:` id of their row. */
  attempts: ReadonlyMap<string, SendAttempt>;
  /** Fold the messages of people the user blocks (#565): on servers. */
  fold: boolean;
  /** Above the oldest message once there is nothing older. */
  historyStart: ReactNode;
}) {
  const t = useT(chat);
  const display = useInterfacePreferences((s) => s.messageDisplay);
  const textScale = useInterfacePreferences((s) => s.messageScale);
  const compact = display === "compact";
  const runs = useBlockedRuns(items, fold);
  // Runs opened with "Anzeigen", by their first message, while the list is
  // shown.
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const edit = useEditMessage(channelId);
  const remove = useDeleteMessage(channelId);
  // Day dividers and the times beside the rows read the clock as they
  // render; this renders them again when the date changes.
  const day = useLocalDay();
  // Rows that just came in live fade in (arrivals.ts); each row keeps what
  // it was told when it mounted.
  const [shownItems, setShownItems] = useState(items);
  const [arrived, setArrived] = useState<ReadonlyMap<string, Arrival>>(
    () => new Map(),
  );
  if (shownItems !== items) {
    setShownItems(items);
    setArrived(arrivals(shownItems, items, meId));
  }
  const revealed = useAfterSkeleton(!ready);
  const opensAt = unreadAnchor(items, newAfter ?? null, hasOlder);
  const newIndex = opensAt.kind === "row" ? opensAt.index : -1;

  const {
    scrollRef,
    contentRef,
    virtualizer,
    highlighted,
    keepPlace,
    handlers,
  } = useMessageScroll({
    active,
    items,
    newAfter,
    hasOlder,
    hasNewer,
    loadingOlder,
    reading,
    onLoadOlder,
    onLoadNewer,
    ready,
    saved,
    loadError,
    onAtLatest,
    onAtEnd,
    latestRequest,
    focusRequest,
    restoreRequest,
    placeRef,
    unreadJump,
    onOpened,
    rowLook: `${display} ${textScale}`,
    estimateSize: (index) => {
      const message = items[index]!;
      const pictures = message.attachments.filter((a) =>
        isImageType(a.content_type),
      );
      const images = pictures.length;
      const image = images > 0;
      // Players and file rows below the pictures.
      const extra = message.attachments.reduce(
        (sum, a) =>
          sum +
          (isVideoType(a.content_type)
            ? 280
            : isAudioType(a.content_type) && !a.voice
              ? 84
              : isImageType(a.content_type)
                ? 0
                : hasTextPreview(a)
                  ? 238
                  : 44),
        0,
      );
      const breaks =
        (index === 0 && !hasOlder ? 120 : 0) +
        (dayBreak(items[index - 1], message) ? 40 : 0) +
        (index === newIndex ? 28 : 0) +
        extra +
        ((message.reply || message.forward) && !message.system ? 22 : 0);
      const continued = isContinued(items[index - 1], message);
      const head = continued ? 16 : compact ? 24 : 60;
      if (message.system) return breaks + 30;
      if (message.poll)
        return breaks + head + 70 + message.poll.answers.length * 45;
      const gif = asGif(message.gif);
      if (gif)
        return breaks + gifBox(gif).height + (message.content ? 28 : 0) + head;
      // One picture's box is at most 400 px, several pictures a mosaic
      // of known shape (imageBox.ts), plus header and gaps.
      if (image) {
        const box = picturesHeight(pictures);
        return breaks + box + head;
      }
      return breaks + (continued ? 28 : compact ? 24 : 72);
    },
  });

  // One Tab stop for the rows; the arrow keys move inside (GEL-438).
  const keys = useMessageListKeys({
    scrollRef,
    contentRef,
    ids: () => items.map((message) => message.id),
    scrollToIndex: (index) =>
      virtualizer.scrollToIndex(index, { align: "auto" }),
  });

  return (
    <div
      ref={scrollRef}
      role="log"
      aria-label={t("list.label")}
      aria-busy={!ready || undefined}
      data-message-display={display}
      {...handlers}
      {...keys}
      style={{ overflowAnchor: "none", overscrollBehavior: "contain" }}
      className={[
        "relative flex min-h-0 flex-1 flex-col overflow-y-auto",
        underPills ? "lr-under-pills" : "",
        // So the pills cover no button below the last row either.
        pillSpace || loadError === "newer" ? "lr-pill-space" : "",
      ].join(" ")}
    >
      {loadError && loadError !== "newer" ? (
        <div role="alert" className="lr-list-state">
          <p>
            {t(loadError === "paging" ? "list.olderFailed" : "list.failed")}
          </p>
          <button
            type="button"
            onClick={onRetry}
            disabled={!ready || loadingOlder}
            className="lr-button-secondary"
          >
            {t("list.reload")}
          </button>
        </div>
      ) : null}
      {items.length > 0 || hasOlder || loadingOlder ? (
        // Always there with one height: a row above the list that changes
        // size shifts everything below it.
        <p className="lr-list-loading">
          {loadingOlder ? t("list.loadingOlder") : ""}
        </p>
      ) : null}
      <div
        // Pin a short list to the bottom with flex, not a viewport-sized
        // margin: that ResizeObserver loop (scrollbar on/off) is React #185.
        ref={contentRef}
        style={{ height: virtualizer.getTotalSize() }}
        className={`relative mt-auto w-full shrink-0 ${revealed ? "ui-reveal" : ""}`}
      >
        {virtualizer.getVirtualItems().map((row) => {
          const message = items[row.index];
          if (!message) return null;
          const previous = items[row.index - 1];
          const newDay = dayBreak(previous, message);
          const firstNew = row.index === newIndex;
          const continued =
            !newDay && !firstNew && isContinued(previous, message);
          const start = runs?.start[row.index] ?? -1;
          const startId = start === -1 ? undefined : items[start]?.id;
          const folded: "first" | "hidden" | null =
            startId === undefined || unfolded.has(startId)
              ? null
              : start === row.index
                ? "first"
                : "hidden";
          return (
            <div
              key={row.key}
              data-index={row.index}
              ref={virtualizer.measureElement}
              className={`absolute inset-x-0 ${message.id === highlighted ? "lr-message-highlight" : ""}`}
              style={{ top: row.start }}
            >
              {row.index === 0 && !hasOlder ? historyStart : null}
              {newDay ? (
                <div className="lr-day-divider" role="separator">
                  <span>{dayLabel(message.created_at)}</span>
                </div>
              ) : null}
              {firstNew ? (
                <div
                  className="lr-new-divider"
                  data-unread-start
                  role="separator"
                  aria-label={t("list.newDividerLabel")}
                >
                  <span>{t("list.newDivider")}</span>
                </div>
              ) : null}
              {folded === "hidden" ? null : folded === "first" ? (
                <BlockedFold
                  count={runs?.length.get(row.index) ?? 1}
                  onShow={() =>
                    setUnfolded((current) => new Set(current).add(message.id))
                  }
                />
              ) : (
                <KeepPlace.Provider value={keepPlace}>
                  <ListRow
                    message={message}
                    continued={continued}
                    arrival={arrived.get(message.id)}
                    meId={meId}
                    canSend={canSend}
                    canEdit={canEdit}
                    canReact={canReact}
                    canModerate={canModerate}
                    readOnly={readOnly}
                    attempt={attempts.get(message.id)}
                    day={day}
                    edit={edit.mutateAsync}
                    remove={remove.mutate}
                  />
                </KeepPlace.Provider>
              )}
            </div>
          );
        })}
      </div>
      {loadError === "newer" ? (
        <div role="alert" className="lr-list-state">
          <p>{t("context.newerFailed")}</p>
          <button
            type="button"
            onClick={onRetry}
            disabled={reading}
            className="lr-button-secondary"
          >
            {t("list.reload")}
          </button>
        </div>
      ) : null}
      {/* Below the empty rows box, which pins them to the bottom. */}
      {!ready && !loadError ? (
        <SkeletonRows count={6} avatars className="lr-list-skeleton" />
      ) : null}
      {ready && !loadError && items.length === 0 ? (
        <div className="lr-list-empty">
          {historyStart}
          <p>{t("list.empty")}</p>
        </div>
      ) : null}
    </div>
  );
}

/** A row of the list, the search hits or the jump-to context. Memoised: the
 * list renders on every step of a scroll and every measured height, the rows
 * in it mostly unchanged. */
const ListRow = memo(function ListRow(props: {
  message: Message;
  continued?: boolean;
  arrival?: Arrival;
  meId: string | undefined;
  canSend: boolean;
  canEdit?: boolean;
  canReact: boolean;
  canModerate: boolean;
  readOnly: boolean;
  attempt?: SendAttempt;
  /** Only to render the row's times again when the date changes. */
  day?: string;
  edit: (input: MessageEdit) => Promise<unknown>;
  remove: (id: string) => void;
}) {
  const { message, meId, canModerate, edit, remove } = props;
  const mine = message.author.id === meId;
  const { members, roles, channels } = useMentions();
  const emoji = useServerEmoji();
  return (
    <MessageRow
      message={message}
      continued={props.continued ?? false}
      arrival={props.arrival}
      mine={mine}
      canSend={props.canSend}
      canEdit={props.canEdit}
      canReact={props.canReact}
      canDelete={mine || canModerate}
      canModerate={canModerate}
      readOnly={props.readOnly}
      attempt={props.attempt}
      onEdit={saveEdit({ mutateAsync: edit }, message.id)}
      onDelete={async (skipConfirm) => {
        const names = { members, roles, channels, emoji };
        if (!skipConfirm && !(await confirmDelete(message, meId, names)))
          return;
        // An edit emptied to delete the message (GEL-108) goes with it.
        setEditDraft(message.channel_id, message.id, null);
        remove(message.id);
      }}
    />
  );
});

function confirmDelete(
  message: Message,
  meId: string | undefined,
  names: Names,
) {
  const own = message.author.id === meId;
  return confirmAction({
    title: own
      ? translate(chat, "delete.titleOwn")
      : translate(chat, "delete.titleOther", {
          name: personName(message.author),
        }),
    details: <DeleteQuestion message={message} names={names} />,
    confirmLabel: translate(common, "delete"),
  });
}

async function setBookmark(
  client: QueryClient,
  messageId: string,
  change: BookmarkChange,
) {
  const stamp = takeStamp();
  if (!stamp) return;
  try {
    await changeBookmark(client, stamp, messageId, change);
  } catch (error) {
    if (stampHolds(stamp))
      notifyError(
        error,
        translate(
          chat,
          change.do === "remove"
            ? "bookmarks.notRemoved"
            : "bookmarks.notSaved",
        ),
      );
  }
}

/** Pins the message once the user confirmed which one, or unpins it. */
async function changePin(
  client: QueryClient,
  message: Message,
  on: boolean,
  names: Names,
) {
  if (
    on &&
    !(await confirmAction({
      title: translate(chat, "pins.questionTitle"),
      details: <PinQuestion message={message} names={names} />,
      confirmLabel: translate(chat, "pins.pin"),
      tone: "neutral",
    }))
  )
    return;
  const stamp = takeStamp();
  try {
    await setPin(message.channel_id, message.id, on);
  } catch (error) {
    notifyError(
      error,
      translate(chat, on ? "pins.notPinned" : "pins.notUnpinned"),
    );
  }
  if (stamp)
    void client.invalidateQueries({
      queryKey: pinsKey(stamp, message.channel_id),
    });
}

/** Above the oldest message: the conversation has nothing older. */
function HistoryStart({
  mention,
  voice,
  channelName,
  peer,
  children,
}: {
  mention: "#" | "@" | "";
  voice: boolean;
  channelName: string;
  peer?: {
    id: string;
    name: string;
    avatar_url: string | null;
    deleted?: boolean;
  };
  /** The conversation's own lines, under the start line. */
  children?: ReactNode;
}) {
  if (mention !== "#")
    return (
      <div className="lr-history-start">
        {peer ? (
          <Avatar
            id={peer.id}
            name={peer.name}
            url={peer.avatar_url}
            size="lg"
            decorative
          />
        ) : null}
        <h2>{peer ? personName(peer) : channelName}</h2>
        {children}
      </div>
    );
  return (
    <div className="lr-history-start">
      <h2>
        {voice ? <SpeakerIcon size={20} /> : <HashIcon size={20} />}
        {channelName}
      </h2>
      {children}
    </div>
  );
}
