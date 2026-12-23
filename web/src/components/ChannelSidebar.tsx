import { UnreadBadge } from "../messages/UnreadBadge.tsx";
import { useBadge, useBadges } from "../messages/useBadge.ts";
import { unreadKind } from "../messages/notifyLevel.ts";
import { useListSizes, type ListSizes } from "../interface/density.ts";
import { useReducedMotion } from "../interface/useReducedMotion.ts";
import { unreadEdges, type EdgeHint } from "./unreadEdges.ts";
import { openNotificationSettings } from "./notificationTarget.ts";
import {
  useCategoriesSupported,
  useCategorySetting,
  useChannelMute,
  useOwnLevel,
  useServerMuted,
} from "../messages/notificationSettings.ts";
// Second column: the selected server's categories and channels as one flat,
// virtualised list. Highlight follows the URL param; rows with a `tmp:` id
// are optimistic and not yet clickable.

import { Link, useNavigate, useRouterState } from "@tanstack/react-router";
import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type MouseEvent,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";

import { useUserId } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { conversationPath } from "../messages/appLinks.ts";
import { useHasDraft } from "../messages/drafts.ts";
import { useOpenJoinRequests } from "../discover/queries.ts";
import { JOIN_REQUESTS_FRAGMENT } from "../messages/notify.ts";
import { useVoice } from "../voice/session.ts";
import { canJoinVoice, joinChannel } from "../voice/joinChannel.ts";
import { askForVoiceChat } from "./voiceChatState.ts";
import { useSpeaking } from "../voice/speaking.ts";
import { useLivePreview } from "../voice/useLivePreview.ts";
import { LivePreviewCard } from "../voice/LivePreview.tsx";
import { useWatchLive } from "../voice/useWatchLive.ts";
import {
  EMPTY_LIVE,
  EMPTY_LIVE_PEOPLE,
  EMPTY_OCCUPANCY,
  useVoiceRoster,
  type LiveMap,
  type VoiceCall,
} from "../voice/roster.ts";
import { useCallDuration } from "../voice/callDuration.ts";
import { CallStatusDialog } from "../voice/CallStatus.tsx";
import { sendCallStatus, statusRights } from "../voice/callStatus.ts";
import { liveSentence } from "../voice/roomSummary.ts";
import { occupancyOf, type Occupancy } from "../voice/userLimit.ts";
import { isAfkChannel } from "../voice/voicePolicy.ts";
import { can, mayPauseJoins, seesChannels } from "../servers/permissions.ts";
import { useHoldMenu } from "./useHoldMenu.ts";
import { rowMenuKeys, useRowMenu } from "./rowMenuTrigger.ts";
import { copyLink } from "./copyLink.ts";
import { rowBell } from "./notificationActions.ts";
import { useRowBell } from "./RowBell.tsx";
import { NotificationRowMenu, RowMenu } from "./RowMenu.tsx";
import { useShownPerson } from "../people/shownPerson.ts";
import { moveEntries, type MenuEntry, type Moves } from "./rowMenuEntries.ts";
import { useChannelMoves } from "./useChannelMoves.ts";
import {
  HOVER_ACTIONS,
  RowActionButton as IconButton,
  TOUCH_ACTIONS,
} from "./RowActionButton.tsx";
import { useMenuDetails } from "./menuDetails.ts";
import { useNavigationDrawer } from "./navigationDrawer.ts";
import {
  focusRowNear,
  LIST_ROW,
  listStop,
  moveWithinList,
  ROW_ITEM,
  useRovingRow,
} from "./rowKeys.ts";
import {
  collapsedIn,
  toggleCategory,
  useCollapsedCategories,
} from "../servers/collapsedCategories.ts";
import {
  changeListOptions,
  useListOptions,
  type ListOptions,
} from "../servers/listOptions.ts";
import { endShowInList, useNewInList } from "../servers/newChannel.ts";
import { usePreview } from "../servers/preview.ts";
import {
  isPendingId,
  useDeleteCategory,
  useDeleteChannel,
} from "../servers/queries.ts";
import type { Category, Channel, ServerDetail } from "../servers/types.ts";
import { Avatar } from "./Avatar.tsx";
import { AvatarFrame } from "./AvatarFrame.tsx";
import {
  ArrowDownIcon,
  ArrowRightIcon,
  BellIcon,
  BellOffIcon,
  CameraIcon,
  ChatIcon,
  CheckIcon,
  ChevronIcon,
  EyeIcon,
  FileIcon,
  FlagIcon,
  GearIcon,
  HeadsetOffIcon,
  LiveIcon,
  LockIcon,
  MicOffIcon,
  LinkIcon,
  MoreIcon,
  PauseIcon,
  PencilIcon,
  PhoneIcon,
  PlusIcon,
  SearchIcon,
  UserPlusIcon,
  UsersIcon,
} from "./Icons.tsx";
import { ListedNotice } from "./ListedNotice.tsx";
import { UserPanel } from "./UserPanel.tsx";
import { servers as serversCatalog } from "../i18n/catalogs/servers.ts";
import { Badge } from "./ui/Badge.tsx";
import { Button } from "./ui/Button.tsx";
import { useTip } from "./ui/Tooltip.tsx";
import { MemberProfileDialog } from "./MemberProfileDialog.tsx";
import { LocallyMutedIcon } from "./UserVolumeControl.tsx";
import { InviteDialog } from "./InviteDialog.tsx";
import { useLeaveFromMenu } from "../servers/leave.ts";
import { PauseJoinsDialog } from "../servers/JoinsPause.tsx";
import { RoleChoiceDialog } from "../servers/RoleChoice.tsx";
import { openRules } from "../servers/rulesState.ts";
import { selfAssignableRoles } from "../servers/roles.ts";
import { confirmAction } from "./confirm.ts";
import {
  CategoryDialog,
  ChannelDialog,
  type CategoryDialogState,
  type ChannelDialogState,
} from "./ServerDialogs.tsx";
import { ServerProfileDialog } from "./ServerProfileDialog.tsx";
import { NAVIGATION_DRAWER_MAX_WIDTH } from "./WorkspaceNavigation.tsx";
import { openSwitcher } from "./switcherOpen.ts";
import "./shell.css";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { reports } from "../i18n/catalogs/reports.ts";
import { useFlagCount } from "../reports/queries.ts";
import { openReport } from "../reports/reportTarget.ts";
import { roles as rolesCatalog } from "../i18n/catalogs/roles.ts";
import { voice as voiceCatalog } from "../i18n/catalogs/voice.ts";
import { trailingMarks } from "./channelRowMarks.ts";
import { useMediaQuery } from "./useMediaQuery.ts";
import { useShownChannel } from "./useShownChannel.ts";
import { VoiceCrowdRow } from "./VoiceCrowdRow.tsx";
import {
  silenced,
  usePersonalRows,
  useSidebarRows,
  type ParticipantRow,
  type SidebarRow,
} from "./voiceRows.ts";
import { memberPicture } from "../people/displayName.ts";
import { channelTag } from "../servers/overview.ts";
import { ChannelIcon } from "./ChannelIcon.tsx";
import { holdsPosts } from "../servers/holdsPosts.ts";

// Touch screens get finger-sized channel and category rows; index.css sizes
// their content to match under the same media query.
const TOUCH_ROWS = "(pointer: coarse)";

function sidebarRowHeight(
  row: SidebarRow | undefined,
  sizes: ListSizes,
  touch: boolean,
): number {
  const target = (px: number) => (touch ? Math.max(44, px) : px);
  if (row?.kind === "section") return sizes.row;
  if (row?.kind === "category") return target(sizes.row);
  if (row?.kind === "participant" || row?.kind === "crowd")
    return target(sizes.person);
  if (row?.kind === "empty") return sizes.person;
  if (row?.kind === "status") return 22;
  if (row?.kind === "divider") return 13;
  return target(sizes.row) + sizes.rowGap;
}

