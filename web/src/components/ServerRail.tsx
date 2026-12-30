import { UnreadBadge } from "../messages/UnreadBadge.tsx";
import { useBadge, useMentionedServers } from "../messages/useBadge.ts";
import { useServerMuted } from "../messages/notificationSettings.ts";
import { useQueryClient } from "@tanstack/react-query";
import { Link, useRouterState } from "@tanstack/react-router";
import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type FocusEvent,
  type KeyboardEvent,
  type PointerEvent,
  type Ref,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";

import { useUserId } from "../auth/scope.ts";
import {
  useDirectoryStatus,
  useOpenJoinRequests,
} from "../discover/queries.ts";
import { lastDmStillListed } from "../dms/open.ts";
import { prefetchDms, useDms } from "../dms/queries.ts";
import { usePendingRequestCount } from "../friends/queries.ts";
import { focusAfterLeave, railDms, type RailDm } from "../dms/railDms.ts";
import { useConversationName } from "../dms/group.ts";
import type { Conversation } from "../dms/types.ts";
import { GroupAvatar } from "./GroupAvatar.tsx";
import { badgeSeen } from "../messages/badgeEntrance.ts";
import { useMuteClock } from "../messages/notificationSettings.ts";
import { useReadState, useReadingChannel } from "../messages/readState.ts";
import { lastDmId, useLastDm } from "../dms/lastDm.ts";
import {
  lastChannelsFor,
  railTarget,
  useLastChannel,
} from "../servers/lastChannel.ts";
import {
  prefetchServer,
  useServerNames,
  useServers,
} from "../servers/queries.ts";
import { useLeaveFromMenu } from "../servers/leave.ts";
import { usePreview } from "../servers/preview.ts";
import {
  closedFolders,
  toggleFolder,
  useClosedFolders,
} from "../servers/closedFolders.ts";
import {
  arranged,
  folderIn,
  folderLabel,
  folderOf,
  grouped,
  movedTo,
  railRows,
  relabelled,
  takenOut,
  ungrouped,
  type RailGroup,
  type RailLayout,
  type RailRow,
} from "../servers/railLayout.ts";
import type { Server } from "../servers/types.ts";
import { railCallLines, railCalls, railMarker } from "../voice/railCalls.ts";
import { liveSentence } from "../voice/roomSummary.ts";
import { useVoiceRoster } from "../voice/roster.ts";
import { useVoice } from "../voice/session.ts";
import { useListSizes } from "../interface/density.ts";
import { useReducedMotion } from "../interface/useReducedMotion.ts";
import {
  ArrowDownIcon,
  ChatIcon,
  CompassIcon,
  InboxIcon,
  LiveIcon,
  PlusIcon,
  SpeakerIcon,
  UserPlusIcon,
} from "./Icons.tsx";
import { AddServerDialog } from "./ServerDialogs.tsx";
import { Avatar } from "./Avatar.tsx";
import { ServerIconFace } from "./ServerIcon.tsx";
import { folderTint, tileInitials, tileTint } from "./initials.ts";
import { useNavigationDrawer } from "./navigationDrawer.ts";
import { toggleInbox } from "./inboxView.ts";
import { isMac, keyNames } from "./shellShortcuts.ts";
import { InviteDialog } from "./InviteDialog.tsx";
import { outOfView } from "./railEdges.ts";
import { NotificationRowMenu } from "./RowMenu.tsx";
import { useMarkEverythingRead } from "./confirmedActions.ts";
import { notifyError } from "./toasts.ts";
import { serverEntries, type FolderChoices } from "./rowMenuEntries.ts";
import { newFolder, useRailOrder, type TileOrder } from "./railOrder.ts";
import { FolderTile, FolderTip } from "./RailFolder.tsx";
import { RailFolderDialog, type RailFolderAsk } from "./RailFolderDialog.tsx";
import { LIST_ROW, ROW_ITEM, listStop, moveWithinList } from "./rowKeys.ts";
import { useRowMenu } from "./rowMenuTrigger.ts";
import { TIP_GRACE_MS, TIP_WARM_MS, tipDelay } from "./tooltipTiming.ts";
import { inModalDialog, tooltipEscape } from "./ui/tooltipState.ts";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { voice } from "../i18n/catalogs/voice.ts";

/** A server tile, in the middle of its row. */
const TILE_PX = 44;
/** `.server-rail-scroll`'s padding above the first row. */
const LIST_PAD_PX = 8;

/** A tooltip beside a rail tile: what it is about and where it hangs. */
type Tip<T> = { about: T; top: number; left: number };

/**
 * What the rail's tooltips share (GEL-508): one shows at a time, and one
 * that just went warms the next, from the DM button through the server
 * list to "Entdecken".
 */
class RailTips {
  /** Until when the next one shows at once. */
  private warmUntil = 0;
  /** Whose shows now, and how it ends at once. */
  private owner: string | null = null;
  private end: (() => void) | null = null;

  warm(): boolean {
    return Date.now() < this.warmUntil;
  }
  /** That one went: the next shows at once for a while. */
  went(): void {
    this.warmUntil = Date.now() + TIP_WARM_MS;
  }
  /** Whether another's shows now. It goes at once, and true. */
  endOther(me: string): boolean {
    if (this.owner === null || this.owner === me) return false;
    this.end?.();
    return true;
  }
  take(me: string, end: () => void): void {
    this.owner = me;
    this.end = end;
  }
  release(me: string): void {
    if (this.owner !== me) return;
    this.owner = null;
    this.end = null;
  }
}
const RailTipsContext = createContext<RailTips | null>(null);

/**
 * Esc while a rail tooltip shows, for the pointer or the focus: putting it
 * away is all the press does, as with any tooltip shown for the focus,
 * except in the phone's navigation drawer, which Esc closes (GEL-524).
 */
function railTipEscape(event: KeyboardEvent<HTMLElement>): boolean {
  return tooltipEscape(event, true, inModalDialog(event.currentTarget));
}

