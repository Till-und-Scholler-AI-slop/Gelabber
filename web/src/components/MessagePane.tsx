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
  type ReactNode,
} from "react";
import { BlockedFold } from "../blocks/BlockedFold.tsx";
import { useBlockedRuns } from "../blocks/useBlockedRuns.ts";
import { MessageSearch, type WideSearch } from "../messages/MessageSearch.tsx";
import {
  rememberSearchesWide,
  useSearchesWide,
} from "../messages/searchScope.ts";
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
import { useQueryClient } from "@tanstack/react-query";
import { scopeGeneration, useUserId } from "../auth/scope.ts";
import { serverKeys } from "../servers/queries.ts";
import type { Server } from "../servers/types.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { confirmWithUndo } from "./confirmedActions.ts";
import { useSession } from "../auth/session.ts";
import { useLocalDay } from "../lib/localDay.ts";
import { arrivals, type Arrival } from "../messages/arrivals.ts";
import {
  arrivedSince,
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
} from "../messages/queries.ts";
import { isAudioType, isImageType, isVideoType } from "../messages/rules.ts";
import type { Message } from "../messages/types.ts";
import { asGif } from "../messages/types.ts";
import { voiceOf } from "../messages/voiceMessage.ts";
import { stopVoicePlayback } from "../messages/voicePlayer.ts";
import { gifBox } from "../gifs/api.ts";
import { Avatar } from "./Avatar.tsx";
import { confirmAction } from "./confirm.ts";
import { personName } from "./personName.ts";
import { ImageLightbox, type LightboxImage } from "./ImageLightbox.tsx";
import { picturesHeight } from "./imageBox.ts";
import {
  ArrowDownIcon,
  BackIcon,
  HashIcon,
  SearchIcon,
  SpeakerIcon,
} from "./Icons.tsx";
import { Button } from "./ui/Button.tsx";
import { FieldShell } from "./ui/FieldShell.tsx";
import { Input } from "./ui/Input.tsx";
import { SkeletonRows } from "./ui/Skeleton.tsx";
import { useAfterSkeleton } from "./ui/useAfterSkeleton.ts";
import { OpenImage } from "./openImage.ts";
import { useServerEmoji } from "./serverEmojiContext.ts";
import { MentionContext } from "./mentionContext.ts";
import type { ChannelOption } from "../messages/channelLinks.ts";
import {
  fromWire,
  type MentionMember,
  type MentionRole,
} from "../messages/mentions.ts";
import { NotificationBell } from "./NotificationSettingsDialog.tsx";
import type { NotificationTarget } from "./notificationTarget.ts";
import { useMuteClock } from "../messages/notificationSettings.ts";
import { isMuted } from "../messages/notifyLevel.ts";
import "./chat.css";
import { Composer } from "./Composer.tsx";
import { ScheduledLine } from "../scheduled/ScheduledLine.tsx";
import { MessageRow } from "./MessageRow.tsx";
import { clearEditDrafts, editLast, openEdit, saveEdit } from "./editDrafts.ts";
import {
  AttemptActionsContext,
  ConversationPath,
  JumpTo,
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
import { useDebouncedValue } from "./useDebouncedValue.ts";
import { isMac, keyNames, paneJump, searchKey } from "./shellShortcuts.ts";
import { holdsText } from "./composerFocus.ts";

const NO_MEMBERS: readonly MentionMember[] = [];
const NO_ROLES: readonly MentionRole[] = [];
const NO_CHANNELS: readonly ChannelOption[] = [];
const NO_PLACES: readonly Place[] = [];
// The key names follow the language, so they are read at render time.
const mac = isMac();
/** Where "Neu" stands, to compare two marks. */
const markKey = (mark: ReadMark | null) =>
  mark === null ? null : "id" in mark ? mark.id : mark.since;

export function MessagePane({
  title,
  notice,
  actions,
  channelId,
  channelName,
  path,
  canSend,
  readOnlyNote,
  preview,
  canReact,
  canSendFiles = false,
  canPoll,
  canModerate = false,
  canMentionEveryone = false,
  mention = "#",
  voice = false,
  members = NO_MEMBERS,
  mentionable,
  roles = NO_ROLES,
  channels = NO_CHANNELS,
  notify,
  peer,
  start,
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
  /** The conversation's address (`appLinks.conversationPath`). */
  path: string;
  canSend: boolean;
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
  canPoll?: boolean;
  canModerate?: boolean;
  /** Offer `@everyone` / `@here` in a server channel's suggestions. */
  canMentionEveryone?: boolean;
  /** `#` for a server channel, `@` for a DM. */
  mention?: "#" | "@";
  /** The chat of a voice channel (GEL-211): named without the `#`. */
  voice?: boolean;
  /** Who can be mentioned here: the server's members, a DM's two people. */
  members?: readonly MentionMember[];
  /** Who the `@…` suggestions offer, when not all of `members`: in a
   * channel limited to roles, those who can read it. */
  mentionable?: readonly MentionMember[];
  /** The server's roles, for role mentions (GEL-107). */
  roles?: readonly MentionRole[];
  /** The server's channels, for `#name` links (GEL-338). */
  channels?: readonly ChannelOption[];
  /** The bell in the header: notification settings of this conversation. */
  notify?: NotificationTarget;
  /** A DM's other person, shown where its history begins. */
  peer?: { name: string; avatar_url: string | null; deleted?: boolean };
  /** Under the line where a server channel's history begins (GEL-103):
   * whom it is for and the next step; `empty` while it has no messages. */
  start?: (empty: boolean) => ReactNode;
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
  const searchScope = `${user?.id ?? "anonymous"}:${channelId}`;
  // Open edits stay while their rows scroll out of view, not past the
  // conversation or the account.
  useEffect(() => () => clearEditDrafts(channelId), [channelId, user?.id]);
  useEffect(() => stopVoicePlayback, [channelId]);
  // What the header's search field holds, per channel and account; the
  // list shows its hits as soon as typing pauses (#377).
  const [search, setSearch] = useState<{ scope: string; text: string }>({
    scope: searchScope,
    text: "",
  });
  const searchText = search.scope === searchScope ? search.text : "";
  const setSearchText = useCallback(
    (text: string) => setSearch({ scope: searchScope, text }),
    [searchScope],
  );
  // What a shortcut asked for, until the field is left empty; else the
  // remembered choice.
  const [askedWide, setAskedWide] = useState<boolean | null>(null);
  const rememberedWide = useSearchesWide();
  const searchesWide =
    wideSearch !== undefined && (askedWide ?? rememberedWide);
  const typed = useDebouncedValue(search, 250);
  const searchQuery =
    searchText.trim() && typed.scope === searchScope ? typed.text.trim() : "";
  const searching = searchQuery !== "";
  // Per channel and account, like the search: a switch closes it.
  const [lightbox, setLightbox] = useState<{
    scope: string;
    image: LightboxImage;
    gallery?: LightboxImage[];
    from?: Message;
    /** Its message was in the list; gone from it again means deleted. */
    listed?: boolean;
  } | null>(null);
  const openImage = useCallback(
    (image: LightboxImage, gallery?: LightboxImage[], from?: Message) =>
      setLightbox({ scope: searchScope, image, gallery, from }),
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
  const [focusRequest, setFocusRequest] = useState<{
    id: string;
    n: number;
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
  const searchField = useRef<HTMLInputElement>(null);
  const closeSearch = useCallback(() => {
    setSearchText("");
    searchField.current?.focus({ preventScroll: true });
  }, [setSearchText]);
  const leaveSearchEmpty = () => {
    if (!searchText) setAskedWide(null);
  };
  // Strg/⌘+F searches this conversation instead of the page, with Umschalt
  // the whole server or all DMs; Strg+K stays the quick switcher (#324).
  // Only a modal dialog blocks it: the desktop drawers are dialogs that
  // stay open.
  const searchByKey = useEffectEvent((event: globalThis.KeyboardEvent) => {
    const field = searchField.current;
    const asked = searchKey(event, {
      modal: document.querySelector("dialog:modal") !== null,
      inSearch:
        document.activeElement !== field
          ? null
          : searchesWide
            ? "wide"
            : "conversation",
    });
    if (!asked || !field) return;
    event.preventDefault();
    field.focus();
    field.select();
    // After the focus, which starts with the remembered choice.
    setAskedWide(asked === "wide");
  });
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => searchByKey(event);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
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
      .catch(() => {});
  };
  const markByKey = useEffectEvent((server: boolean) => markReadNow(server));
  useEffect(() => {
    if (searching) return;
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (
        event.key !== "Escape" ||
        event.defaultPrevented ||
        event.isComposing ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey ||
        // An expanded text attachment is not a menu that Esc closes.
        document.querySelector(
          "dialog:modal, details[open]:not(.lr-attachment-text)",
        )
      )
        return;
      markByKey(event.shiftKey);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [searching]);
  // Where "Neu" goes: the read position when the channel was opened, kept
  // while reading so the divider does not jump.
  const { data: readRows, isError: readStateFailed } = useReadState();
  const readRow = readRows?.find((row) => row.channel_id === channelId);
  const [newAfter, setNewAfter] = useState<ReadMark | null | undefined>(
    undefined,
  );
  // How many were unread then, for the bar; null once they are read.
  const [unreadCount, setUnreadCount] = useState<number | null>(null);
  if (newAfter === undefined && (readRows || readStateFailed)) {
    const mark = readMarkOf(readRow, readRow?.unread_count ?? 0);
    setNewAfter(mark);
    setUnreadCount(mark ? (readRow?.unread_count ?? null) : null);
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
  const [latestRequest, setLatestRequest] = useState(0);
  // To the newest message, out of a context too: nothing to go back to.
  const toLatest = useCallback(() => {
    setContextTarget(null);
    setBack({ scope: searchScope, places: [] });
    setLatestRequest((value) => value + 1);
  }, [searchScope]);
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
  const listed = useCallback(
    (id: string) => items.some((message) => message.id === id),
    [items],
  );
  const goTo = useCallback(
    (id: string) => {
      setSearchText("");
      if (listed(id)) {
        setContextTarget(null);
        setFocusRequest((previous) => ({ id, n: (previous?.n ?? 0) + 1 }));
      } else openContext(id);
    },
    [listed, openContext, setSearchText],
  );
  // The list at this row, this far from the top: back from a jump, or
  // handed over by a context view that reached the newest message.
  const showInList = useCallback(
    (anchor: Anchor) => {
      setSearchText("");
      setContextTarget(null);
      setRestoreRequest((previous) => ({
        ...anchor,
        n: (previous?.n ?? 0) + 1,
      }));
    },
    [setSearchText],
  );
  // A jump the reader can go back from: a reply's original, a link. Where
  // the reader is now goes on the stack first.
  const jumpTo = useCallback(
    (id: string) => {
      const inContext = showingContext && !searching;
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
      goTo(id);
    },
    [
      atLatest,
      contextTarget,
      goTo,
      places,
      searchScope,
      searching,
      showingContext,
    ],
  );
  const goBack = () => {
    const popped = popPlace(places);
    if (!popped) return;
    setBack({ scope: searchScope, places: popped.rest });
    const shown = restoreOf(popped.place, listed);
    if (shown.show === "latest") {
      setSearchText("");
      setContextTarget(null);
      setLatestRequest((value) => value + 1);
    } else if (shown.show === "list") showInList(shown);
    else {
      setSearchText("");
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
  const overlay = searching || showingContext;
  const pills =
    !searching &&
    (places.length > 0 || showingContext || (!atLatest && items.length > 0));
  // Umschalt+Bild↑ to the first unread message, as "Springen" does; with
  // nothing unread it does nothing. Umschalt+Bild↓ and Strg/⌘+Ende to the
  // newest, as its pill does (GEL-213).
  const jumpByKey = useEffectEvent((jump: "firstUnread" | "latest") => {
    if (jump === "latest") toLatest();
    else if (unreadCount !== null && !overlay)
      setUnreadJump((value) => value + 1);
  });
  useEffect(() => {
    if (searching) return;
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
  }, [searching]);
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
  const opensAt = unreadAnchor(
    items,
    newAfter ?? null,
    Boolean(query.hasNextPage),
  );
  const firstUnread = opensAt.kind === "row" ? items[opensAt.index] : undefined;

  // Close the picture with its message when that is deleted. A result of
  // the search may not be in the loaded list: only "was there, now gone".
  if (lightbox) {
    const listed = items.some((message) =>
      (message.attachments ?? []).some(
        (attachment) => attachment.id === lightbox.image.id,
      ),
    );
    if (listed && !lightbox.listed) setLightbox({ ...lightbox, listed });
    else if (!listed && lightbox.listed) setLightbox(null);
  }

  const latest = readBoundary(items);
  const read = useMarkRead(
    channelId,
    latest?.id,
    atLatest && !searching,
    !query.isFetching && (!query.error || query.isFetchNextPageError),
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
  const reading = query.isFetching;
  const onLoadOlder = useCallback(() => {
    if (hasNextPage && !reading && !query.isFetchNextPageError)
      void fetchNextPage();
  }, [hasNextPage, reading, fetchNextPage, query.isFetchNextPageError]);
  const muteNow = useMuteClock();
  const muted = isMuted(readRow, muteNow);
  const mentions = useMemo(
    () => ({
      members,
      mentionable: mentionable ?? members,
      roles,
      channels,
      me: user?.id,
      keywords: mention === "#" && canMentionEveryone,
    }),
    [
      members,
      mentionable,
      roles,
      channels,
      user?.id,
      mention,
      canMentionEveryone,
    ],
  );

  return (
    <MentionContext.Provider value={mentions}>
      <div className="lr-message-pane flex min-h-0 flex-1 flex-col">
        <header className="lr-channel-header">
          {title}
          <FieldShell
            as="label"
            className="lr-header-search"
            data-active={searchText ? "" : undefined}
            title={t("pane.searchHint")}
          >
            <SearchIcon size={16} />
            <Input
              bare
              ref={searchField}
              type="search"
              value={searchText}
              maxLength={200}
              onChange={(event) => setSearchText(event.target.value)}
              onFocus={leaveSearchEmpty}
              onBlur={leaveSearchEmpty}
              onKeyDown={(event) => {
                if (event.key !== "Escape" || event.nativeEvent.isComposing)
                  return;
                // Not also "mark as read" (#245).
                event.preventDefault();
                if (searchText) setSearchText("");
                else event.currentTarget.blur();
              }}
              placeholder={t("pane.searchPlaceholder")}
              aria-label={t(
                !searchesWide
                  ? "pane.searchLabel"
                  : wideSearch.scope.in === "dms"
                    ? "pane.searchLabelDms"
                    : "pane.searchLabelServer",
              )}
              aria-keyshortcuts="Control+F Meta+F Control+Shift+F Meta+Shift+F"
            />
            {searchText ? null : (
              <kbd aria-hidden="true">
                {keyNames(mac).mod} F{/* i18n-ok: a key name */}
              </kbd>
            )}
          </FieldShell>
          {notify ? <NotificationBell target={notify} muted={muted} /> : null}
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
        <OpenImage.Provider value={openImage}>
          <ConversationPath.Provider value={path}>
            <JumpTo.Provider value={jumpTo}>
              <AttemptActionsContext.Provider value={attemptActions}>
                <div
                  ref={panesRef}
                  className="relative flex min-h-0 flex-1 flex-col"
                >
                  {unreadCount !== null && openedAtUnread && !overlay ? (
                    <section
                      className="lr-unread-bar"
                      aria-label={t("unread.messages")}
                    >
                      <p>
                        <strong>
                          {t("pane.newMessages", {
                            count: unreadCount,
                            // The server counts up to 100.
                            n: unreadCount > 99 ? "99+" : String(unreadCount),
                          })}
                        </strong>
                        {firstUnread
                          ? ` ${t("pane.unreadSince", { when: formatWhen(firstUnread.created_at) })}`
                          : null}
                      </p>
                      <Button
                        size="sm"
                        variant="secondary"
                        onClick={() => setUnreadJump((value) => value + 1)}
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
                      items={items}
                      onAtLatest={setAtLatest}
                      latestRequest={latestRequest}
                      pillSpace={pills}
                      meId={user?.id}
                      newAfter={newAfter}
                      unreadJump={unreadJump}
                      onOpened={setOpenedAtUnread}
                      attempts={attemptsById}
                      fold={!peer}
                      historyStart={
                        <HistoryStart
                          mention={mention}
                          voice={voice}
                          channelName={channelName}
                          peer={peer}
                        >
                          {start?.(items.length === 0)}
                        </HistoryStart>
                      }
                      canModerate={canModerate}
                      readOnly={preview !== undefined}
                      canSend={canSend}
                      canReact={canReact}
                      hasOlder={Boolean(hasNextPage)}
                      loadingOlder={isFetchingNextPage}
                      reading={reading}
                      onLoadOlder={onLoadOlder}
                      ready={!query.isPending}
                      loadError={
                        query.error
                          ? query.isFetchNextPageError
                            ? "paging"
                            : "history"
                          : null
                      }
                      onRetry={() => {
                        if (query.isFetchNextPageError) void fetchNextPage();
                        else void query.refetch();
                      }}
                    />
                  </div>
                  {searching ? (
                    <div className="lr-search-pane absolute inset-0 flex min-h-0 flex-col">
                      <MessageSearch
                        key={searchScope}
                        channelId={channelId}
                        q={searchQuery}
                        wide={wideSearch}
                        searchesWide={searchesWide}
                        onScope={(wide) => {
                          setAskedWide(null);
                          rememberSearchesWide(wide);
                        }}
                        fold={!peer}
                        onClose={closeSearch}
                        listed={listed}
                        onJoin={showInList}
                        renderMessage={(message) => (
                          <MessageRow
                            message={message}
                            continued={false}
                            canSend={canSend}
                            canReact={canReact}
                            mine={message.author.id === user?.id}
                            canDelete={
                              message.author.id === user?.id || canModerate
                            }
                            canModerate={canModerate}
                            readOnly={preview !== undefined}
                            onEdit={saveEdit(contextEdit, message.id)}
                            onDelete={async (skipConfirm) => {
                              if (
                                skipConfirm ||
                                (await confirmDelete(message, user?.id))
                              )
                                contextRemove.mutate(message.id);
                            }}
                          />
                        )}
                      />
                    </div>
                  ) : null}
                  {showingContext && !searching ? (
                    <div className="lr-search-overlay lr-pill-space absolute inset-0 flex min-h-0 flex-col">
                      <MessageContextView
                        key={contextTarget.n}
                        channelId={channelId}
                        messageId={contextTarget.id}
                        target={contextTarget.target}
                        at={contextTarget.at}
                        placeRef={contextPlace}
                        listed={listed}
                        onJoin={showInList}
                        renderMessage={(message) => (
                          <MessageRow
                            message={message}
                            continued={false}
                            canSend={canSend}
                            canReact={canReact}
                            mine={message.author.id === user?.id}
                            canDelete={
                              message.author.id === user?.id || canModerate
                            }
                            canModerate={canModerate}
                            readOnly={preview !== undefined}
                            onEdit={saveEdit(contextEdit, message.id)}
                            onDelete={async (skipConfirm) => {
                              if (
                                skipConfirm ||
                                (await confirmDelete(message, user?.id))
                              )
                                contextRemove.mutate(message.id);
                            }}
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
                        >
                          <BackIcon size={15} />
                          {t("pane.toPrevious")}
                        </button>
                      ) : null}
                      {showingContext || (!atLatest && items.length > 0) ? (
                        <button
                          type="button"
                          onClick={toLatest}
                          className={`lr-jump-pill lr-jump-latest${arrived > 0 && !showingContext ? " has-news" : ""}`}
                        >
                          <ArrowDownIcon size={15} />
                          {arrived === 0 || showingContext
                            ? t("pane.toLatest")
                            : t("pane.newMessages", {
                                count: arrived,
                                n: String(arrived),
                              })}
                        </button>
                      ) : null}
                    </div>
                  ) : null}
                </div>
              </AttemptActionsContext.Provider>
            </JumpTo.Provider>
          </ConversationPath.Provider>
        </OpenImage.Provider>
        {lightbox?.scope === searchScope ? (
          <ImageLightbox
            key={lightbox.image.id}
            image={lightbox.image}
            gallery={lightbox.gallery}
            from={lightbox.from}
            onClose={() => setLightbox(null)}
            onJump={jumpTo}
            fallbackFocus={focusList}
          />
        ) : null}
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
            readOnlyNote={readOnlyNote}
            preview={preview?.writes ?? false}
            canSendFiles={canSendFiles}
            canPoll={canPoll}
            mention={voice ? "" : mention}
            voice={voice}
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
  canReact,
  hasOlder,
  loadingOlder,
  reading,
  onLoadOlder,
  ready,
  loadError,
  onRetry,
  onAtLatest,
  latestRequest,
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
  canReact: boolean;
  hasOlder: boolean;
  loadingOlder: boolean;
  /** A read of the history is in flight, an older page or not. */
  reading: boolean;
  onLoadOlder: () => void;
  ready: boolean;
  loadError: "history" | "paging" | null;
  onRetry: () => void;
  onAtLatest: (value: boolean) => void;
  latestRequest: number;
  /** The jump pills show: room under the last row, so they cover none. */
  pillSpace?: boolean;
  /** Scroll to this loaded row and highlight it (a reply's original). */
  focusRequest: { id: string; n: number } | null;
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

  const { scrollRef, contentRef, virtualizer, highlighted, handlers } =
    useMessageScroll({
      active,
      items,
      newAfter,
      hasOlder,
      loadingOlder,
      reading,
      onLoadOlder,
      ready,
      loadError,
      onAtLatest,
      latestRequest,
      focusRequest,
      restoreRequest,
      placeRef,
      unreadJump,
      onOpened,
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
                  : 44),
          0,
        );
        const breaks =
          (index === 0 && !hasOlder ? 120 : 0) +
          (dayBreak(items[index - 1], message) ? 40 : 0) +
          (index === newIndex ? 28 : 0) +
          extra +
          (message.reply && !message.system ? 22 : 0);
        const head = isContinued(items[index - 1], message) ? 16 : 60;
        if (message.system) return breaks + 30;
        if (message.poll)
          return breaks + head + 70 + message.poll.answers.length * 45;
        const gif = asGif(message.gif);
        if (gif)
          return (
            breaks + gifBox(gif).height + (message.content ? 28 : 0) + head
          );
        // One picture's box is at most 400 px, several pictures a mosaic
        // of known shape (imageBox.ts), plus header and gaps.
        if (image) {
          const box = picturesHeight(pictures);
          return breaks + box + head;
        }
        return breaks + (isContinued(items[index - 1], message) ? 28 : 72);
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
      {...handlers}
      {...keys}
      style={{ overflowAnchor: "none", overscrollBehavior: "contain" }}
      className={[
        "relative flex min-h-0 flex-1 flex-col overflow-y-auto",
        pillSpace ? "lr-pill-space" : "",
      ].join(" ")}
    >
      {loadError ? (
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
                <ListRow
                  message={message}
                  continued={continued}
                  arrival={arrived.get(message.id)}
                  meId={meId}
                  canSend={canSend}
                  canReact={canReact}
                  canModerate={canModerate}
                  readOnly={readOnly}
                  attempt={attempts.get(message.id)}
                  day={day}
                  edit={edit.mutateAsync}
                  remove={remove.mutate}
                />
              )}
            </div>
          );
        })}
      </div>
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

/** A row of the list. Memoised: the list renders on every step of a scroll
 * and every measured height, the rows in it mostly unchanged. */
const ListRow = memo(function ListRow(props: {
  message: Message;
  continued: boolean;
  arrival: Arrival | undefined;
  meId: string | undefined;
  canSend: boolean;
  canReact: boolean;
  canModerate: boolean;
  readOnly: boolean;
  attempt: SendAttempt | undefined;
  /** Only to render the row's times again when the date changes. */
  day: string;
  edit: (input: { id: string; content: string }) => Promise<unknown>;
  remove: (id: string) => void;
}) {
  const { message, meId, canModerate, edit, remove } = props;
  const mine = message.author.id === meId;
  return (
    <MessageRow
      message={message}
      continued={props.continued}
      arrival={props.arrival}
      mine={mine}
      canSend={props.canSend}
      canReact={props.canReact}
      canDelete={mine || canModerate}
      canModerate={canModerate}
      readOnly={props.readOnly}
      attempt={props.attempt}
      onEdit={saveEdit({ mutateAsync: edit }, message.id)}
      onDelete={async (skipConfirm) => {
        if (skipConfirm || (await confirmDelete(message, meId)))
          remove(message.id);
      }}
    />
  );
});

function confirmDelete(message: Message, meId: string | undefined) {
  const own = message.author.id === meId;
  return confirmAction({
    title: own
      ? translate(chat, "delete.titleOwn")
      : translate(chat, "delete.titleOther", {
          name: personName(message.author),
        }),
    message: translate(chat, "delete.message"),
    confirmLabel: translate(common, "delete"),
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
  mention: "#" | "@";
  voice: boolean;
  channelName: string;
  peer?: { name: string; avatar_url: string | null; deleted?: boolean };
  /** A server channel's own lines, under the start line. */
  children?: ReactNode;
}) {
  const t = useT(chat);
  if (mention === "@")
    return (
      <div className="lr-history-start">
        {peer ? (
          <Avatar name={peer.name} url={peer.avatar_url} size="lg" decorative />
        ) : null}
        <h2>{peer ? personName(peer) : channelName}</h2>
        <p>{t("list.startOfDm")}</p>
      </div>
    );
  return (
    <div className="lr-history-start">
      <h2>
        {voice ? <SpeakerIcon size={20} /> : <HashIcon size={20} />}
        {channelName}
      </h2>
      <p>{t(voice ? "list.startOfVoiceChat" : "list.startOfChannel")}</p>
      {children}
    </div>
  );
}