/**
 * The entries of the server menu: invite for those who may, notifications,
 * how the user wants the channel list (GEL-182), the user's own name in the
 * server (GEL-91, not from a preview), the roles members choose themselves
 * (GEL-163) and the rules (GEL-160), where there are any, creating channels
 * and categories for those who may, the settings (or the member list) with
 * the open flags for their moderators, the join requests that wait (GEL-146)
 * and pausing joins for moderators (GEL-157), and for everyone but the owner
 * reporting the server and, last and red, leaving.
 */
export function ServerMenuItems({
  server,
  muted,
  onInvite,
  onNotifications,
  onEditProfile,
  onChooseRoles,
  onShowRules,
  onCreateChannel,
  onCreateCategory,
  onPauseJoins,
  onReport,
  onLeave,
}: {
  server: ServerDetail;
  muted: boolean;
  onInvite: () => void;
  onNotifications: () => void;
  onEditProfile: () => void;
  onChooseRoles: () => void;
  onShowRules: () => void;
  onCreateChannel: () => void;
  onCreateCategory: () => void;
  onPauseJoins: () => void;
  onReport: () => void;
  onLeave: () => void;
}) {
  const t = useT(shell);
  const tr = useT(reports);
  const flags = useFlagCount(server);
  const joinRequests = useOpenJoinRequests(server);
  const manageServer = can(server, "manage_server");
  // A role preview shows the server as a member, but the user stays who
  // they are: the owner cannot leave, and nothing leaves from a preview
  // (GEL-110).
  const preview = usePreview(server.id) !== null;
  return (
    <>
      {can(server, "create_invites") ? (
        <button type="button" className="shell-menu-item" onClick={onInvite}>
          <LinkIcon size={16} />
          {t("serverMenu.invite")}
        </button>
      ) : null}
      <button
        type="button"
        className="shell-menu-item"
        onClick={onNotifications}
      >
        {muted ? <BellOffIcon size={16} /> : <BellIcon size={16} />}
        {t("rowMenu.notificationSettings")}
      </button>
      <ListOption
        serverId={server.id}
        option="hideMuted"
        label={t("serverMenu.hideMuted")}
      />
      <ListOption
        serverId={server.id}
        option="avatarsOnly"
        label={t("serverMenu.avatarsOnly")}
      />
      {preview ? null : (
        <button
          type="button"
          className="shell-menu-item"
          onClick={onEditProfile}
        >
          <PencilIcon size={16} />
          {t("serverMenu.editProfile")}
        </button>
      )}
      {server.role !== "owner" &&
      !preview &&
      selfAssignableRoles(server).length > 0 ? (
        <button
          type="button"
          className="shell-menu-item"
          onClick={onChooseRoles}
        >
          <CheckIcon size={16} />
          {t("serverMenu.chooseRoles")}
        </button>
      ) : null}
      {server.rules ? (
        <button type="button" className="shell-menu-item" onClick={onShowRules}>
          <FileIcon size={16} />
          {t("serverMenu.rules")}
        </button>
      ) : null}
      {can(server, "manage_channels") ? (
        <>
          <button
            type="button"
            className="shell-menu-item"
            onClick={onCreateChannel}
          >
            <PlusIcon size={16} />
            {t("serverMenu.createChannel")}
          </button>
          <button
            type="button"
            className="shell-menu-item"
            onClick={onCreateCategory}
          >
            <PlusIcon size={16} />
            {t("serverMenu.createCategory")}
          </button>
        </>
      ) : null}
      <Link
        to="/s/$serverId/settings"
        params={{ serverId: server.id }}
        className="shell-menu-item"
      >
        {manageServer ? <GearIcon size={16} /> : <UsersIcon size={16} />}
        {t(manageServer ? "serverMenu.settings" : "serverMenu.members")}
        {flags > 0 ? (
          <Badge tone="count" className="shell-menu-count">
            <span aria-hidden="true">{flags}</span>
            <span className="sr-only">
              {tr("flags.count", { count: flags })}
            </span>
          </Badge>
        ) : null}
      </Link>
      {joinRequests > 0 ? (
        <Link
          to="/s/$serverId/settings"
          params={{ serverId: server.id }}
          hash={JOIN_REQUESTS_FRAGMENT}
          className="shell-menu-item"
        >
          <UserPlusIcon size={16} />
          {t("serverMenu.joinRequests", { count: joinRequests })}
        </Link>
      ) : null}
      {mayPauseJoins(server) ? (
        <button
          type="button"
          className="shell-menu-item"
          onClick={onPauseJoins}
        >
          <PauseIcon size={16} />
          {t("serverMenu.pauseJoins")}
        </button>
      ) : null}
      {server.role !== "owner" && !preview ? (
        <>
          <button type="button" className="shell-menu-item" onClick={onReport}>
            <FlagIcon size={16} />
            {t("serverMenu.report")}
          </button>
          <button
            type="button"
            className="shell-menu-item is-danger"
            onClick={onLeave}
          >
            <ArrowRightIcon size={16} />
            {t("serverMenu.leave")}
          </button>
        </>
      ) : null}
    </>
  );
}

/** A check entry of the server menu: one of the user's own options for the
 * server's channel list. */
function ListOption({
  serverId,
  option,
  label,
}: {
  serverId: string;
  option: Exclude<keyof ListOptions, "pinned">;
  label: string;
}) {
  const userId = useUserId();
  const checked = useListOptions(userId, serverId)[option];
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={checked}
      className="shell-menu-item"
      onClick={() =>
        changeListOptions(userId, serverId, () => ({ [option]: !checked }))
      }
    >
      {checked ? (
        <CheckIcon size={16} />
      ) : (
        <span className="shell-menu-icon-space" aria-hidden="true" />
      )}
      {label}
    </button>
  );
}