/**
 * The tooltip of a list of rail tiles. It waits a moment on a first hover
 * and then follows the pointer from tile to tile without waiting again
 * (tooltipTiming.ts); keyboard focus shows it at once. Another list's on
 * the rail goes as this one comes, as if it moved.
 */
function useRailTip<T>(of?: RailTips) {
  const [tip, setTip] = useState<Tip<T> | null>(null);
  const timer = useRef<number | undefined>(undefined);
  const me = useId();
  const [alone] = useState(() => new RailTips());
  const shared = useContext(RailTipsContext);
  const rail = of ?? shared ?? alone;
  useEffect(
    () => () => {
      window.clearTimeout(timer.current);
      rail.release(me);
    },
    [rail, me],
  );
  const hide = (at: "once" | "soon") => {
    window.clearTimeout(timer.current);
    // Only one that was up warms the next: a pointer that merely crossed
    // the rail still waits on its next hover.
    const shown = tip !== null;
    const end = () => {
      setTip(null);
      rail.release(me);
      if (shown) rail.went();
    };
    if (at === "once") end();
    else timer.current = window.setTimeout(end, TIP_GRACE_MS);
  };
  const show = (element: HTMLElement, about: T, keyboard: boolean) => {
    window.clearTimeout(timer.current);
    // Another list's, up or in its grace time, makes way at once.
    const other = rail.endOther(me);
    const box = element.getBoundingClientRect();
    const next = { about, top: box.top + box.height / 2, left: box.right };
    const open = () => {
      rail.take(me, () => {
        window.clearTimeout(timer.current);
        setTip(null);
        rail.release(me);
      });
      setTip(next);
    };
    const delay = tipDelay({
      showing: tip !== null || other,
      warm: rail.warm(),
      keyboard,
    });
    if (delay === 0) open();
    else timer.current = window.setTimeout(open, delay);
  };
  return { tip, show, hide };
}

/**
 * The rail's tooltip for a control that has only a name, the DM button,
 * "Server hinzufügen" and "Entdecken" (GEL-508): as on the tiles, not the
 * browser's `title`. `bind(name)` goes on the control, `node` beside it;
 * `of` for the rail itself, which holds what its tooltips share. `keys`:
 * the control's shortcut, muted under its name.
 */
function useNameTip(of?: RailTips, keys?: string) {
  const { tip, show, hide } = useRailTip<string>(of);
  const bind = (name: string) => ({
    onPointerEnter: (event: PointerEvent<HTMLElement>) => {
      if (event.pointerType === "mouse") show(event.currentTarget, name, false);
    },
    onPointerLeave: () => hide("soon"),
    onFocus: (event: FocusEvent<HTMLElement>) => {
      if (event.currentTarget.matches(":focus-visible"))
        show(event.currentTarget, name, true);
    },
    onBlur: () => hide("soon"),
    onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
      if (tip && railTipEscape(event)) hide("once");
    },
  });
  const node = tip ? (
    <div
      className="server-tile-tip ui-float"
      aria-hidden="true"
      style={{ top: tip.top, left: tip.left }}
    >
      <strong>{tip.about}</strong>
      {keys ? <span>{keys}</span> : null}
    </div>
  ) : null;
  return { bind, node, hide };
}

export function ServerRail({
  activeId,
  dmActive,
}: {
  activeId: string | undefined;
  dmActive: boolean;
}) {
  const t = useT(shell);
  const { data: servers, isPending } = useServers();
  const [adding, setAdding] = useState(false);
  const unreadDms = useRailDms();
  const onRail = useMemo(
    () => new Set(unreadDms.map(({ dm }) => dm.id)),
    [unreadDms],
  );
  const home = useRef<HTMLAnchorElement>(null);
  // What the rail's tooltips share: one at a time, from the DM button on.
  const [tips] = useState(() => new RailTips());
  // "Server hinzufügen" and "Entdecken" share one: the pointer moves from
  // one to the other without waiting again.
  const footerTip = useNameTip(tips);
  return (
    <RailTipsContext value={tips}>
      <nav aria-label={t("rail.label")} className="server-rail">
        <HomeTile active={dmActive} except={onRail} linkRef={home} />
        <InboxTile />
        <UnreadDms dms={unreadDms} home={home} />
        {isPending ? (
          <RailPlaceholder />
        ) : (
          <ServerList servers={servers ?? []} activeId={activeId} />
        )}
        <div className="server-rail-footer">
          <span className="server-rail-separator" aria-hidden="true" />
          <button
            type="button"
            onClick={() => {
              footerTip.hide("once");
              setAdding(true);
            }}
            aria-label={t("rail.addServer")}
            className="server-create-button"
            {...footerTip.bind(t("rail.addServer"))}
          >
            <PlusIcon size={20} />
          </button>
          <DiscoverTile tip={footerTip.bind} />
          {footerTip.node}
        </div>
        <AddServerDialog open={adding} onClose={() => setAdding(false)} />
      </nav>
    </RailTipsContext>
  );
}

/** The inbox (GEL-221), under the direct messages: Strg/⌘+I opens it too,
 * and its tooltip says so. */
function InboxTile() {
  const t = useT(shell);
  const mac = isMac();
  const tip = useNameTip(undefined, mac ? "⌘I" : `${keyNames(false).mod}+I`);
  return (
    <div className="server-inbox-tile">
      <button
        type="button"
        className="server-inbox-button"
        aria-label={t("inbox.title")}
        aria-haspopup="dialog"
        aria-keyshortcuts={mac ? "Meta+I" : "Control+I"}
        onClick={() => {
          tip.hide("once");
          toggleInbox();
        }}
        {...tip.bind(t("inbox.title"))}
      >
        <InboxIcon size={22} />
      </button>
      {tip.node}
    </div>
  );
}

/** "Entdecken", under "Server hinzufügen": only while the instance runs a
 * directory. */
