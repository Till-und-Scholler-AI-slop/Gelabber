import { UnreadBadge } from "../messages/UnreadBadge.tsx";
import { Badge as Pill } from "./ui/Badge.tsx";
import { useBadge } from "../messages/useBadge.ts";
import { useChannelMute } from "../messages/notificationSettings.ts";
import { Link, useNavigate } from "@tanstack/react-router";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useRef, useState, type RefObject } from "react";
import { createPortal } from "react-dom";

import { useUserId } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { lastMessageTime, rowPreview } from "../dms/preview.ts";
import { useCloseDm, usePinDm } from "../dms/queries.ts";
import { useConversationName } from "../dms/group.ts";
import { useLeaveGroup } from "../dms/groupQueries.ts";
import { dmEntries } from "../dms/rowMenu.ts";
import type { MenuEntry } from "./rowMenuEntries.ts";
import type { Conversation, DirectMessage } from "../dms/types.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { useHasDraft } from "../messages/drafts.ts";
import { formatTyping, presenceOf, usePresenceStore } from "../ws/live.ts";
import {
  MoreIcon,
  PencilIcon,
  PinIcon,
  PlusIcon,
  SearchIcon,
} from "./Icons.tsx";
import { NewMessageDialog } from "./NewMessageDialog.tsx";
import { PresenceAvatar } from "./PresenceAvatar.tsx";
import { GroupAvatar } from "./GroupAvatar.tsx";
import { TypingDots } from "./TypingDots.tsx";
import { UserPanel } from "./UserPanel.tsx";
import { useNavigationDrawer } from "./navigationDrawer.ts";
import {
  HOVER_ACTIONS,
  RowActionButton,
  TOUCH_ACTIONS,
} from "./RowActionButton.tsx";
import { rowBell } from "./notificationActions.ts";
import { useRowBell } from "./RowBell.tsx";
import { NotificationRowMenu } from "./RowMenu.tsx";
import { rowMenuKeys, useRowMenu } from "./rowMenuTrigger.ts";
import {
  LIST_ROW,
  ROW_ITEM,
  listStop,
  moveWithinList,
  useRovingRow,
} from "./rowKeys.ts";
import { formatFull } from "./messageTime.ts";
import { useMediaQuery } from "./useMediaQuery.ts";
import { useTypists } from "./useTypists.ts";
import { Button } from "./ui/Button.tsx";
import { IconButton } from "./ui/IconButton.tsx";
import { useT } from "../i18n/catalog.ts";
import { dms as dmsCatalog } from "../i18n/catalogs/dms.ts";
import { friends as friendsCatalog } from "../i18n/catalogs/friends.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { usePendingRequests } from "../friends/queries.ts";
import { OperatorConversationEntry } from "../operatorMessages/OperatorConversation.tsx";
import "../friends/friends.css";
import { nameStyle } from "../people/nameStyle.ts";
import { useShownPerson } from "../people/shownPerson.ts";
import { usePersonEntries } from "../people/usePersonEntries.ts";
import { StyledName } from "./StyledName.tsx";
import { openSwitcher } from "./switcherOpen.ts";
import { UserProfileDialog } from "./UserProfileDialog.tsx";

const ROW_PX = 48;