export function ChannelSidebar({
  server,
  activeChannelId,
}: {
  server: ServerDetail;
  activeChannelId: string | undefined;
}) {
  const t = useT(shell);
  const pathname = useRouterState({
    select: (state) => state.location.pathname,
  });
  const manageChannels = can(server, "manage_channels");
  const voiceChannelId = useVoice((s) =>
    s.serverId === server.id ? s.channelId : null,
  );
  const live = useVoiceRoster((s) => s.live[server.id] ?? EMPTY_LIVE);
  const rows = useSidebarRows(server, activeChannelId);
  const [channelDialog, setChannelDialog] = useState<ChannelDialogState | null>(
    null,
  );
  const [categoryDialog, setCategoryDialog] =
    useState<CategoryDialogState | null>(null);
  const [inviting, setInviting] = useState(false);
  const [pausing, setPausing] = useState(false);
  const [editingProfile, setEditingProfile] = useState(false);
  const [choosingRoles, setChoosingRoles] = useState(false);
  const [profileId, setProfileId] = useState<string | null>(null);
  const [statusOf, setStatusOf] = useState<string | null>(null);
  const serverMenu = useMenuDetails();
  const serverMuted = useServerMuted(server.id);
  const { closeFirst: fromDrawer, show: openDrawer } = useNavigationDrawer();
  // A new voice channel is shown in the list: on a phone in its drawer. Not
  // on the next page.
  const phone = useMediaQuery(`(max-width: ${NAVIGATION_DRAWER_MAX_WIDTH}px)`);
  const showing = useNewInList((s) => s.wanted !== null);
  useEffect(() => {
    if (showing && phone) openDrawer();
  }, [showing, phone, openDrawer]);
  useEffect(() => endShowInList, [pathname]);
  const invite = () => fromDrawer(() => setInviting(true));
  const leave = useLeaveFromMenu();
  // A new channel goes where the user is: the category of the channel open.
  const viewedCategory =
    server.channels.find((channel) => channel.id === activeChannelId)
      ?.category_id ?? null;

  return (
    <aside aria-label={t("channels.label")} className="channel-sidebar">
      <header
        className="server-sidebar-heading"
        // Behind the name, under a dark layer (index.css).
        data-banner={server.banner_url ? "" : undefined}
        style={
          server.banner_url
            ? ({
                "--server-banner": `url("${server.banner_url}")`,
              } as CSSProperties)
            : undefined
        }
      >
        <details ref={serverMenu} className="server-sidebar-menu">
          <summary className="server-sidebar-menu-button" title={server.name}>
            <h2 className="server-sidebar-name">{server.name}</h2>
            {serverMuted ? (
              <span
                className="server-sidebar-muted"
                title={t("serverMenu.muted")}
              >
                <BellOffIcon size={15} />
                <span className="sr-only">{t("serverMenu.mutedNote")}</span>
              </span>
            ) : null}
            <ChevronIcon size={16} className="server-sidebar-chevron" />
          </summary>
          <nav
            aria-label={t("serverMenu.label", { name: server.name })}
            className="shell-menu"
          >
            <ListedNotice server={server} className="shell-row-menu-intro" />
            <ServerMenuItems
              server={server}
              muted={serverMuted}
              onInvite={invite}
              onNotifications={() =>
                fromDrawer(() =>
                  openNotificationSettings({
                    scope: "server",
                    id: server.id,
                    name: server.name,
                  }),
                )
              }
              onEditProfile={() => fromDrawer(() => setEditingProfile(true))}
              onChooseRoles={() => fromDrawer(() => setChoosingRoles(true))}
              onShowRules={() => fromDrawer(() => openRules(server.id))}
              onCreateChannel={() =>
                fromDrawer(() =>
                  setChannelDialog({
                    mode: "create",
                    categoryId: viewedCategory,
                  }),
                )
              }
              onCreateCategory={() =>
                fromDrawer(() => setCategoryDialog({ mode: "create" }))
              }
              onPauseJoins={() => fromDrawer(() => setPausing(true))}
              onReport={() =>
                fromDrawer(() =>
                  openReport({
                    kind: "server",
                    id: server.id,
                    name: server.name,
                  }),
                )
              }
              onLeave={() => fromDrawer(() => void leave(server))}
            />
          </nav>
        </details>
        <IconButton
          label={t("switcher.open")}
          onClick={() => fromDrawer(openSwitcher)}
        >
          <SearchIcon />
        </IconButton>
        {can(server, "create_invites") ? (
          <IconButton label={t("serverMenu.invite")} onClick={invite}>
            <LinkIcon />
          </IconButton>
        ) : null}
      </header>

      <Link
        to="/s/$serverId"
        params={{ serverId: server.id }}
        className={`sidebar-overview ${pathname === `/s/${server.id}` ? "is-active" : ""}`}
        aria-current={pathname === `/s/${server.id}` ? "page" : undefined}
        activeOptions={{ exact: true }}
      >
        <ChatIcon size={20} />
        {t("overview")}
      </Link>
      <ChannelList
        server={server}
        rows={rows}
        activeChannelId={activeChannelId}
        voiceChannelId={voiceChannelId}
        liveChannels={live}
        manageChannels={manageChannels}
        onEditChannel={(channel) =>
          fromDrawer(() => setChannelDialog({ mode: "edit", channel }))
        }
        onDuplicateChannel={(channel) =>
          fromDrawer(() => setChannelDialog({ mode: "duplicate", channel }))
        }
        onCreateChannel={(categoryId) =>
          fromDrawer(() => setChannelDialog({ mode: "create", categoryId }))
        }
        onEditCategory={(category) =>
          fromDrawer(() => setCategoryDialog({ mode: "edit", category }))
        }
        onOpenProfile={(memberId) => fromDrawer(() => setProfileId(memberId))}
        onSetStatus={(channel) => fromDrawer(() => setStatusOf(channel.id))}
        onChannelNotifications={(channel) =>
          fromDrawer(() =>
            openNotificationSettings({
              scope: "channel",
              id: channel.id,
              name: `#${channel.name}`,
              serverId: channel.server_id,
            }),
          )
        }
        onCategoryNotifications={(category) =>
          fromDrawer(() => openNotificationSettings(categoryTarget(category)))
        }
      />

      <UserPanel contextId={server.id} />
      {/* Outside the drawer, which closes as they open. */}
      {typeof document === "undefined"
        ? null
        : createPortal(
            <>
              <ChannelDialog
                server={server}
                state={channelDialog}
                onClose={() => setChannelDialog(null)}
              />
              <CategoryDialog
                server={server}
                state={categoryDialog}
                onClose={() => setCategoryDialog(null)}
              />
              <InviteDialog
                server={server}
                open={inviting}
                onClose={() => setInviting(false)}
              />
              <PauseJoinsDialog
                serverId={server.id}
                open={pausing}
                onClose={() => setPausing(false)}
              />
              <ServerProfileDialog
                server={server}
                open={editingProfile}
                onClose={() => setEditingProfile(false)}
              />
              <RoleChoiceDialog
                server={server}
                open={choosingRoles}
                onClose={() => setChoosingRoles(false)}
              />
              <CallStatusDialog
                serverId={server.id}
                channelId={statusOf ?? ""}
                open={statusOf !== null}
                onClose={() => setStatusOf(null)}
              />
              {profileId ? (
                <MemberProfileDialog
                  server={server}
                  memberId={profileId}
                  onClose={() => setProfileId(null)}
                />
              ) : null}
            </>,
            document.body,
          )}
    </aside>
  );
}

type RowMenu =
  | { kind: "channel"; channel: Channel }
  | { kind: "category"; category: Category };

const categoryTarget = (category: Category) => ({
  scope: "category" as const,
  id: category.id,
  name: category.name,
  serverId: category.server_id,
});

/** Rows the arrow keys stop at: those with a link or a button. */
function navigable(row: SidebarRow): boolean {
  if (row.kind === "participant" || row.kind === "crowd") return true;
  if (row.kind === "channel") return !isPendingId(row.channel.id);
  if (row.kind === "category") return !isPendingId(row.category.id);
  return false;
}