export function DiscoverTile({
  tip,
}: {
  /** The rail's tooltip, shared with "Server hinzufügen". */
  tip?: ReturnType<typeof useNameTip>["bind"];
}) {
  const t = useT(shell);
  const { data: status } = useDirectoryStatus();
  const active = useRouterState({
    select: (state) => state.location.pathname === "/discover",
  });
  const drawer = useNavigationDrawer();
  if (!status?.enabled) return null;
  return (
    <Link
      to="/discover"
      state={drawer.keepOpen}
      replace={drawer.open}
      aria-label={t("rail.discover")}
      aria-current={active ? "page" : undefined}
      className={["server-discover-tile", active ? "is-active" : ""].join(" ")}
      {...tip?.(t("rail.discover"))}
    >
      <CompassIcon size={22} />
    </Link>
  );
}

/** Three quiet tiles until the server list arrives. */
function RailPlaceholder() {
  return (
    <div className="server-rail-scroll" aria-hidden="true">
      {[0, 1, 2].map((index) => (
        <div key={index} className="server-rail-placeholder">
          <span className="server-tile server-tile-placeholder" />
        </div>
      ))}
    </div>
  );
}

/** Conversations with unread messages, as the rail shows them (railDms.ts).
 * The same list while nothing it depends on changes, so the DM button's
 * `except` set is not rebuilt on every render. */
function useRailDms(): RailDm[] {
  const { data: dms } = useDms();
  const { data: rows } = useReadState();
  const reading = useReadingChannel();
  const now = useMuteClock();
  return useMemo(
    () => railDms(dms, rows, reading, now),
    [dms, rows, reading, now],
  );
}

/** Unread direct messages above the servers (GEL-65): one avatar per
 * conversation, newest on top, with its count; a line under them. Read,
 * a conversation leaves the rail; when it held the focus (or its menu
 * did), the focus goes to the avatar now in its place, else to the DM
 * button, instead of falling to the page. */
export function UnreadDms({
  dms,
  home,
}: {
  dms: RailDm[];
  home?: RefObject<HTMLElement | null>;
}) {
  const t = useT(shell);
  const list = useRef<HTMLDivElement>(null);
  const focused = useRef<{ id: string; index: number } | null>(null);
  // The person's name beside the avatar, as a server's beside its tile.
  const { tip, show, hide } = useRailTip<string>();
  useEffect(() => {
    const was = focused.current;
    if (!was || dms.some(({ dm }) => dm.id === was.id)) return;
    focused.current = null;
    const active = document.activeElement;
    if (active && active !== document.body) return;
    const tiles = [
      ...(list.current?.querySelectorAll<HTMLElement>(".server-dm-tile") ?? []),
    ];
    const next = focusAfterLeave(was.index, tiles.length);
    (next === null ? home?.current : tiles[next])?.focus({
      preventScroll: true,
    });
  }, [dms, home]);
  if (dms.length === 0) return null;
  return (
    <>
      <div
        ref={list}
        role="list"
        aria-label={t("rail.unreadDms")}
        className="server-rail-dms"
        onScroll={() => hide("once")}
        onKeyDown={(event) => {
          if (tip && railTipEscape(event)) hide("once");
        }}
      >
        {dms.map(({ dm, count }, index) => (
          <div
            key={dm.id}
            role="listitem"
            className="server-rail-dm"
            // The tile and its menu (a portal, but inside in React).
            onFocus={() => {
              focused.current = { id: dm.id, index };
            }}
            onBlur={(event) => {
              const to = event.relatedTarget as HTMLElement | null;
              if (
                (event.target as HTMLElement).isConnected &&
                !event.currentTarget.contains(to) &&
                !to?.closest("[data-menu-level]")
              )
                focused.current = null;
            }}
          >
            <UnreadDmTile
              dm={dm}
              count={count}
              onTip={show}
              onTipEnd={() => hide("soon")}
            />
          </div>
        ))}
        {tip ? (
          <div
            className="server-tile-tip ui-float"
            aria-hidden="true"
            style={{ top: tip.top, left: tip.left }}
          >
            <strong>{tip.about}</strong>
          </div>
        ) : null}
      </div>
      <span className="server-rail-separator" aria-hidden="true" />
    </>
  );
}

function UnreadDmTile({
  dm,
  count,
  onTip,
  onTipEnd,
}: {
  dm: Conversation;
  count: number;
  onTip: (element: HTMLElement, name: string, keyboard: boolean) => void;
  onTipEnd: () => void;
}) {
  const t = useT(shell);
  // Its menu (mark read, mute, notifications, as on the DM's row) takes
  // the tooltip's place; the tooltip also ends when the finger leaves.
  const menu = useRowMenu(onTipEnd);
  const { onPointerLeave: endHold, ...trigger } = menu.trigger;
  const name = useConversationName()(dm);
  const viewer = useUserId();
  return (
    <>
      {/* A conversation is where the drawer leads, as a DM row: it closes
          (no `keepOpen`) and the conversation is pushed on top. */}
      <Link
        to="/d/$channelId"
        params={{ channelId: dm.id }}
        // Who and how many in one name (GEL-173): an avatar says neither
        // to a screen reader.
        aria-label={
          count > 99
            ? t("rail.dmOver99Label", { name })
            : t("rail.dmLabel", { name, count })
        }
        onPointerEnter={(event) => {
          if (event.pointerType === "mouse")
            onTip(event.currentTarget, name, false);
        }}
        onPointerLeave={() => {
          onTipEnd();
          endHold?.();
        }}
        onFocus={(event) => {
          if (event.currentTarget.matches(":focus-visible"))
            onTip(event.currentTarget, name, true);
        }}
        onBlur={onTipEnd}
        className="server-tile server-dm-tile is-unread"
        {...trigger}
      >
        {dm.kind === "dm" ? (
          <Avatar
            id={dm.peer.id}
            name={dm.peer.name}
            url={dm.peer.avatar_url}
            decorative
          />
        ) : (
          <GroupAvatar group={dm} viewer={viewer} />
        )}
        {/* The link's name says the count; the badge only shows it. */}
        <span aria-hidden="true">
          <UnreadBadge channelId={dm.id} rail showDot={false} />
        </span>
      </Link>
      {menu.open ? (
        <NotificationRowMenu
          target={{
            scope: "channel",
            id: dm.id,
            name,
            dm: true,
          }}
          anchor={menu.anchor}
          onClose={menu.close}
        />
      ) : null}
    </>
  );
}

