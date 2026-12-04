import { UnreadBadge } from "../messages/UnreadBadge.tsx";
import { useBadge } from "../messages/useBadge.ts";
import { useServerMuted } from "../messages/notificationSettings.ts";
import { useQueryClient } from "@tanstack/react-query";
import { Link, useRouterState } from "@tanstack/react-router";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type Ref,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";

import { useUserId } from "../auth/scope.ts";
import { useDirectoryStatus } from "../discover/queries.ts";
import { lastDmStillListed } from "../dms/open.ts";
import { prefetchDms, useDms } from "../dms/queries.ts";
import { focusAfterLeave, railDms, type RailDm } from "../dms/railDms.ts";
import type { DirectMessage } from "../dms/types.ts";
import { useMuteClock } from "../messages/notificationSettings.ts";
import { useReadState, useReadingChannel } from "../messages/readState.ts";
import { lastDmId, useLastDm } from "../dms/lastDm.ts";
import {
  lastChannelsFor,
  railChannel,
  useLastChannel,
} from "../servers/lastChannel.ts";
import { prefetchServer, useServers } from "../servers/queries.ts";
import { useLeaveFromMenu } from "../servers/leave.ts";
import type { Server } from "../servers/types.ts";
import { useVoiceRoster } from "../voice/roster.ts";
import { ChatIcon, CompassIcon, PlusIcon } from "./Icons.tsx";
import { AddServerDialog } from "./ServerDialogs.tsx";
import { Avatar } from "./Avatar.tsx";
import { ServerIconFace } from "./ServerIcon.tsx";
import { tileInitials, tileTint } from "./initials.ts";
import { useNavigationDrawer } from "./navigationDrawer.ts";
import { InviteDialog } from "./InviteDialog.tsx";
import { NotificationRowMenu } from "./RowMenu.tsx";
import { serverEntries } from "./rowMenuEntries.ts";
import { LIST_ROW, ROW_ITEM, listStop, moveWithinList } from "./rowKeys.ts";
import { useRowMenu } from "./rowMenuTrigger.ts";
import { TIP_GRACE_MS, TIP_WARM_MS, tipDelay } from "./tooltipTiming.ts";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";

const TILE_PX = 60;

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
  return (
    <nav aria-label={t("rail.label")} className="server-rail">
      <HomeTile active={dmActive} except={onRail} linkRef={home} />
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
          onClick={() => setAdding(true)}
          title={t("rail.addServer")}
          aria-label={t("rail.addServer")}
          className="server-create-button"
        >
          <PlusIcon size={20} />
        </button>
        <DiscoverTile />
      </div>
      <AddServerDialog open={adding} onClose={() => setAdding(false)} />
    </nav>
  );
}

/** "Entdecken", under "Server hinzufügen": only while the instance runs a
 * directory. */
export function DiscoverTile() {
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
      title={t("rail.discover")}
      aria-label={t("rail.discover")}
      aria-current={active ? "page" : undefined}
      className={["server-discover-tile", active ? "is-active" : ""].join(" ")}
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
      >
        {dms.map(({ dm }, index) => (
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
            <UnreadDmTile dm={dm} />
          </div>
        ))}
      </div>
      <span className="server-rail-separator" aria-hidden="true" />
    </>
  );
}