export function ChannelList({
  server,
  rows,
  activeChannelId,
  voiceChannelId,
  liveChannels,
  manageChannels,
  onEditChannel,
  onDuplicateChannel,
  onCreateChannel,
  onEditCategory,
  onOpenProfile,
  onSetStatus,
  onChannelNotifications,
  onCategoryNotifications,
}: {
  server: ServerDetail;
  rows: SidebarRow[];
  activeChannelId: string | undefined;
  voiceChannelId: string | null;
  liveChannels: LiveMap;
  manageChannels: boolean;
  onEditChannel: (channel: Channel) => void;
  onDuplicateChannel: (channel: Channel) => void;
  onCreateChannel: (categoryId: string | null) => void;
  onEditCategory: (category: Category) => void;
  onOpenProfile: (memberId: string) => void;
  /** The dialog for the status of a voice channel's call (GEL-162). */
  onSetStatus: (channel: Channel) => void;
  /** The notification dialog of a text channel, from its menu. */
  onChannelNotifications: (channel: Channel) => void;
  /** The notification dialog of a category, from its menu (GEL-171). */
  onCategoryNotifications: (category: Category) => void;
}) {
  const t = useT(shell);
  const seats = useVoiceRoster((s) => s.byServer[server.id] ?? EMPTY_OCCUPANCY);
  const calls = useVoiceRoster((s) => s.calls[server.id]);
  const self = useUserId();
  const collapsed = useCollapsedCategories((s) =>
    collapsedIn(s, self, server.id),
  );
  const scrollRef = useRef<HTMLDivElement>(null);
  // The visible span of the list, for the bars at its edges.
  const [view, setView] = useState({ top: 0, bottom: 0 });
  const measureView = useCallback((element: HTMLElement) => {
    const top = element.scrollTop;
    const bottom = top + element.clientHeight;
    setView((last) =>
      last.top === top && last.bottom === bottom ? last : { top, bottom },
    );
  }, []);
  const observe = useCallback(
    (element: HTMLDivElement | null) => {
      scrollRef.current = element;
      if (!element) return undefined;
      const observer = new ResizeObserver(() => measureView(element));
      observer.observe(element);
      return () => observer.disconnect();
    },
    [measureView],
  );
  const badges = useBadges();
  const reducedMotion = useReducedMotion();
  const touch = useMediaQuery(TOUCH_ROWS);
  const sizes = useListSizes();
  const rowsRef = useRef<HTMLDivElement>(null);
  const { unseen } = usePersonalRows(server, activeChannelId);
  const order = useChannelMoves({
    server,
    userId: self,
    rows,
    unseen,
    measured: () =>
      rows.flatMap((row, index) => {
        const at = virtualizer.measurementsCache[index];
        return at ? [{ row, start: at.start, end: at.end }] : [];
      }),
    scrollTo: (index) => virtualizer.scrollToIndex(index),
  });
  const { keptIndex } = order;
  // Not on the React Compiler; the warning is about memoising its return value.
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: (index) => sidebarRowHeight(rows[index], sizes, touch),
    getItemKey: (index) => rows[index]?.key ?? index,
    overscan: 10,
    // The first rows render before the list is measured.
    initialRect: { width: 0, height: 600 },
    rangeExtractor: (range) => {
      const shown = defaultRangeExtractor(range);
      return keptIndex < 0 || shown.includes(keptIndex)
        ? shown
        : [...shown, keptIndex].sort((a, b) => a - b);
    },
  });
  // Cached row positions still use the previous pitch.
  useLayoutEffect(() => virtualizer.measure(), [touch, sizes, virtualizer]);
  const scrollToRow = (index: number) =>
    virtualizer.scrollToIndex(index, {
      align: "center",
      behavior: reducedMotion ? "auto" : "smooth",
    });
  useShownChannel(server, rows, scrollRef, scrollToRow);
  const shown = useNewInList((s) => s.shown);
  const deleteChannel = useDeleteChannel(server.id);
  const deleteCategory = useDeleteCategory(server.id);
  const navigate = useNavigate();
  const rowHintId = useId();
  const [menu, setMenu] = useState<RowMenu | null>(null);
  const menuAnchor = useRef<HTMLElement | null>(null);
  const openMenu = (anchor: HTMLElement, next: RowMenu) => {
    menuAnchor.current = anchor;
    setMenu(next);
  };
  // What a held finger opens: the row menu. For members it holds a
  // channel's notifications (a voice channel has them too, for its chat,
  // GEL-211), and "Beitreten" first where a voice channel can be joined.
  const hasChannel = rows.some((row) => row.kind === "channel");
  // The key hint is read once, on the list's first row, not on every Tab
  // stop.
  const hintKey = rows.find((row) => navigable(row))?.key;
  // The list is one Tab stop; ↑ and ↓ move between its rows.
  const [focusedKey, setFocusedKey] = useState<string | null>(null);
  const items = virtualizer.getVirtualItems();
  const stop = listStop(
    items.flatMap((item) => {
      const row = rows[item.index];
      return row && navigable(row) ? [row.key] : [];
    }),
    focusedKey,
    activeChannelId,
  );
  // The row that last held focus. When it is deleted (from here or by
  // someone else) focus would fall to the page; it goes to the row now in
  // its place instead, unless the user has moved on.
  const lastFocused = useRef<{ key: string; index: number } | null>(null);
  useEffect(() => {
    const last = lastFocused.current;
    if (!last || rows.some((row) => row.key === last.key)) return;
    lastFocused.current = null;
    // After the commit's other effects, e.g. a confirm dialog closing and
    // handing focus back to the deleted row's button.
    window.setTimeout(() => {
      const active = document.activeElement;
      if (active && active !== document.body) return;
      if (scrollRef.current) focusRowNear(scrollRef.current, last.index);
    }, 0);
  }, [rows]);

  if (rows.length === 0) {
    if (!seesChannels(server))
      return <p className="sidebar-empty">{t("channels.noneVisible")}</p>;
    if (server.channels.length > 0)
      return <p className="sidebar-empty">{t("channels.allHidden")}</p>;
    if (!manageChannels)
      return <p className="sidebar-empty">{t("channels.emptyMember")}</p>;
    return (
      <div className="sidebar-empty sidebar-empty-action">
        <p>{t("channels.empty")}</p>
        <Button
          size="sm"
          icon={<PlusIcon size={16} />}
          onClick={() => onCreateChannel(null)}
        >
          {t("serverMenu.createChannel")}
        </Button>
      </div>
    );
  }

  // Who may join gets into a voice channel from its row: a double click,
  // the row's button and its menu. Not into the call's own channel.
  const canJoin = canJoinVoice(server);
  const joinable = (channel: Channel) =>
    canJoin &&
    channel.kind === "voice" &&
    channel.id !== voiceChannelId &&
    !isPendingId(channel.id);
  const openPage = (channel: Channel) =>
    void navigate({
      to: "/s/$serverId/c/$channelId",
      params: { serverId: server.id, channelId: channel.id },
    });
  /** Joins `channel` (or moves the call there); `open` its page with it,
   * as "Beitreten" on the page leaves the user there. */
  const join = (channel: Channel, open: boolean) => {
    if (!joinChannel(server, channel)) return;
    if (open && channel.id !== activeChannelId) openPage(channel);
  };
  const hasJoin = rows.some(
    (row) => row.kind === "channel" && joinable(row.channel),
  );
  const holdHint = manageChannels
    ? t(hasJoin ? "channels.holdHintManageJoin" : "channels.holdHintManage")
    : hasChannel
      ? t(hasJoin ? "channels.holdHintJoin" : "channels.holdHint")
      : null;

  const removeChannel = async (channel: Channel) => {
    if (
      !(await confirmAction({
        title: t("channels.deleteChannel.title", { name: channel.name }),
        message: t("channels.deleteChannel.message"),
        confirmLabel: t("channels.deleteChannel.confirm"),
      }))
    )
      return;
    deleteChannel.mutate(channel.id);
    if (channel.id === activeChannelId)
      void navigate({
        to: "/s/$serverId",
        params: { serverId: server.id },
        replace: true,
      });
  };
  const removeCategory = async (category: Category) => {
    if (
      await confirmAction({
        title: t("channels.deleteCategory.title", { name: category.name }),
        message: t("channels.deleteCategory.message"),
        confirmLabel: t("channels.deleteCategory.confirm"),
      })
    )
      deleteCategory.mutate(category.id);
  };

  // Unread channels out of view: a bar at that edge (GEL-213).
  const edges = unreadEdges(
    rows.flatMap((row, index) => {
      if (row.kind !== "channel") return [];
      const badge = badges.get(row.channel.id);
      const kind = badge ? unreadKind(badge) : null;
      const at = virtualizer.measurementsCache[index];
      return kind && at
        ? [
            {
              id: row.channel.id,
              mention: kind === "mention",
              top: at.start,
              bottom: at.end,
            },
          ]
        : [];
    }),
    view,
  );
  const reveal = (hint: EdgeHint) => {
    const index = rows.findIndex(
      (row) => row.kind === "channel" && row.channel.id === hint.id,
    );
    if (index >= 0) scrollToRow(index);
  };

  return (
    <div className="sidebar-list-frame">
      <div
        ref={observe}
        className="sidebar-list-scroll"
        onScroll={(event) => measureView(event.currentTarget)}
        {...order.list(() => rowsRef.current)}
      >
        <p id={rowHintId} className="sr-only">
          {t(
            manageChannels || hasChannel
              ? "channels.keyHintActions"
              : "channels.keyHint",
          )}
        </p>
        <div
          ref={rowsRef}
          role="list"
          aria-label={t("channels.label")}
          style={{ height: virtualizer.getTotalSize() }}
          className="relative"
          onKeyDown={moveWithinList}
        >
          {items.map((item) => {
            const row = rows[item.index];
            if (!row) return null;
            const hintId = row.key === hintKey ? rowHintId : undefined;
            const moving = order.row(row);
            return (
              <div
                key={item.key}
                data-index={item.index}
                role="listitem"
                aria-setsize={rows.length}
                aria-posinset={item.index + 1}
                className={`sidebar-virtual-row${moving?.dragged ? " is-dragged" : ""}`}
                {...moving?.drag}
                onKeyDown={moving?.onKey}
                onFocus={() => {
                  lastFocused.current = { key: row.key, index: item.index };
                  setFocusedKey(row.key);
                }}
                onBlur={endShowInList}
                style={{ top: item.start, height: item.size }}
                {...(navigable(row) ? LIST_ROW : {})}
              >
                {row.kind === "section" ? (
                  <h3 className="sidebar-section-heading">{row.label}</h3>
                ) : row.kind === "divider" ? (
                  <hr className="sidebar-divider" />
                ) : row.kind === "category" ? (
                  <CategoryRow
                    category={row.category}
                    collapsed={collapsed.includes(row.category.id)}
                    onToggle={() =>
                      toggleCategory(
                        self,
                        server.id,
                        row.category.id,
                        server.categories,
                      )
                    }
                    manage={manageChannels}
                    coarse={touch}
                    stop={row.key === stop}
                    hintId={hintId}
                    menuOpen={
                      menu?.kind === "category" &&
                      menu.category.id === row.category.id
                    }
                    onAdd={() => onCreateChannel(row.category.id)}
                    onMenu={(anchor) =>
                      openMenu(anchor, {
                        kind: "category",
                        category: row.category,
                      })
                    }
                  />
                ) : row.kind === "channel" ? (
                  <ChannelRow
                    channel={row.channel}
                    active={row.channel.id === activeChannelId}
                    shown={row.channel.id === shown}
                    inVoice={row.channel.id === voiceChannelId}
                    live={Object.keys(
                      liveChannels[row.channel.id] ?? EMPTY_LIVE_PEOPLE,
                    ).map(
                      (id) =>
                        server.members.find((member) => member.user_id === id)
                          ?.name ?? t("someone"),
                    )}
                    occupancy={
                      isAfkChannel(server, row.channel.id)
                        ? null
                        : occupancyOf(row.channel, seats)
                    }
                    call={calls?.[row.channel.id] ?? null}
                    manage={manageChannels}
                    coarse={touch}
                    stop={row.key === stop}
                    hintId={hintId}
                    menuOpen={
                      menu?.kind === "channel" &&
                      menu.channel.id === row.channel.id
                    }
                    onEdit={() => onEditChannel(row.channel)}
                    onJoin={
                      joinable(row.channel)
                        ? (open) => join(row.channel, open)
                        : undefined
                    }
                    onMenu={(anchor) =>
                      openMenu(anchor, {
                        kind: "channel",
                        channel: row.channel,
                      })
                    }
                  />
                ) : row.kind === "status" ? (
                  <p className="sidebar-call-status" title={row.text}>
                    {row.text}
                  </p>
                ) : row.kind === "participant" ? (
                  <ParticipantRowView
                    row={row}
                    server={server}
                    coarse={touch}
                    stop={row.key === stop}
                    hintId={hintId}
                    onOpenProfile={onOpenProfile}
                  />
                ) : row.kind === "crowd" ? (
                  <VoiceCrowdRow
                    row={row}
                    serverId={server.id}
                    stop={row.key === stop}
                    hintId={hintId}
                  />
                ) : (
                  <p className="sidebar-empty-category">
                    {t("channels.emptyCategory")}
                  </p>
                )}
              </div>
            );
          })}
          {order.dropTop === null ? null : (
            <div
              className="sidebar-drop-line"
              style={{ top: order.dropTop }}
              aria-hidden="true"
            />
          )}
        </div>
        {touch && holdHint ? (
          // Screen readers have each row's actions button instead.
          <p className="sidebar-hold-hint" aria-hidden="true">
            {holdHint}
          </p>
        ) : null}
        {menu ? (
          <SidebarRowMenu
            key={menu.kind === "channel" ? menu.channel.id : menu.category.id}
            menu={menu}
            manage={manageChannels}
            moves={order.moves(
              menu.kind,
              menu.kind === "channel" ? menu.channel.id : menu.category.id,
            )}
            pinned={menu.kind === "channel" && order.isPinned(menu.channel.id)}
            onPin={(channel) => order.pin(channel.id)}
            anchor={menuAnchor}
            onClose={() => setMenu(null)}
            onAdd={(category) => onCreateChannel(category.id)}
            onEditCategory={onEditCategory}
            onDeleteCategory={(category) => void removeCategory(category)}
            onEditChannel={onEditChannel}
            onDuplicateChannel={onDuplicateChannel}
            onDeleteChannel={(channel) => void removeChannel(channel)}
            onNotifications={onChannelNotifications}
            onCategoryNotifications={onCategoryNotifications}
            status={
              menu.kind === "channel" && menu.channel.kind === "voice"
                ? statusRights(server, menu.channel.id, seats, calls, self)
                : null
            }
            onSetStatus={onSetStatus}
            onOpen={(channel) => {
              // As a click on the row: unread, its chat with it (GEL-211).
              const badge = badges.get(channel.id);
              if (badge && unreadKind(badge)) askForVoiceChat(channel.id);
              openPage(channel);
            }}
            onJoin={
              menu.kind === "channel" && joinable(menu.channel)
                ? (channel) => {
                    // The row's link takes the focus: its "…" can go with
                    // the join.
                    menuAnchor.current
                      ?.closest("[data-list-row]")
                      ?.querySelector<HTMLElement>("[data-row-item]")
                      ?.focus();
                    join(channel, true);
                  }
                : undefined
            }
          />
        ) : null}
      </div>
      {/* After the list, so they come after its rows in the Tab order. */}
      {edges.above ? (
        <EdgeBar edge="above" hint={edges.above} onClick={reveal} />
      ) : null}
      {edges.below ? (
        <EdgeBar edge="below" hint={edges.below} onClick={reveal} />
      ) : null}
      {/* Where the row moved last went (GEL-174). */}
      {order.offered ? (
        <div role="status" className="sr-only">
          <span key={order.placed.moves}>{order.placed.text}</span>
        </div>
      ) : null}
    </div>
  );
}