function HomeTile({
  active,
  except,
  linkRef,
}: {
  active: boolean;
  /** Takes the focus when the last unread DM it held leaves the rail. */
  linkRef?: Ref<HTMLAnchorElement>;
  /** The conversations the rail shows as avatars: their counts are there. */
  except: ReadonlySet<string>;
}) {
  const t = useT(shell);
  const unreadId = useId();
  const requestsId = useId();
  const client = useQueryClient();
  const userId = useUserId();
  const byUser = useLastDm((state) => state.byUser);
  const remembered = lastDmId(byUser, userId);
  const { data: dms } = useDms();
  const openId = lastDmStillListed(remembered, dms) ? remembered : null;
  const badge = useBadge({ dms: true, except });
  // Requests that wait count on the button too (GEL-242).
  const requests = usePendingRequestCount();
  const drawer = useNavigationDrawer();
  // Its name in the rail's tooltip, as the tiles' (GEL-508).
  const tip = useNameTip();
  const tipEvents = tip.bind(t("rail.dms"));
  // Its menu marks every direct message read, or everything (GEL-225); it
  // takes the tooltip's place.
  const menu = useRowMenu(() => tip.hide("once"));
  const everything = useMarkEverythingRead();
  const {
    onPointerLeave: endHold,
    onKeyDown: menuKey,
    ...trigger
  } = menu.trigger;
  return (
    <div className="server-home-tile">
      <Link
        ref={linkRef}
        to={openId ? "/d/$channelId" : "/d"}
        params={openId ? { channelId: openId } : undefined}
        state={drawer.keepOpen}
        replace={drawer.open}
        aria-label={t("rail.dms")}
        aria-describedby={`${unreadId} ${requestsId}`}
        aria-current={active ? "page" : undefined}
        onMouseEnter={() => {
          if (userId) prefetchDms(client, userId);
        }}
        onPointerEnter={tipEvents.onPointerEnter}
        onPointerLeave={() => {
          tipEvents.onPointerLeave();
          endHold?.();
        }}
        onFocus={(event) => {
          tipEvents.onFocus(event);
          if (userId) prefetchDms(client, userId);
        }}
        onBlur={tipEvents.onBlur}
        onKeyDown={(event) => {
          tipEvents.onKeyDown(event);
          menuKey(event);
        }}
        className={[
          "relative server-home-link",
          active ? "is-active" : "",
          badge.count > 0 || badge.dot || requests > 0 ? "is-unread" : "",
        ].join(" ")}
        {...trigger}
      >
        <ChatIcon size={27} />
        <UnreadBadge
          id={unreadId}
          dms
          except={except}
          rail
          showDot={false}
          plus={requests}
        />
        {requests > 0 ? (
          <span id={requestsId} className="sr-only">
            {t("rail.requests", { count: requests })}
          </span>
        ) : null}
      </Link>
      {tip.node}
      {menu.open ? (
        <NotificationRowMenu
          target={{
            scope: "channel",
            id: "dms",
            name: t("rail.dms"),
            allDms: true,
          }}
          anchor={menu.anchor}
          onClose={menu.close}
          extra={[
            {
              kind: "item",
              label: t("rowMenu.markEverythingRead"),
              icon: "check-check",
              disabled: !everything.unread,
              onSelect: () =>
                void everything
                  .markRead()
                  .catch((error) =>
                    notifyError(error, t("rowMenu.notMarkedRead")),
                  ),
            },
          ]}
        />
      ) : null}
    </div>
  );
}