export function DmSidebar({
  dms,
  activeChannelId,
}: {
  dms: Conversation[];
  activeChannelId: string | undefined;
}) {
  const t = useT(dmsCatalog);
  const ts = useT(shell);
  const [writing, setWriting] = useState(false);
  const { closeFirst: fromDrawer } = useNavigationDrawer();
  const startNew = () => fromDrawer(() => setWriting(true));
  return (
    <aside
      aria-label={t("sidebar.label")}
      className="channel-sidebar dm-sidebar"
    >
      <header className="dm-sidebar-heading">
        {/* The way to the overview (`/d`), with Freunde, while the rail's
            tile opens the last conversation (GEL-265). */}
        <h2>
          <Link
            to="/d"
            className="dm-sidebar-heading-link"
            activeOptions={{ exact: true }}
            activeProps={{ "aria-current": "page" }}
          >
            {t("sidebar.title")}
          </Link>
        </h2>
        <IconButton
          label={ts("switcher.open")}
          icon={<SearchIcon size={18} />}
          size="sm"
          onClick={() => fromDrawer(openSwitcher)}
        />
        <IconButton
          label={t("newMessage")}
          icon={<PlusIcon size={18} />}
          size="sm"
          onClick={startNew}
        />
      </header>
      <FriendNav />
      <OperatorConversationEntry />
      {dms.length === 0 ? (
        <div className="sidebar-empty sidebar-empty-action">
          <p>{t("sidebar.empty")}</p>
          <Button size="sm" icon={<PlusIcon size={16} />} onClick={startNew}>
            {t("newMessage")}
          </Button>
        </div>
      ) : (
        <DmList dms={dms} activeChannelId={activeChannelId} />
      )}
      <UserPanel contextId={activeChannelId} />
      {typeof document === "undefined"
        ? null
        : createPortal(
            <NewMessageDialog
              open={writing}
              onClose={() => setWriting(false)}
            />,
            document.body,
          )}
    </aside>
  );
}

/** "Freunde" and "Anfragen" above the conversations (#563), with counts. */
export function FriendNav() {
  const t = useT(friendsCatalog);
  const { friends: pendingFriends, messages: pendingMessages } =
    usePendingRequests();
  return (
    <nav aria-label={t("nav.label")} className="dm-nav">
      <Link
        to="/d/friends"
        className="dm-row"
        activeProps={{ className: "dm-row is-active", "aria-current": "page" }}
      >
        <span className="dm-row-name">{t("nav.friends")}</span>
        {pendingFriends > 0 ? (
          <Pill tone="count" className="unread-count">
            {pendingFriends > 99 ? "99+" : pendingFriends}
          </Pill>
        ) : null}
      </Link>
      <Link
        to="/d/requests"
        className="dm-row"
        activeProps={{ className: "dm-row is-active", "aria-current": "page" }}
      >
        <span className="dm-row-name">{t("nav.requests")}</span>
        {pendingMessages > 0 ? (
          <Pill tone="count" className="unread-count">
            {pendingMessages > 99 ? "99+" : pendingMessages}
          </Pill>
        ) : null}
      </Link>
    </nav>
  );
}

function DmList({
  dms,
  activeChannelId,
}: {
  dms: Conversation[];
  activeChannelId: string | undefined;
}) {
  const t = useT(dmsCatalog);
  const scrollRef = useRef<HTMLDivElement>(null);
  const [focused, setFocused] = useState<string | null>(null);
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: dms.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_PX,
    getItemKey: (index) => dms[index]?.id ?? index,
    overscan: 10,
  });
  const items = virtualizer.getVirtualItems();
  // One Tab stop for the list; ↑ and ↓ move between the conversations.
  const stop = listStop(
    items.flatMap((item) => dms[item.index]?.id ?? []),
    focused,
    activeChannelId,
  );
  return (
    <div ref={scrollRef} className="sidebar-list-scroll">
      <div
        role="list"
        aria-label={t("list.label")}
        style={{ height: virtualizer.getTotalSize() }}
        className="relative"
        onKeyDown={moveWithinList}
      >
        {items.map((item) => {
          const dm = dms[item.index];
          if (!dm) return null;
          return (
            <div
              key={item.key}
              data-index={item.index}
              role="listitem"
              aria-setsize={dms.length}
              aria-posinset={item.index + 1}
              className="sidebar-virtual-row"
              style={{ top: item.start, height: item.size }}
              onFocus={() => setFocused(dm.id)}
              {...LIST_ROW}
            >
              <DmRow
                dm={dm}
                active={dm.id === activeChannelId}
                tabStop={dm.id === stop}
              />
            </div>
          );
        })}
      </div>
    </div>
  );
}