/** A bar over an edge of the channel list: new messages or mentions lie
 * beyond it, and a click scrolls the nearest one into view. */
function EdgeBar({
  edge,
  hint,
  onClick,
}: {
  edge: "above" | "below";
  hint: EdgeHint;
  onClick: (hint: EdgeHint) => void;
}) {
  const t = useT(shell);
  return (
    <button
      type="button"
      className={`sidebar-edge-bar is-${edge} is-${hint.kind}`}
      onClick={() => onClick(hint)}
    >
      <ArrowDownIcon
        size={14}
        className={edge === "above" ? "is-up" : undefined}
      />
      {t(
        hint.kind === "mention"
          ? "channels.newMentions"
          : "channels.newMessages",
      )}
    </button>
  );
}

/**
 * A row's menu: from its "…" button, a right click, a long press or
 * Umschalt+F10. A voice channel's "Beitreten" and "Kanal öffnen" first, the
 * channel's notifications (a voice channel's are those of its chat), "Link
 * kopieren", "Kanal anheften", or "Lösen" with the moves among the pinned
 * channels (GEL-182), then what managers may do: editing, moving up and down
 * (GEL-174) and last deleting. The status of a
 * voice channel's call (GEL-162) comes after opening it.
 */
function SidebarRowMenu({
  menu,
  manage,
  moves,
  pinned,
  onPin,
  anchor,
  onClose,
  onAdd,
  onEditCategory,
  onDeleteCategory,
  onEditChannel,
  onDuplicateChannel,
  onDeleteChannel,
  onNotifications,
  onCategoryNotifications,
  status,
  onSetStatus,
  onOpen,
  onJoin,
}: {
  menu: RowMenu;
  manage: boolean;
  /** Among the pinned channels for one of them, else in the order for
   * everyone; `null` where the user cannot move the row. */
  moves: Moves | null;
  /** The menu's channel is pinned. */
  pinned: boolean;
  onPin: (channel: Channel) => void;
  anchor: RefObject<HTMLElement | null>;
  onClose: () => void;
  onAdd: (category: Category) => void;
  onEditCategory: (category: Category) => void;
  onDeleteCategory: (category: Category) => void;
  onEditChannel: (channel: Channel) => void;
  onDuplicateChannel: (channel: Channel) => void;
  onDeleteChannel: (channel: Channel) => void;
  onNotifications: (channel: Channel) => void;
  onCategoryNotifications: (category: Category) => void;
  /** What the user may do with the voice channel's status. */
  status: ReturnType<typeof statusRights> | null;
  onSetStatus: (channel: Channel) => void;
  /** Opens the page of the menu's voice channel. */
  onOpen: (channel: Channel) => void;
  /** Joins the menu's voice channel; absent where that is not offered. */
  onJoin: ((channel: Channel) => void) | undefined;
}) {
  const t = useT(shell);
  const tv = useT(voiceCatalog);
  const categoriesSupported = useCategoriesSupported((s) => s.supported);
  if (menu.kind === "category") {
    const { category } = menu;
    const managing: MenuEntry[] = manage
      ? [
          {
            kind: "item",
            label: t("rowMenu.createChannelHere"),
            icon: "plus",
            onSelect: () => onAdd(category),
          },
          {
            kind: "item",
            label: t("rowMenu.editCategory"),
            icon: "pencil",
            onSelect: () => onEditCategory(category),
          },
          ...(moves ? moveEntries(moves) : []),
          { kind: "separator" },
          {
            kind: "item",
            label: t("channels.deleteCategory.confirm"),
            icon: "trash",
            danger: true,
            onSelect: () => onDeleteCategory(category),
          },
        ]
      : [];
    const label = t("rowMenu.categoryLabel", { name: category.name });
    // A v0.30 server knows no category settings (remove in v0.32).
    if (!categoriesSupported)
      return (
        <RowMenu
          open
          onClose={onClose}
          anchor={anchor}
          label={label}
          entries={managing}
        />
      );
    return (
      <NotificationRowMenu
        target={categoryTarget(category)}
        label={label}
        anchor={anchor}
        onClose={onClose}
        extra={managing}
        onSettings={() => onCategoryNotifications(category)}
      />
    );
  }
  const { channel } = menu;
  const managing: MenuEntry[] = manage
    ? [
        {
          kind: "item",
          label: t("rowMenu.editChannel"),
          icon: "pencil",
          onSelect: () => onEditChannel(channel),
        },
        {
          kind: "item",
          label: t("rowMenu.duplicateChannel"),
          icon: "copy",
          onSelect: () => onDuplicateChannel(channel),
        },
        ...(moves && !pinned ? moveEntries(moves) : []),
        { kind: "separator" },
        {
          kind: "item",
          label: t("channels.deleteChannel.confirm"),
          icon: "trash",
          danger: true,
          onSelect: () => onDeleteChannel(channel),
        },
      ]
    : [];
  const joining: MenuEntry[] = onJoin
    ? [
        {
          kind: "item",
          label: t("rowMenu.join"),
          icon: "phone",
          onSelect: () => onJoin(channel),
        },
      ]
    : [];
  const opening: MenuEntry[] =
    channel.kind === "voice"
      ? [
          {
            kind: "item",
            label: t("rowMenu.openChannel"),
            icon: "arrow-right",
            onSelect: () => onOpen(channel),
          },
        ]
      : [];
  const statusEntries: MenuEntry[] = [];
  if (status?.set)
    statusEntries.push({
      kind: "item",
      label: tv("callStatus.set"),
      icon: "smile",
      onSelect: () => onSetStatus(channel),
    });
  if (status?.clear)
    statusEntries.push({
      kind: "item",
      label: tv("callStatus.clear"),
      icon: "trash",
      onSelect: () => sendCallStatus(channel.server_id, channel.id, ""),
    });
  const sharing: MenuEntry = {
    kind: "item",
    label: t("rowMenu.copyLink"),
    icon: "link",
    onSelect: () =>
      void copyLink(
        conversationPath({
          serverId: channel.server_id,
          channelId: channel.id,
        }),
      ),
  };
  const pinning: MenuEntry[] = [
    {
      kind: "item",
      label: t(pinned ? "rowMenu.unpinChannel" : "rowMenu.pinChannel"),
      icon: "pin",
      onSelect: () => onPin(channel),
    },
    ...(moves && pinned ? moveEntries(moves) : []),
  ];
  return (
    <NotificationRowMenu
      target={{
        scope: "channel",
        id: channel.id,
        // A voice channel's notifications are those of its chat.
        name: channelTag(channel),
        serverId: channel.server_id,
        voiceChat: channel.kind === "voice",
        forum: holdsPosts(channel.kind),
      }}
      anchor={anchor}
      onClose={onClose}
      lead={[...joining, ...opening, ...statusEntries]}
      extra={[sharing, ...pinning, ...managing]}
      onSettings={() => onNotifications(channel)}
    />
  );
}