export function ServerList({
  servers,
  activeId,
}: {
  servers: Server[];
  activeId: string | undefined;
}) {
  const t = useT(shell);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const [focused, setFocused] = useState<string | null>(null);
  const userId = useUserId();
  const closed = useClosedFolders((state) => closedFolders(state, userId));
  const rows = useMemo(() => railRows(servers, closed), [servers, closed]);
  const groups = rows.flatMap((row) => ("group" in row ? [row.group] : []));
  // The open server's row, or that of the closed folder it is in.
  const activeRow =
    groups.find(
      ({ open, servers: inside }) =>
        !open && inside.some((server) => server.id === activeId),
    )?.folder.id ?? activeId;
  const [ask, setAsk] = useState<RailFolderAsk | null>(null);
  const drawer = useNavigationDrawer();
  const askNext = (next: RailFolderAsk) => {
    // As ServerTile's `fromDrawer`.
    if (drawer.open) void drawer.hide().then(() => setAsk(next));
    else setAsk(next);
  };
  // The tooltip is about a row: its content follows what happens there.
  const { tip, show, hide } = useRailTip<string>();
  // The visible part of the list, for the "Neue Erwähnung" pills.
  const [view, setView] = useState({ top: 0, height: 0 });
  const measure = useCallback(
    (element: HTMLElement) =>
      setView((was) =>
        was.top === element.scrollTop && was.height === element.clientHeight
          ? was
          : { top: element.scrollTop, height: element.clientHeight },
      ),
    [],
  );
  const observe = useCallback(
    (element: HTMLDivElement | null) => {
      scrollRef.current = element;
      if (!element) return undefined;
      const observer = new ResizeObserver(() => measure(element));
      observer.observe(element);
      return () => observer.disconnect();
    },
    [measure],
  );
  const rowsRef = useRef<HTMLDivElement | null>(null);
  const { railGap } = useListSizes();
  const rowPx = TILE_PX + railGap;
  const order = useRailOrder(servers, rows, rowPx, (id, layout) => {
    // The tooltip hangs where the tile was.
    hide("once");
    const index = railRows(arranged(servers, layout), closed).findIndex(
      (row) => row.id === (rowIn(layout, id) ?? id),
    );
    virtualizer.scrollToIndex(index);
  });
  /** The closed folder that hides the server `id` in `layout`. */
  const rowIn = (layout: RailLayout, id: string) => {
    const folder = folderOf(layout, id)?.id;
    return folder && closed.includes(folder) ? folder : null;
  };
  const { draggedIndex, dropGap, placed } = order;
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => rowPx,
    getItemKey: (index) => rows[index]?.id ?? index,
    overscan: 6,
    // A dragged tile stays in the page however far the list scrolls: the
    // browser reports the drag's end on it.
    rangeExtractor: (range) => {
      const shown = defaultRangeExtractor(range);
      return draggedIndex < 0 || shown.includes(draggedIndex)
        ? shown
        : [...shown, draggedIndex].sort((a, b) => a - b);
    },
  });
  // Cached row positions still use the previous pitch.
  useLayoutEffect(() => virtualizer.measure(), [rowPx, virtualizer]);
  const items = virtualizer.getVirtualItems();
  // One Tab stop for the whole list; ↑ and ↓ move between the tiles.
  const stop = listStop(
    items.flatMap((item) => rows[item.index]?.id ?? []),
    focused,
    activeRow,
  );
  const mentioned = useMentionedServers();
  const liveServers = useLiveServers(servers);
  const reducedMotion = useReducedMotion();
  /** The mentions a tile counts: a closed folder's are its servers'. */
  const mentionsOn = (row: RailRow | undefined): number => {
    if (!row) return 0;
    if ("server" in row) return mentioned.get(row.id) ?? 0;
    return row.group.open
      ? 0
      : row.group.servers.reduce(
          (sum, server) => sum + (mentioned.get(server.id) ?? 0),
          0,
        );
  };
  const listView = {
    count: rows.length,
    rowPx,
    tilePx: TILE_PX,
    padPx: LIST_PAD_PX,
    top: view.top,
    height: view.height,
  };
  const mentions = outOfView({
    ...listView,
    flagged: (index) => mentionsOn(rows[index]) > 0,
  });
  const lives = outOfView({
    ...listView,
    flagged: (index) => liveServers.has(rows[index]?.id ?? ""),
  });
  // The row to focus once the list has its tile: activated from a band,
  // whose button goes once that row is in view, and its focus with it, or
  // in place of a tile that went into or out of a folder. And whether a
  // band's scroll is under way.
  const focusNext = useRef<string | null>(null);
  const revealing = useRef(false);
  const focusRevealed = () => {
    if (focusNext.current === null) return;
    const index = rows.findIndex((row) => row.id === focusNext.current);
    if (index < 0) return;
    const tile = scrollRef.current?.querySelector<HTMLElement>(
      `[data-index="${index}"] [data-row-item]`,
    );
    if (!tile) return;
    focusNext.current = null;
    // The list scrolls there itself.
    tile.focus({ preventScroll: true });
  };
  useEffect(focusRevealed);
  const reveal = (index: number, button: HTMLElement) => {
    if (document.activeElement === button)
      focusNext.current = rows[index]?.id ?? null;
    revealing.current = true;
    virtualizer.scrollToIndex(index, {
      align: "center",
      behavior: reducedMotion ? "auto" : "smooth",
    });
    focusRevealed();
  };
  // The band over the list takes its room from the list's top: the list
  // scrolls by as much, so its tiles stay where they were. Not while a
  // band's button scrolls the list: that scroll is under way.
  const aboveRef = useRef<HTMLDivElement | null>(null);
  const aboveHeight = useRef(0);
  const aboveShown = mentions.above.length > 0 || lives.above.length > 0;
  const aboveKey = `${lives.above.length > 0}|${mentions.above.length > 0}`;
  useLayoutEffect(() => {
    const height = aboveRef.current?.offsetHeight ?? 0;
    const change = height - aboveHeight.current;
    aboveHeight.current = height;
    const list = scrollRef.current;
    if (change === 0 || !list) return;
    if (revealing.current) {
      revealing.current = false;
      return;
    }
    list.scrollTop += change;
  }, [aboveKey]);
  const band = (edge: "above" | "below") => {
    const live = lives[edge][0];
    const mention = mentions[edge][0];
    if (live === undefined && mention === undefined) return null;
    const count = mentions[edge].reduce(
      (sum, index) => sum + mentionsOn(rows[index]),
      0,
    );
    const up = edge === "above";
    return (
      <div
        ref={up ? aboveRef : undefined}
        className={`server-rail-edge is-${edge}`}
      >
        {/* A Live first, as everywhere the call comes first. */}
        {live !== undefined ? (
          <EdgeButton
            kind="live"
            up={up}
            label={t(up ? "rail.liveAbove" : "rail.liveBelow")}
            onClick={(button) => reveal(live, button)}
          />
        ) : null}
        {mention !== undefined ? (
          <EdgeButton
            kind="mention"
            up={up}
            label={
              count > 99
                ? t(
                    up
                      ? "rail.mentionsAboveOver99"
                      : "rail.mentionsBelowOver99",
                  )
                : t(up ? "rail.mentionsAbove" : "rail.mentionsBelow", {
                    count,
                  })
            }
            onClick={(button) => reveal(mention, button)}
          />
        ) : null}
      </div>
    );
  };
  const tipRow = tip ? rows.find((row) => row.id === tip.about) : undefined;
  /** Puts the server into a folder; behind a closed one, the folder takes
   * the focus. */
  const addTo = (id: string, folder: string) => {
    order.move(id, (layout) => {
      const next = movedTo(layout, id, { folder, before: null });
      focusNext.current = rowIn(next, id);
      return next;
    });
  };
  const choicesOf = (server: Server, inside: string | null): FolderChoices => ({
    others: groups
      .filter(({ folder }) => folder.id !== inside)
      .map(({ folder, servers: held }) => ({
        id: folder.id,
        label: folderLabel(folder, held),
      })),
    add: (folder) => addTo(server.id, folder),
    create: () => askNext({ create: server }),
    remove:
      inside === null
        ? null
        : () => order.move(server.id, (layout) => takenOut(layout, server.id)),
  });
  const ungroup = ({ folder }: RailGroup) =>
    order.change((layout) => {
      focusNext.current = folderIn(layout, folder.id)?.servers[0] ?? null;
      return ungrouped(layout, folder.id);
    });
  return (
    <div className="server-rail-list">
      {/* A mention or a Live on a server that scrolled out of view
          (GEL-173): a band at that edge, on no tile. */}
      {aboveShown ? band("above") : null}
      <div
        ref={observe}
        className="server-rail-scroll"
        onScroll={(event) => {
          hide("once");
          measure(event.currentTarget);
        }}
        onScrollEnd={() => {
          revealing.current = false;
        }}
        {...order.list(() => rowsRef.current)}
      >
        <div
          ref={rowsRef}
          role="list"
          style={{
            height:
              virtualizer.getTotalSize() + (order.dropRoom ? rowPx / 2 : 0),
          }}
          className="relative w-full"
          onKeyDown={(event) => {
            if (tip && railTipEscape(event)) {
              hide("once");
              return;
            }
            moveWithinList(event);
          }}
        >
          {rows.map((row, index) =>
            "group" in row && row.group.open ? (
              <div
                key={row.id}
                className="server-folder-panel"
                style={{
                  ...folderTint(row.group.folder),
                  top: index * rowPx,
                  height: (row.group.servers.length + 1) * rowPx - railGap / 2,
                }}
                aria-hidden="true"
              />
            ) : null,
          )}
          {items.map((item) => {
            const row = rows[item.index];
            if (!row) return null;
            const tile = {
              tabStop: row.id === stop,
              onTip: (element: HTMLElement, keyboard: boolean) =>
                show(element, row.id, keyboard),
              onTipEnd: () => hide("soon"),
            };
            const moving = order.tile(item.index);
            return (
              <div
                key={item.key}
                data-index={item.index}
                role="listitem"
                aria-setsize={rows.length}
                aria-posinset={item.index + 1}
                className="server-rail-row"
                style={{ top: item.start, height: item.size }}
                onFocus={() => setFocused(row.id)}
                {...LIST_ROW}
              >
                {"server" in row ? (
                  <ServerTile
                    {...tile}
                    server={row.server}
                    active={row.id === activeId}
                    folder={
                      groups.find(({ folder }) => folder.id === row.folder) ??
                      null
                    }
                    order={moving}
                    folders={
                      servers.length > 1
                        ? choicesOf(row.server, row.folder)
                        : null
                    }
                  />
                ) : moving ? (
                  <FolderTile
                    {...tile}
                    group={row.group}
                    activeId={activeId}
                    onToggle={() =>
                      toggleFolder(
                        userId,
                        row.id,
                        groups.map(({ folder }) => folder.id),
                      )
                    }
                    order={moving}
                    menuActions={{
                      rename: () => askNext({ rename: row.group.folder }),
                      setColor: (color) =>
                        void order.change((layout) =>
                          relabelled(layout, row.id, { color }),
                        ),
                      ungroup: () => void ungroup(row.group),
                    }}
                  />
                ) : null}
              </div>
            );
          })}
          {dropGap === null ? null : (
            <div
              className={`server-rail-drop${dropGap.inFolder ? " is-in-folder" : ""}`}
              style={{ top: dropGap.row * rowPx }}
              aria-hidden="true"
            />
          )}
        </div>
        {/* The name, who is talking, what is new and where the tile leads,
            beside it on hover and keyboard focus. Screen readers get the
            same from the tile itself. */}
        {tip && tipRow ? (
          "server" in tipRow ? (
            <ServerTip server={tipRow.server} top={tip.top} left={tip.left} />
          ) : (
            <FolderTip group={tipRow.group} top={tip.top} left={tip.left} />
          )
        ) : null}
      </div>
      {band("below")}
      {/* Where the tile moved last went (GEL-189). */}
      <div role="status" className="sr-only">
        {placed.moves > 0 ? (
          <span key={placed.moves}>{placed.text}</span>
        ) : null}
      </div>
      {createPortal(
        <RailFolderDialog
          ask={ask}
          servers={servers}
          onClose={() => setAsk(null)}
          onCreate={(name, ids) => {
            const [first] = ids;
            if (first)
              order.move(first, (layout) =>
                grouped(layout, newFolder(name), ids),
              );
          }}
          onRename={(folder, name) =>
            order.change((layout) => relabelled(layout, folder, { name }))
          }
        />,
        document.body,
      )}
    </div>
  );
}