/** Small dots while the other person types (GEL-81), or members of a
 *  group. */
function DmRowTyping({ dm }: { dm: Conversation }) {
  const { ids, style } = useTypists(dm.id);
  const shown = useShownPerson();
  if (ids.length === 0) return null;
  const people = dm.kind === "dm" ? [dm.peer] : dm.members;
  const names = ids.flatMap((id) => {
    const person = people.find((one) => one.id === id);
    return person ? [shown(person).name] : [];
  });
  return (
    <span className="dm-row-typing">
      <TypingDots style={style} />
      <span className="sr-only">{formatTyping(names)}</span>
    </span>
  );
}

/** The peer with their presence, or a group's stacked members and count
 *  (GEL-311). */
function DmRowAvatar({ dm }: { dm: Conversation }) {
  const viewer = useUserId();
  return dm.kind === "dm" ? (
    <PeerAvatar dm={dm} />
  ) : (
    <GroupAvatar group={dm} viewer={viewer} />
  );
}

function PeerAvatar({ dm }: { dm: DirectMessage }) {
  const status = usePresenceStore((state) =>
    presenceOf(state.byServer, dm.id, dm.peer.id),
  );
  return (
    <PresenceAvatar
      id={dm.peer.id}
      name={dm.peer.name}
      url={dm.peer.avatar_url}
      status={status}
      decoration={dm.peer.avatar_decoration}
      accent={dm.peer.accent_color}
    />
  );
}

/** The row's text: the name with the time of the last message, and below
 *  it the start of that message or the peer's status (GEL-279). */
function DmRowText({ dm, name }: { dm: Conversation; name: string }) {
  const t = useT(dmsCatalog);
  const userId = useUserId();
  const viewerName = useSession((state) => state.user?.name) ?? "";
  const showMessages = useInterfacePreferences((state) => state.dmPreview);
  const preview = rowPreview(
    dm,
    { id: userId, name: viewerName },
    showMessages,
  );
  const at = dm.last_message?.created_at;
  return (
    <span className="dm-row-text">
      <span className="dm-row-heading">
        <span className="dm-row-name">
          {dm.kind === "dm" ? (
            <StyledName style={nameStyle(dm.peer)}>{name}</StyledName>
          ) : (
            name
          )}
        </span>
        {dm.pinned_at ? (
          <span className="dm-row-pin" title={t("row.pinned")}>
            <PinIcon size={12} />
            <span className="sr-only">{t("row.pinned")}</span>
          </span>
        ) : null}
        {at ? (
          <time className="dm-row-time" dateTime={at} title={formatFull(at)}>
            {lastMessageTime(at)}
          </time>
        ) : null}
      </span>
      {preview.kind === "none" ? null : (
        <span className="dm-row-preview">
          {preview.kind === "message" && preview.own
            ? t("preview.own", { text: preview.text })
            : preview.text}
        </span>
      )}
    </span>
  );
}