export function ParticipantRowView({
  row,
  server,
  coarse = false,
  stop = true,
  hintId,
  onOpenProfile,
}: {
  row: ParticipantRow;
  server: ServerDetail;
  /** A touch screen: "Zuschauen" is in the row's menu only. */
  coarse?: boolean;
  /** Whether this row holds the list's Tab stop. */
  stop?: boolean;
  hintId?: string;
  onOpenProfile: (memberId: string) => void;
}) {
  const t = useT(shell);
  const tv = useT(voiceCatalog);
  const me = useSession((s) => s.user?.id);
  const self = row.member.user_id === me;
  const { member, flags, live } = row;
  // The profile has the volume only for someone in your own call (GEL-275).
  const inMyCall = useVoice(
    (s) =>
      s.status === "joined" &&
      s.serverId === server.id &&
      s.channelId === flags.channelId,
  );
  const profileLabel = t(
    inMyCall ? "participant.profileAndVolume" : "participant.profile",
  );
  // What a moderator closed for everyone (GEL-145) before the own choice.
  const headsetOff = flags.deafened || flags.modDeafened;
  const state = flags.modDeafened
    ? tv("moderation.deafened")
    : flags.deafened
      ? t("participant.deafened")
      : flags.modMuted
        ? tv("moderation.muted")
        : flags.muted
          ? t("participant.muted")
          : null;
  const speaking =
    useSpeaking(server.id, flags.channelId, member.user_id) && !silenced(flags);
  // Someone live can be watched from here (GEL-234): a button while the row
  // is pointed at or focused, and a menu. Without one a right click opens the
  // profile, as a click does.
  const offer = useWatchLive(server, {
    userId: member.user_id,
    channelId: flags.channelId,
    live,
  });
  const menu = useRowMenu();
  if (!offer && menu.open) menu.close();
  // The viewer's nickname for them, if any (GEL-313).
  const shown = useShownPerson();
  const roving = useRovingRow(true, stop, true);
  const openProfile = () => onOpenProfile(member.user_id);
  const person = live
    ? { userId: member.user_id, channelId: flags.channelId }
    : null;
  const { trigger: tip, at, hide } = useTip();
  // The badge went with the Live, and no pointer leaves it.
  if (at && !live) hide();
  const hovered = at !== null && !menu.open;
  // A finger gets the picture with the row's menu.
  const held = coarse && menu.open;
  const preview = useLivePreview(server, hovered || held ? person : null);
  const profile = (
    // A button, so a tap (iOS sends no contextmenu on long-press) and the
    // keyboard reach the profile with its volume controls too.
    <button
      type="button"
      className={`sidebar-participant${speaking ? " is-speaking" : ""}`}
      title={self ? t("participant.ownProfile") : profileLabel}
      tabIndex={roving.tabIndex(0)}
      aria-describedby={hintId}
      onClick={openProfile}
      onFocus={tip.onFocus}
      onBlur={tip.onBlur}
      {...(offer ? menu.hold : {})}
      {...ROW_ITEM}
    >
      <AvatarFrame
        decoration={member.avatar_decoration}
        accent={member.accent_color}
        small
        speaking={speaking}
      >
        <Avatar
          id={member.user_id}
          name={member.name}
          url={memberPicture(member)}
          className={speaking ? "is-speaking" : ""}
        />
      </AvatarFrame>
      <span className="sidebar-participant-name">
        {shown({ id: member.user_id, name: member.name }).name}
      </span>
      {/* The avatar ring alone is colour: the bars say it in shape, and
          in words for screen readers. A speaker icon would read as "in
          the channel", as in the member list. */}
      {speaking ? (
        <span
          className="sidebar-participant-speaking"
          title={t("participant.speaking")}
        >
          <span className="speaking-bars" aria-hidden="true">
            <span />
            <span />
            <span />
          </span>
          <span className="sr-only">{t("participant.speaking")}</span>
        </span>
      ) : null}
      {live ? (
        <span
          className="sidebar-participant-live"
          title={preview ? "" : "Live" /* i18n-ok */}
          onPointerEnter={tip.onPointerEnter}
          onPointerLeave={tip.onPointerLeave}
        >
          <LiveIcon size={13} />
          <span className="sr-only">Live{/* i18n-ok */}</span>
        </span>
      ) : null}
      {flags.camera ? (
        <span
          className="sidebar-participant-camera"
          title={tv("room.cameraOn")}
        >
          <CameraIcon size={13} />
          <span className="sr-only">{tv("room.cameraOn")}</span>
        </span>
      ) : null}
      {self ? null : <LocallyMutedIcon userId={row.member.user_id} />}
      {state ? (
        <span className="sidebar-participant-state" title={state}>
          {headsetOff ? <HeadsetOffIcon size={13} /> : <MicOffIcon size={13} />}
          <span className="sr-only">{state}</span>
        </span>
      ) : null}
    </button>
  );
  return (
    <>
      <div
        className={`group sidebar-participant-row${offer && !coarse ? " has-watch" : ""}${menu.open ? " is-menu-open" : ""}`}
        {...roving.keys}
        {...(offer
          ? rowMenuKeys(menu.show, roving.keys.onKeyDown)
          : {
              onContextMenu: (event: MouseEvent) => {
                event.preventDefault();
                openProfile();
              },
            })}
      >
        {profile}
        {hovered && preview ? (
          <LivePreviewCard at={at} hide={hide} picture={preview} />
        ) : null}
        {offer && !coarse ? (
          <span className={HOVER_ACTIONS}>
            <IconButton
              label={offer.label}
              onClick={offer.watch}
              small
              tabIndex={roving.tabIndex(1)}
            >
              <EyeIcon size={14} />
            </IconButton>
          </span>
        ) : null}
      </div>
      {offer ? (
        <RowMenu
          open={menu.open}
          onClose={menu.close}
          anchor={menu.anchor}
          label={shown({ id: member.user_id, name: member.name }).name}
          intro={
            held && preview ? (
              <img className="live-preview-intro" src={preview} alt="" />
            ) : null
          }
          entries={[
            {
              kind: "item",
              label: offer.label,
              icon: "eye",
              onSelect: offer.watch,
            },
            {
              kind: "item",
              label: profileLabel,
              icon: "users",
              onSelect: openProfile,
            },
          ]}
        />
      ) : null}
    </>
  );
}