/** The servers where someone seated in a voice channel is live, as their
 * tiles' markers say (`railMarker`). */
function useLiveServers(servers: readonly Server[]): ReadonlySet<string> {
  const byServer = useVoiceRoster((s) => s.byServer);
  const live = useVoiceRoster((s) => s.live);
  return useMemo(
    () =>
      new Set(
        servers
          .filter(
            (server) =>
              !server.blocked &&
              railMarker(railCalls(byServer[server.id], live[server.id])) ===
                "live",
          )
          .map((server) => server.id),
      ),
    [servers, byServer, live],
  );
}

/** One button in an edge band: an arrow to where the server lies, and "@"
 * in the count's colours or the on-air sign in the Live colour. Its name
 * says what and where. */
function EdgeButton({
  kind,
  up,
  label,
  onClick,
}: {
  kind: "mention" | "live";
  up: boolean;
  label: string;
  onClick: (button: HTMLElement) => void;
}) {
  return (
    <button
      type="button"
      className={`server-rail-jump is-${kind}`}
      aria-label={label}
      data-edge={up ? "above" : "below"}
      onClick={(event) => onClick(event.currentTarget)}
    >
      <span className="server-rail-jump-face" aria-hidden="true">
        <ArrowDownIcon size={12} className={up ? "is-up" : undefined} />
        {kind === "live" ? <LiveIcon size={13} /> : "@"}
      </span>
    </button>
  );
}

/**
 * What a server's tile tells beyond its name (GEL-173): the marker for a
 * call or a Live, the tooltip's lines and where a click leads. The tile
 * and its tooltip both read it, so they say the same.
 */