function UnreadDmTile({ dm }: { dm: DirectMessage }) {
  const unreadId = useId();
  // Its menu: mark read, mute, notifications, as on the DM's row.
  const menu = useRowMenu();
  return (
    <>
      {/* A conversation is where the drawer leads, as a DM row: it closes
          (no `keepOpen`) and the conversation is pushed on top. */}
      <Link
        to="/d/$channelId"
        params={{ channelId: dm.id }}
        title={dm.peer.name}
        aria-label={dm.peer.name}
        aria-describedby={unreadId}
        className="server-tile server-dm-tile is-unread"
        {...menu.trigger}
      >
        <Avatar name={dm.peer.name} url={dm.peer.avatar_url} decorative />
        <UnreadBadge id={unreadId} channelId={dm.id} rail showDot={false} />
      </Link>
      {menu.open ? (
        <NotificationRowMenu
          target={{
            scope: "channel",
            id: dm.id,
            name: dm.peer.name,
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
  const client = useQueryClient();
  const userId = useUserId();
  const byUser = useLastDm((state) => state.byUser);
  const remembered = lastDmId(byUser, userId);
  const { data: dms } = useDms();
  const openId = lastDmStillListed(remembered, dms) ? remembered : null;
  const badge = useBadge({ dms: true, except });
  const drawer = useNavigationDrawer();
  // Its menu marks every conversation read.
  const menu = useRowMenu();
  return (
    <div className="server-home-tile">
      <Link
        ref={linkRef}
        to={openId ? "/d/$channelId" : "/d"}
        params={openId ? { channelId: openId } : undefined}
        state={drawer.keepOpen}
        replace={drawer.open}
        title={t("rail.dms")}
        aria-label={t("rail.dms")}
        aria-describedby={unreadId}
        aria-current={active ? "page" : undefined}
        onMouseEnter={() => {
          if (userId) prefetchDms(client, userId);
        }}
        onFocus={() => {
          if (userId) prefetchDms(client, userId);
        }}
        className={[
          "relative server-home-link",
          active ? "is-active" : "",
          badge.count > 0 || badge.dot ? "is-unread" : "",
        ].join(" ")}
        {...menu.trigger}
      >
        <ChatIcon size={27} />
        <UnreadBadge id={unreadId} dms except={except} rail showDot={false} />
      </Link>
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
        />
      ) : null}
    </div>
  );
}

type Tip = { name: string; summary: string | null; top: number; left: number };

function ServerList({
  servers,
  activeId,
}: {
  servers: Server[];
  activeId: string | undefined;
}) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const [focused, setFocused] = useState<string | null>(null);
  const [tip, setTip] = useState<Tip | null>(null);
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: servers.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => TILE_PX,
    getItemKey: (index) => servers[index]?.id ?? index,
    overscan: 6,
  });
  const items = virtualizer.getVirtualItems();
  // One Tab stop for the whole list; ↑ and ↓ move between the servers.
  const stop = listStop(
    items.flatMap((item) => servers[item.index]?.id ?? []),
    focused,
    activeId,
  );
  // The tooltip waits a moment on a first hover and then follows the
  // pointer from tile to tile without waiting again (tooltipTiming.ts).
  const tipTimer = useRef<number | undefined>(undefined);
  const tipWarmUntil = useRef(0);
  useEffect(() => () => window.clearTimeout(tipTimer.current), []);
  const showTip = (
    element: HTMLElement,
    name: string,
    summary: string | null,
    keyboard: boolean,
  ) => {
    window.clearTimeout(tipTimer.current);
    const box = element.getBoundingClientRect();
    const next = {
      name,
      summary,
      top: box.top + box.height / 2,
      left: box.right,
    };
    const delay = tipDelay({
      showing: tip !== null,
      warm: Date.now() < tipWarmUntil.current,
      keyboard,
    });
    if (delay === 0) setTip(next);
    else tipTimer.current = window.setTimeout(() => setTip(next), delay);
  };
  const hideTip = (at: "once" | "soon") => {
    window.clearTimeout(tipTimer.current);
    // Only one that was up warms the next: a pointer that merely crossed
    // the rail still waits on its next hover.
    const shown = tip !== null;
    const hide = () => {
      setTip(null);
      if (shown) tipWarmUntil.current = Date.now() + TIP_WARM_MS;
    };
    if (at === "once") hide();
    else tipTimer.current = window.setTimeout(hide, TIP_GRACE_MS);
  };
  return (
    <div
      ref={scrollRef}
      className="server-rail-scroll"
      onScroll={() => hideTip("once")}
    >
      <div
        role="list"
        style={{ height: virtualizer.getTotalSize() }}
        className="relative w-full"
        onKeyDown={(event) => {
          if (event.key === "Escape" && tip) {
            event.preventDefault();
            hideTip("once");
            return;
          }
          moveWithinList(event);
        }}
      >
        {items.map((row) => {
          const server = servers[row.index];
          if (!server) return null;
          return (
            <div
              key={row.key}
              data-index={row.index}
              role="listitem"
              aria-setsize={servers.length}
              aria-posinset={row.index + 1}
              className="server-rail-row"
              style={{ top: row.start, height: row.size }}
              onFocus={() => setFocused(server.id)}
              {...LIST_ROW}
            >
              <ServerTile
                server={server}
                active={server.id === activeId}
                tabStop={server.id === stop}
                onTip={showTip}
                onTipEnd={() => hideTip("soon")}
              />
            </div>
          );
        })}
      </div>
      {/* The name and what is new, beside the tile on hover and keyboard
          focus. Screen readers get both from the tile itself. */}
      {tip ? (
        <div
          className="server-tile-tip"
          aria-hidden="true"
          style={{ top: tip.top, left: tip.left }}
        >
          <strong>{tip.name}</strong>
          {tip.summary ? <span>{tip.summary}</span> : null}
        </div>
      ) : null}
    </div>
  );
}