export function DmRow({
  dm,
  active,
  tabStop = true,
}: {
  dm: Conversation;
  active: boolean;
  /** In a list with one Tab stop: whether it is this row's. */
  tabStop?: boolean;
}) {
  const ts = useT(shell);
  const mute = useChannelMute(dm.id);
  // A conversation has no level of its own.
  const bell = useRowBell(rowBell(mute, null));
  const badge = useBadge({ channelId: dm.id });
  // The open conversation shows its draft in the composer already.
  const draft = useHasDraft(useUserId(), dm.id) && !active;
  // Its menu: mark read, mute, the notification dialog; pin, close.
  const menu = useRowMenu();
  const pin = usePinDm();
  const close = useCloseDm();
  const leave = useLeaveGroup();
  const navigate = useNavigate();
  const roving = useRovingRow(true, tabStop, true);
  const coarse = useMediaQuery("(pointer: coarse)");
  // The viewer's nickname for the peer, if any (GEL-313), or the group's
  // name (GEL-311).
  const name = useConversationName()(dm);
  const [profile, setProfile] = useState(false);
  const label = ts("channel.actionsLabel", { name });
  return (
    <div
      className={`group dm-row-item${menu.open ? " is-menu-open" : ""}`}
      {...roving.keys}
      {...rowMenuKeys(menu.show, roving.keys.onKeyDown)}
    >
      <Link
        to="/d/$channelId"
        params={{ channelId: dm.id }}
        aria-current={active ? "page" : undefined}
        aria-describedby={bell.describedBy}
        tabIndex={roving.tabIndex(0)}
        className={[
          "dm-row",
          active ? "is-active" : "",
          mute ? "is-muted" : "",
          badge.count > 0 || badge.dot ? "is-unread" : "",
        ].join(" ")}
        {...menu.hold}
        {...bell.focus}
        {...ROW_ITEM}
      >
        <DmRowAvatar dm={dm} />
        <DmRowText dm={dm} name={name} />
        <DmRowTyping dm={dm} />
        {draft ? (
          <span className="channel-row-draft" title={ts("channel.draft")}>
            <PencilIcon size={13} />
            <span className="sr-only">{ts("channel.draft")}</span>
          </span>
        ) : null}
        {bell.icon}
        <UnreadBadge channelId={dm.id} showDot={false} />
      </Link>
      <span className={coarse ? TOUCH_ACTIONS : HOVER_ACTIONS}>
        <RowActionButton
          label={label}
          onClick={(event) => menu.show(event.currentTarget)}
          small={!coarse}
          expanded={menu.open}
          tabIndex={roving.tabIndex(1)}
        >
          <MoreIcon size={coarse ? 18 : 14} />
        </RowActionButton>
      </span>
      {menu.open ? (
        <DmRowMenu
          dm={dm}
          name={name}
          anchor={menu.anchor}
          onClose={menu.close}
          own={dmEntries(dm, {
            pin: (on) => pin.mutate({ id: dm.id, pin: on }),
            close: () => {
              if (dm.kind !== "dm") return;
              void close(dm).then(() => {
                if (active) void navigate({ to: "/d" });
              });
            },
            leave: () => {
              if (dm.kind === "group") void leave(dm, active);
            },
          })}
          onProfile={() => setProfile(true)}
        />
      ) : null}
      {profile && dm.kind === "dm" && !dm.peer.deleted ? (
        <UserProfileDialog
          userId={dm.peer.id}
          known={dm.peer}
          open
          onClose={() => setProfile(false)}
        />
      ) : null}
    </div>
  );
}

/** A conversation's menu: its notifications, its own entries (GEL-282),
 * then the peer's person menu (GEL-313); a group has no person menu. */
function DmRowMenu(props: {
  dm: Conversation;
  name: string;
  anchor: RefObject<HTMLElement | null>;
  onClose: () => void;
  own: MenuEntry[];
  onProfile: () => void;
}) {
  const { dm } = props;
  return dm.kind === "dm" ? (
    <PeerRowMenu {...props} dm={dm} />
  ) : (
    <NotificationRowMenu
      target={{ scope: "channel", id: dm.id, name: props.name, dm: true }}
      anchor={props.anchor}
      onClose={props.onClose}
      extra={props.own}
    />
  );
}

function PeerRowMenu({
  dm,
  name,
  anchor,
  onClose,
  own,
  onProfile,
}: {
  dm: DirectMessage;
  name: string;
  anchor: RefObject<HTMLElement | null>;
  onClose: () => void;
  own: MenuEntry[];
  onProfile: () => void;
}) {
  const person = usePersonEntries(dm.peer, {
    surface: "dm-row",
    openProfile: onProfile,
  });
  return (
    <NotificationRowMenu
      target={{ scope: "channel", id: dm.id, name, dm: true }}
      anchor={anchor}
      onClose={onClose}
      extra={
        person.length > 0 ? [...own, { kind: "separator" }, ...person] : own
      }
    />
  );
}