function useTileInfo(server: Server) {
  const t = useT(shell);
  const tVoice = useT(voice);
  const userId = useUserId();
  const muted = useServerMuted(server.id);
  const badge = useBadge({ serverId: server.id });
  const joinRequests = useOpenJoinRequests(server);
  const byUser = useLastChannel((s) => s.byUser);
  const seats = useVoiceRoster((s) => s.byServer[server.id]);
  const live = useVoiceRoster((s) => s.live[server.id]);
  // The voice channel this device sits in, as the channel list marks it.
  const own = useVoice((s) => s.serverId === server.id && s.channelId !== null);
  // A blocked server sends nothing more: a call the roster still holds is
  // stale, and its detail answers `server_blocked`.
  const calls = useMemo(
    () => (server.blocked ? [] : railCalls(seats, live)),
    [server.blocked, seats, live],
  );
  // The names of channels and people: read for a server with a call, else
  // only if something else loaded them (a hover prefetches the server).
  const detail = useServerNames(server.id, calls.length > 0);
  const target = railTarget(
    lastChannelsFor(byUser, userId)[server.id],
    calls.length > 0,
    detail?.channels,
  );
  const { lines, more } = railCallLines(calls, detail, userId);
  const callLines = lines.map((line) => {
    const people =
      line.names.length === 0
        ? line.more > 0
          ? t("rail.callCount", { count: line.more })
          : null
        : line.more > 0
          ? t("rail.callPeopleMore", {
              names: line.names.join(", "),
              count: line.more,
            })
          : line.names.join(", ");
    if (!line.live)
      return {
        live: false,
        text: t("rail.call", { channel: line.channel, people: people ?? "" }),
      };
    // Who is live comes first: "Jonas ist live in Sofa, mit Mira +2".
    if (line.liveNames.length === 0)
      return {
        live: true,
        text: t("rail.callLive", {
          channel: line.channel,
          people: people ?? "",
        }),
      };
    const sentence = tVoice("hint.in", {
      what: liveSentence(line.liveNames, line.self),
      channel: line.channel,
    });
    return {
      live: true,
      text:
        people === null
          ? sentence
          : t("rail.callLiveWith", { live: sentence, people }),
    };
  });
  const moreCalls = more > 0 ? t("rail.moreCalls", { count: more }) : null;
  const summary =
    badge.count > 0
      ? badge.count > 99
        ? t("rail.mentionsOver99")
        : t("rail.mentions", { count: badge.count })
      : badge.dot
        ? t("rail.unread")
        : muted
          ? t("serverMenu.muted")
          : null;
  // Where a click leads: a sentence for a screen reader, a short line in
  // the tooltip, which shows it on every hover (GEL-508).
  const leads =
    target.kind === "overview"
      ? t("rail.opensOverview")
      : target.name === null
        ? t("rail.opensLast")
        : t(target.voice ? "rail.opensVoice" : "rail.opensChannel", {
            channel: target.name,
          });
  const to =
    target.kind === "overview"
      ? t("rail.toOverview")
      : target.name === null
        ? t("rail.toLast")
        : t(target.voice ? "rail.toVoice" : "rail.toChannel", {
            channel: target.name,
          });
  return {
    muted,
    badge,
    marker: server.blocked ? null : railMarker(calls, own),
    // The roster said who is in voice there: a marker that comes after
    // that is news.
    rosterLoaded: seats !== undefined,
    callLines,
    moreCalls,
    summary,
    joinRequests,
    joinRequestsText:
      joinRequests > 0 ? t("rail.joinRequests", { count: joinRequests }) : null,
    target,
    leads,
    to,
  };
}

/** Who is in voice, in the text colour: the speaker of a voice channel or
 * the Live badge before each line. In the tooltip and at the top of the
 * tile's menu. */
function CallLines({
  lines,
  more,
}: {
  lines: { live: boolean; text: string }[];
  more: string | null;
}) {
  const tVoice = useT(voice);
  return (
    <>
      {lines.map((line, index) => (
        <span key={index} className="server-tile-tip-call">
          {line.live ? (
            <span className="server-tile-tip-live">{tVoice("live.badge")}</span>
          ) : (
            <SpeakerIcon size={13} />
          )}
          <span>{line.text}</span>
        </span>
      ))}
      {more ? <span>{more}</span> : null}
    </>
  );
}

function ServerTip({
  server,
  top,
  left,
}: {
  server: Server;
  top: number;
  left: number;
}) {
  const info = useTileInfo(server);
  return (
    <div
      className="server-tile-tip ui-float"
      aria-hidden="true"
      style={{ top, left }}
    >
      <strong>{server.name}</strong>
      <CallLines lines={info.callLines} more={info.moreCalls} />
      {info.summary ? <span>{info.summary}</span> : null}
      {info.joinRequestsText ? <span>{info.joinRequestsText}</span> : null}
      {/* Where a click leads: the quietest line. */}
      <span className="server-tile-tip-target">{info.to}</span>
    </div>
  );
}