function ServerTile({
  server,
  active,
  tabStop,
  onTip,
  onTipEnd,
}: {
  server: Server;
  active: boolean;
  tabStop: boolean;
  onTip: (
    element: HTMLElement,
    name: string,
    summary: string | null,
    keyboard: boolean,
  ) => void;
  onTipEnd: () => void;
}) {
  const t = useT(shell);
  const unreadId = useId();
  const client = useQueryClient();
  const userId = useUserId();
  const muted = useServerMuted(server.id);
  const badge = useBadge({ serverId: server.id });
  const byUser = useLastChannel((s) => s.byUser);
  const someoneInVoice = useVoiceRoster(
    (s) => Object.keys(s.byServer[server.id] ?? {}).length > 0,
  );
  const channelId = railChannel(
    lastChannelsFor(byUser, userId)[server.id],
    someoneInVoice,
  );
  const drawer = useNavigationDrawer();
  const [inviting, setInviting] = useState(false);
  // Mounted from the first opening on, so closing can play out and hand
  // focus back; a tile that never invited renders no dialog.
  const [invited, setInvited] = useState(false);
  const leave = useLeaveFromMenu();
  // On a phone the menu opens from the drawer: it goes first, so the dialog
  // is not stacked on top of it (as in ChannelSidebar).
  const fromDrawer = (open: () => void) => {
    if (drawer.open) void drawer.hide().then(open);
    else open();
  };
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
  // Its menu (mark read, mute, notifications) takes the tooltip's place;
  // the tooltip also ends when the finger leaves.
  const menu = useRowMenu(onTipEnd);
  const { onPointerLeave: endHold, ...trigger } = menu.trigger;
  const tile = (
    <Link
      to={channelId ? "/s/$serverId/c/$channelId" : "/s/$serverId"}
      params={
        channelId ? { serverId: server.id, channelId } : { serverId: server.id }
      }
      // Picked inside the phone drawer: the drawer stays open on this
      // server's channels.
      state={drawer.keepOpen}
      replace={drawer.open}
      aria-label={server.name}
      aria-describedby={unreadId}
      aria-current={active ? "page" : undefined}
      tabIndex={tabStop ? 0 : -1}
      onPointerEnter={(event) => {
        if (event.pointerType === "mouse")
          onTip(event.currentTarget, server.name, summary, false);
        if (userId) prefetchServer(client, userId, server.id);
      }}
      onPointerLeave={() => {
        onTipEnd();
        endHold?.();
      }}
      onFocus={(event) => {
        if (event.currentTarget.matches(":focus-visible"))
          onTip(event.currentTarget, server.name, summary, true);
        if (userId) prefetchServer(client, userId, server.id);
      }}
      onBlur={onTipEnd}
      className={[
        "server-tile",
        active ? "is-active" : "",
        muted ? "is-muted" : "",
        badge.count > 0 || badge.dot ? "is-unread" : "",
      ].join(" ")}
      style={{ "--server-tile": tileTint(server.id) } as CSSProperties}
      {...trigger}
      {...ROW_ITEM}
    >
      <ServerIconFace
        url={server.icon_url}
        fallback={tileInitials(server.name)}
      />
      <UnreadBadge id={unreadId} serverId={server.id} rail showDot={false} />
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
          extra={serverEntries(server, {
            invite: () =>
              fromDrawer(() => {
                setInvited(true);
                setInviting(true);
              }),
            leave: () => fromDrawer(() => void leave(server)),
          })}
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