/** A category: its name folds its channels away and back (GEL-171). */
function CategoryRow({
  category,
  collapsed,
  onToggle,
  manage,
  coarse,
  stop,
  hintId,
  menuOpen,
  onAdd,
  onMenu,
}: {
  category: Category;
  collapsed: boolean;
  onToggle: () => void;
  manage: boolean;
  coarse: boolean;
  stop: boolean;
  hintId: string | undefined;
  /** Its menu is open: the actions stay in sight for the "…" it hangs on. */
  menuOpen: boolean;
  onAdd: () => void;
  onMenu: (anchor: HTMLElement) => void;
}) {
  const t = useT(shell);
  const pending = isPendingId(category.id);
  // On a v0.30 server only who manages channels has a menu here (remove in
  // v0.32).
  const supported = useCategoriesSupported((s) => s.supported);
  const actions = !pending && (manage || supported);
  const { mute, level } = useCategorySetting(category.id);
  const bell = useRowBell(rowBell(mute, level));
  const roving = useRovingRow(actions, stop);
  const hold = useHoldMenu(actions ? onMenu : undefined);
  return (
    <div
      className={[
        "group sidebar-category-row",
        pending ? "opacity-50" : "",
        menuOpen ? "is-menu-open" : "",
      ].join(" ")}
      {...roving.keys}
      {...(actions ? rowMenuKeys(onMenu, roving.keys.onKeyDown) : {})}
    >
      <h3 className="sidebar-category-heading">
        <button
          type="button"
          className="sidebar-category-toggle"
          aria-expanded={!collapsed}
          aria-describedby={
            [hintId, bell.describedBy].filter(Boolean).join(" ") || undefined
          }
          disabled={pending}
          tabIndex={roving.tabIndex(0)}
          {...hold}
          {...bell.focus}
          onClick={onToggle}
          {...ROW_ITEM}
        >
          <ChevronIcon size={12} className="sidebar-category-chevron" />
          <span className="sidebar-category-name">{category.name}</span>
          {bell.icon}
        </button>
      </h3>
      {!actions ? null : coarse ? (
        <span className={TOUCH_ACTIONS}>
          <IconButton
            label={t("category.actionsLabel", { name: category.name })}
            onClick={(event) => onMenu(event.currentTarget)}
            small
            expanded={menuOpen}
            tabIndex={roving.tabIndex(1)}
          >
            <MoreIcon size={18} />
          </IconButton>
        </span>
      ) : (
        // These stay focusable (only faded) while out of sight. Renaming
        // and deleting are in the menu.
        <span className={HOVER_ACTIONS}>
          {manage ? (
            <IconButton
              label={t("category.createChannelLabel", { name: category.name })}
              onClick={onAdd}
              small
              tabIndex={roving.tabIndex(1)}
            >
              <PlusIcon size={14} />
            </IconButton>
          ) : null}
          <IconButton
            label={t("category.actionsLabel", { name: category.name })}
            onClick={(event) => onMenu(event.currentTarget)}
            small
            expanded={menuOpen}
            tabIndex={roving.tabIndex(manage ? 2 : 1)}
          >
            <MoreIcon size={14} />
          </IconButton>
        </span>
      )}
    </div>
  );
}