function ServerTile({
  server,
  active,
  tabStop,
  onTip,
  onTipEnd,
  folder,
  order,
  folders,
}: {
  server: Server;
  active: boolean;
  /** The open folder it stands in. */
  folder: RailGroup | null;
  /** What it does with the rail's folders, `null` with no other server. */
  folders: FolderChoices | null;
  tabStop: boolean;
  onTip: (element: HTMLElement, keyboard: boolean) => void;
  onTipEnd: () => void;
  /** How the tile is moved, `null` where the server keeps no order. */
  order: TileOrder | null;
}) {
  const t = useT(shell);
  const unreadId = useId();
  const aboutId = useId();
  const client = useQueryClient();
  const userId = useUserId();
  const {
    muted,
    badge,
    marker,
    rosterLoaded,
    callLines,
    moreCalls,
    joinRequests,
    joinRequestsText,
    target,
    leads,
  } = useTileInfo(server);
  // A marker that appears while the rail is on screen scales in once, as
  // a count does (GEL-508).
  const shown = marker !== null;
  const [seen, setSeen] = useState(() => badgeSeen(null, rosterLoaded, shown));
  if (seen.loaded !== rosterLoaded || seen.shown !== shown)
    setSeen(badgeSeen(seen, rosterLoaded, shown));
  const drawer = useNavigationDrawer();
  const [inviting, setInviting] = useState(false);
  // Mounted from the first opening on, so closing can play out and hand
  // focus back; a tile that never invited renders no dialog.
  const [invited, setInvited] = useState(false);
  const leave = useLeaveFromMenu();
  // A role preview of the server (GEL-110) changes nothing: no invite and
  // no leaving, as in the channel list's menu.
  const previewed = usePreview(server.id) !== null;
  const fromDrawer = drawer.closeFirst;
  // Its menu (mark read, mute, notifications) takes the tooltip's place;
  // the tooltip also ends when the finger leaves.
  const menu = useRowMenu(onTipEnd);
  const { onPointerLeave: endHold, ...trigger } = menu.trigger;
  // What the marker and the tooltip show, for a screen reader. The call
  // lines say who is in voice and who is live: the marker's own label only
  // stands in while they are not known yet (GEL-508). That the own device
  // is there only the label says.
  const label =
    marker === "own"
      ? t("rail.ownLabel")
      : marker === "live"
        ? t("rail.liveLabel")
        : marker === "voice"
          ? t("rail.voiceLabel")
          : null;
  const about = [
    marker === "own" || callLines.length === 0 ? label : null,
    ...callLines.map((line) => line.text),
    moreCalls,
    joinRequestsText,
    folder &&
      t("railFolder.inside", {
        folder: folderLabel(folder.folder, folder.servers),
      }),
    leads,
  ]
    .filter((part) => part !== null)
    .join(". ");
  const tile = (
    <Link
      to={
        target.kind === "channel" ? "/s/$serverId/c/$channelId" : "/s/$serverId"
      }
      params={
        target.kind === "channel"
          ? { serverId: server.id, channelId: target.id }
          : { serverId: server.id }
      }
      // Picked inside the phone drawer: the drawer stays open on this
      // server's channels.
      state={drawer.keepOpen}
      replace={drawer.open}
      aria-label={server.name}
      aria-describedby={`${unreadId} ${aboutId}`}
      aria-current={active ? "page" : undefined}
      tabIndex={tabStop ? 0 : -1}
      onPointerEnter={(event) => {
        if (event.pointerType === "mouse") onTip(event.currentTarget, false);
        if (userId) prefetchServer(client, userId, server.id);
      }}
      onPointerLeave={() => {
        onTipEnd();
        endHold?.();
      }}
      onFocus={(event) => {
        if (event.currentTarget.matches(":focus-visible"))
          onTip(event.currentTarget, true);
        if (userId) prefetchServer(client, userId, server.id);
      }}
      onBlur={onTipEnd}
      className={[
        "server-tile",
        active ? "is-active" : "",
        muted ? "is-muted" : "",
        badge.count > 0 || badge.dot ? "is-unread" : "",
        order?.dragged ? "is-dragged" : "",
        order?.target ? "is-target" : "",
      ].join(" ")}
      style={{ "--server-tile": tileTint(server.id) } as CSSProperties}
      {...trigger}
      onKeyDown={(event) => {
        if (!order?.onKey(event)) trigger.onKeyDown(event);
      }}
      onPointerDown={(event) => {
        order?.onPointerDown(event);
        trigger.onPointerDown?.(event);
      }}
      draggable={order !== null}
      onDragStart={(event) => {
        onTipEnd();
        order?.onDragStart(event);
      }}
      onDragEnd={order?.onDragEnd}
      {...ROW_ITEM}
    >
      <ServerIconFace
        url={server.icon_url}
        fallback={tileInitials(server.name)}
      />
      {/* Someone is in a voice channel there, or live (GEL-173). */}
      {marker ? (
        <span
          className={`server-tile-call is-${marker}${seen.fresh ? " is-fresh" : ""}`}
          data-call={marker}
          aria-hidden="true"
        >
          {marker === "live" ? (
            <LiveIcon size={13} />
          ) : (
            <SpeakerIcon size={13} />
          )}
        </span>
      ) : null}
      {/* The tall pill says where you are; something unread in the open
          server's other channels gets the short one beside it (GEL-213). */}
      {active && (badge.count > 0 || badge.dot) ? (
        <span className="server-tile-news" aria-hidden="true" />
      ) : null}
      <UnreadBadge id={unreadId} serverId={server.id} rail showDot={false} />
      {/* Requests to join wait for an answer (GEL-146): not a message, so
          neither in the count's colour nor in its corner. */}
      {joinRequests > 0 ? (
        <span className="server-tile-requests" aria-hidden="true">
          <UserPlusIcon size={11} />
          {joinRequests > 9 ? "9+" : joinRequests}
        </span>
      ) : null}
      <span id={aboutId} className="sr-only">
        {about}
      </span>
    </Link>
  );
  return (
    <>
      {tile}
      {menu.open ? (
        <NotificationRowMenu
          target={{ scope: "server", id: server.id, name: server.name }}
          anchor={menu.anchor}
          onClose={menu.close}
          // A touch screen shows no tooltip (GEL-508): who is in voice
          // heads the held finger's menu, the marker's label while that is
          // not known yet. The tile's description says it to a screen
          // reader.
          intro={
            callLines.length > 0 ? (
              <CallLines lines={callLines} more={moreCalls} />
            ) : label ? (
              <span>{label}</span>
            ) : undefined
          }
          extra={
            previewed
              ? []
              : serverEntries(server, {
                  invite: () =>
                    fromDrawer(() => {
                      setInvited(true);
                      setInviting(true);
                    }),
                  leave: () => fromDrawer(() => void leave(server)),
                  rail: order && { moves: order.moves, folders },
                })
          }
        />
      ) : null}
      {invited
        ? createPortal(
            <InviteDialog
              server={server}
              open={inviting}
              onClose={() => setInviting(false)}
            />,
            document.body,
          )
        : null}
    </>
  );
}