export function ChannelRow({
  channel,
  active,
  shown = false,
  inVoice,
  live,
  occupancy,
  call = null,
  manage,
  coarse,
  stop,
  hintId,
  menuOpen = false,
  onEdit,
  onJoin,
  onMenu,
}: {
  channel: Channel;
  active: boolean;
  /** Just created: it stands out while it has the focus (GEL-178). */
  shown?: boolean;
  inVoice: boolean;
  /** Who is live in this voice channel. */
  live: readonly string[];
  /** How full this voice channel is; `null` without a user limit. */
  occupancy: Occupancy | null;
  /** The call in this voice channel (GEL-162); `null` without one. */
  call?: VoiceCall | null;
  manage: boolean;
  /** A touch screen: a long press instead of the hover actions. */
  coarse: boolean;
  /** Whether this row holds the list's Tab stop. */
  stop: boolean;
  hintId: string | undefined;
  /** Its menu is open: the actions stay in sight for the "…" it hangs on. */
  menuOpen?: boolean;
  onEdit: () => void;
  /** Joins this voice channel; `open` its page too. Absent where joining
   * is not offered: a text channel, no permission, the call's own channel. */
  onJoin?: (open: boolean) => void;
  onMenu: (anchor: HTMLElement) => void;
}) {
  const t = useT(shell);
  const tr = useT(rolesCatalog);
  const ts = useT(serversCatalog);
  const tv = useT(voiceCatalog);
  // The title says how long the call runs, and counts while it is read.
  const [pointed, setPointed] = useState(false);
  const duration = useCallDuration(pointed ? (call?.startedAt ?? null) : null);
  const pending = isPendingId(channel.id);
  const mute = useChannelMute(channel.id);
  const ownLevel = useOwnLevel(channel.id);
  const voice = channel.kind === "voice";
  // A voice channel's mute and level are its chat's (GEL-211): neither
  // marks the room.
  const bell = useRowBell(voice ? null : rowBell(mute, ownLevel));
  // A voice channel's row shows what is unread in its chat (GEL-211).
  const badge = useBadge({ channelId: channel.id });
  const unread = badge.count > 0 || badge.dot;
  // The open conversation shows its draft in the composer already.
  const draft = useHasDraft(useUserId(), channel.id) && !active;
  // At most two marks after the name, so a long one keeps its room
  // (design review F25): the others are only read out.
  const marks = trailingMarks({
    mention: badge.count > 0,
    live: live.length > 0,
    seats: occupancy !== null,
    warning: Boolean(channel.content_warning),
    draft,
    // One lock a row: that of a full channel goes before.
    lock: Boolean(channel.limited) && !occupancy?.full,
  });
  const body = (
    <>
      <ChannelIcon kind={channel.kind} size={25} className="channel-row-icon" />
      <span className="channel-row-name">{channel.name}</span>
      {channel.content_warning ? (
        <Badge className="channel-row-warning">
          {ts(`channel.warning.${channel.content_warning}`)}
        </Badge>
      ) : null}
      {draft ? (
        marks.draft ? (
          <span className="channel-row-draft" title={t("channel.draft")}>
            <PencilIcon size={13} />
            <span className="sr-only">{t("channel.draft")}</span>
          </span>
        ) : (
          <span className="sr-only">{t("channel.draft")}</span>
        )
      ) : null}
      {channel.limited ? (
        // The hover actions lie over it while they show (index.css).
        <span
          className={marks.lock ? "channel-row-lock" : "sr-only"}
          role="img"
          aria-label={tr("limitedLabel")}
        >
          <LockIcon size={14} />
        </span>
      ) : null}
      {bell.icon}
      {occupancy ? (
        <span className="channel-row-seats">
          {occupancy.full ? <LockIcon size={12} /> : null}
          <span aria-hidden="true">
            {occupancy.people}/{occupancy.limit}
          </span>
          <span className="sr-only">
            {t(occupancy.full ? "channel.seatsFull" : "channel.seats", {
              people: occupancy.people,
              limit: occupancy.limit,
            })}
          </span>
        </span>
      ) : null}
      <UnreadBadge
        channelId={channel.id}
        showDot={false}
        // A forum's number counts replies.
        mention={!holdsPosts(channel.kind)}
      />
      {live.length > 0 ? (
        <span className="channel-row-live" title={liveSentence(live, false)}>
          <span aria-hidden="true">Live{/* i18n-ok */}</span>
          <span className="sr-only">{liveSentence(live, false)}</span>
        </span>
      ) : null}
    </>
  );
  const rowClass = [
    "group channel-row",
    active ? "is-active" : "",
    unread ? "is-unread" : "",
    pending ? "opacity-50" : "",
    // A voice channel's mute is its chat's (GEL-211): the room is as
    // reachable as before, so it is not dimmed.
    mute && !voice ? "is-muted" : "",
    inVoice ? "is-in-voice" : "",
    menuOpen ? "is-menu-open" : "",
    shown ? "is-shown" : "",
  ]
    .filter(Boolean)
    .join(" ");
  // Its menu: joining a voice channel for those who may, opening it and the
  // channel's notifications for everyone, editing and deleting for those
  // who manage channels.
  const actions = !pending;
  const roving = useRovingRow(actions, stop, true);
  const label = channelTag(channel);
  const hold = useHoldMenu(actions ? onMenu : undefined);
  const link = useRef<HTMLAnchorElement>(null);
  // A double click joins. Its first click opened the page as every click
  // does, so its second one opens nothing again. With a modifier held the
  // clicks stay the browser's (a new tab).
  const plain = (event: MouseEvent) =>
    !(event.ctrlKey || event.metaKey || event.shiftKey || event.altKey);
  // A voice row that is bold for its chat leads to the message: its chat
  // opens with the page, as from a toast (GEL-211).
  const opensChat = voice && unread;
  const doubleClick = onJoin
    ? {
        onDoubleClick: (event: MouseEvent) => {
          if (plain(event)) onJoin(false);
        },
      }
    : {};
  const onClick = (event: MouseEvent) => {
    if (!plain(event)) return;
    if (onJoin && event.detail > 1) {
      event.preventDefault();
      return;
    }
    if (opensChat) askForVoiceChat(channel.id);
  };

  return (
    <div
      className={rowClass}
      // How many hover actions lie over the row's end (index.css).
      style={
        actions && !coarse
          ? ({
              "--row-actions": 1 + (onJoin ? 1 : 0) + (manage ? 1 : 0),
            } as CSSProperties)
          : undefined
      }
      onMouseEnter={() => setPointed(true)}
      onMouseLeave={() => setPointed(false)}
      {...roving.keys}
      {...(actions ? rowMenuKeys(onMenu, roving.keys.onKeyDown) : {})}
    >
      {pending ? (
        <span className="channel-row-link">{body}</span>
      ) : (
        <Link
          to="/s/$serverId/c/$channelId"
          params={{ serverId: channel.server_id, channelId: channel.id }}
          aria-current={active ? "page" : undefined}
          aria-describedby={
            [hintId, bell.describedBy].filter(Boolean).join(" ") || undefined
          }
          title={
            [
              inVoice && t("channel.connected", { name: channel.name }),
              occupancy?.full && t("channel.full"),
              duration && tv("callDuration.label", { time: duration }),
            ]
              .filter(Boolean)
              .join(" · ") || undefined
          }
          tabIndex={roving.tabIndex(0)}
          className="channel-row-link"
          ref={link}
          {...hold}
          {...bell.focus}
          {...doubleClick}
          onClick={onClick}
          {...ROW_ITEM}
        >
          {body}
        </Link>
      )}
      {!actions ? null : coarse ? (
        <span className={TOUCH_ACTIONS}>
          <IconButton
            label={t("channel.actionsLabel", { name: label })}
            onClick={(event) => onMenu(event.currentTarget)}
            small
            expanded={menuOpen}
            tabIndex={roving.tabIndex(1)}
          >
            <MoreIcon size={18} />
          </IconButton>
        </span>
      ) : (
        // Out of sight (index.css) they are out of the accessibility tree
        // and the Tab order too: the link is the row's way in.
        <span className={HOVER_ACTIONS}>
          {onJoin ? (
            <IconButton
              label={t("channel.joinLabel", { name: label })}
              onClick={() => {
                // The link takes the focus: this button goes with the join.
                link.current?.focus();
                onJoin(true);
              }}
              small
              tabIndex={roving.tabIndex(1)}
            >
              <PhoneIcon size={14} />
            </IconButton>
          ) : null}
          {manage ? (
            <IconButton
              label={t("channel.editLabel", { name: label })}
              onClick={onEdit}
              small
              tabIndex={roving.tabIndex(onJoin ? 2 : 1)}
            >
              <PencilIcon size={14} />
            </IconButton>
          ) : null}
          <IconButton
            label={t("channel.actionsLabel", { name: label })}
            onClick={(event) => onMenu(event.currentTarget)}
            small
            expanded={menuOpen}
            tabIndex={roving.tabIndex((onJoin ? 1 : 0) + (manage ? 1 : 0) + 1)}
          >
            <MoreIcon size={14} />
          </IconButton>
        </span>
      )}
    </div>
  );
}
