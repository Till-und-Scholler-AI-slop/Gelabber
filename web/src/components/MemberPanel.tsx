// Real presence and voice occupancy stay independent of message scroll state.
// The list is virtual (#613): only the rows in view are in the page, so a
// server with thousands of members online stays light.
import { measureElement, useVirtualizer } from "@tanstack/react-virtual";
import {
  memo,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useShallow } from "zustand/react/shallow";

import { useSession } from "../auth/session.ts";
import type { User } from "../auth/types.ts";
import { useT } from "../i18n/catalog.ts";
import { members as membersCatalog } from "../i18n/catalogs/members.ts";
import { roles as rolesCatalog } from "../i18n/catalogs/roles.ts";
import { servers as serversCatalog } from "../i18n/catalogs/servers.ts";
import { formatUntil } from "../i18n/format.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { useListSizes } from "../interface/density.ts";
import { accessOf, membersWhoSee, roleListSummary } from "../servers/roles.ts";
import { useActiveTimeout } from "../servers/timeout.ts";
import type { Channel, Member, ServerDetail } from "../servers/types.ts";
import {
  EMPTY_LIVE,
  EMPTY_OCCUPANCY,
  isLiveIn,
  useVoiceRoster,
  type LiveMap,
  type VoiceFlags,
} from "../voice/roster.ts";
import { useVoice } from "../voice/session.ts";
import { showsMuted } from "../voice/voiceStore.ts";
import { statusLine } from "../profile/status.ts";
import { presenceOf, usePresenceStore } from "../ws/live.ts";
import { Avatar } from "./Avatar.tsx";
import { BotLabel } from "./BotLabel.tsx";
import { ClockIcon, CrownIcon, LiveIcon, UsersIcon } from "./Icons.tsx";
import {
  groupMembers,
  memberListRows,
  memberRowEstimate,
  membersByName,
  type MemberGroup,
  type MemberListRow,
} from "./memberListRows.ts";
import { toggleMemberPanel, useMemberPanelHidden } from "./memberPanelState.ts";
import { MemberProfileDialog } from "./MemberProfileDialog.tsx";
import { PresenceAvatar } from "./PresenceAvatar.tsx";
import { ServerTagChip } from "./ServerTagChip.tsx";
import { StyledName } from "./StyledName.tsx";
import {
  LIST_ROW,
  listStop,
  moveWithinList,
  neighbourRow,
  ROW_ITEM,
} from "./rowKeys.ts";
import { SidebarEdge } from "./SidebarEdge.tsx";
import { useFittedWidths } from "./sidebarWidths.ts";
import { MEMBERS_BREAKPOINT, memberListShown } from "./sidebarLayout.ts";
import { useSidePanel } from "./sidePanel.ts";
import { matchesMediaQuery } from "./useMediaQuery.ts";
import { VoiceStateIcons } from "./VoiceStateIcons.tsx";
import { SkeletonRows } from "./ui/Skeleton.tsx";
import { WorkspaceDrawer } from "./WorkspaceNavigation.tsx";
import { nameStyle } from "../people/nameStyle.ts";
import { useShownPerson } from "../people/shownPerson.ts";
import { usePersonMenu } from "../people/usePersonMenu.tsx";
import { memberPicture } from "../people/displayName.ts";

/** Header button: show or hide the member list on wide screens. A voice
 * channel's says how many there are, where its header has room (stage.css). */
export function MemberPanelToggle({ count }: { count?: number }) {
  const t = useT(membersCatalog);
  const hidden = useMemberPanelHidden();
  return (
    <button
      type="button"
      className={`lr-header-icon member-panel-toggle${count === undefined ? "" : " voice-header-word"}${hidden ? "" : " is-on"}`}
      aria-pressed={!hidden}
      aria-label={t("toggle.label")}
      title={hidden ? t("toggle.show") : t("toggle.hide")}
      onClick={() => toggleMemberPanel()}
    >
      <UsersIcon size={18} />
      {count === undefined ? null : (
        <span aria-hidden="true">
          {t("panel.title")} {count}
        </span>
      )}
    </button>
  );
}

/** The server's members; in a limited `channel` only those who see it,
 * under "Zugriff: {who}" (GEL-99).
 * Drawn when its props or its own state change, as ServerRail.tsx. */
export const MemberPanel = memo(function MemberPanel({
  server,
  channel,
  action,
}: {
  server: ServerDetail;
  channel?: Pick<Channel, "limited" | "role_ids" | "member_ids">;
  /** Beside the count, such as the way to get people into the call. */
  action?: ReactNode;
}) {
  const t = useT(membersCatalog);
  const hidden = useMemberPanelHidden();
  const serverId = server.id;
  const limited = channel?.limited ? channel : null;
  const incomplete = server.saved || server.members_left_out;
  const members = useMemo(
    () => (limited ? membersWhoSee(server, limited) : server.members),
    [server, limited],
  );
  const meUser = useSession((state) => state.user);
  const me = meUser?.id;
  // Of this server only: a frame of another one must not reach the list.
  const presence = usePresenceStore((state) => state.byServer[serverId]);
  const seats = useVoiceRoster(
    (state) => state.byServer[serverId] ?? EMPTY_OCCUPANCY,
  );
  const live = useVoiceRoster((state) => state.live[serverId] ?? EMPTY_LIVE);
  const session = useVoice(
    useShallow((state) => ({
      status: state.status,
      serverId: state.serverId,
      channelId: state.channelId,
      muted: showsMuted(state),
      deafened: state.deafened,
    })),
  );
  const [drawerOpen, setDrawerOpen] = useState(false);
  useSidePanel(() =>
    matchesMediaQuery(`(max-width: ${MEMBERS_BREAKPOINT}px)`)
      ? setDrawerOpen(true)
      : toggleMemberPanel(),
  );
  const fitted = useFittedWidths();
  useEffect(() => (hidden ? undefined : memberListShown()), [hidden]);
  const [profile, setProfile] = useState<{
    serverId: string;
    memberId: string;
  } | null>(null);
  const drawerId = useId();
  const names = useMemo(
    () => new Map(server.channels.map((channel) => [channel.id, channel.name])),
    [server.channels],
  );
  // The group headings and their order are in the current language.
  const locale = useCurrentLocale();
  const roles = server.roles;
  // By the names the rows show (GEL-91).
  const shown = useShownPerson();
  // Sorted apart from the presence, which changes far more often.
  const sorted = useMemo(
    () =>
      membersByName(
        members,
        (member) => shown({ id: member.user_id, name: member.name }).name,
      ),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- see locale
    [members, locale, shown],
  );
  const groups = useMemo(
    () => groupMembers(sorted, (id) => presence?.[id] ?? "x", { roles }),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- see locale
    [sorted, presence, roles, locale],
  );

  return (
    <>
      <button
        type="button"
        className="member-drawer-trigger"
        aria-label={
          incomplete
            ? t("panel.title")
            : t("panel.countLabel", { count: members.length })
        }
        aria-expanded={drawerOpen}
        aria-controls={drawerId}
        onClick={() => setDrawerOpen(true)}
      >
        <UsersIcon size={18} />
        <span className="member-drawer-trigger-label">{t("panel.title")}</span>
        {incomplete ? null : (
          <span className="member-drawer-trigger-count">{members.length}</span>
        )}
      </button>
      <SidebarEdge
        side="members"
        width={fitted.members}
        controls={drawerId}
        hidden={hidden}
      />
      <WorkspaceDrawer
        id={drawerId}
        title={t("panel.title")}
        open={drawerOpen}
        onClose={() => setDrawerOpen(false)}
        breakpoint={MEMBERS_BREAKPOINT}
        className={`member-panel-drawer${hidden ? " is-collapsed" : ""}`}
      >
        <aside className="member-panel" aria-label={t("panel.title")}>
          <header className="member-panel-heading">
            <h2>{t("panel.title")}</h2>
            <span>
              {incomplete ? null : <p>{members.length}</p>}
              {action}
            </span>
          </header>
          {limited && !server.members_left_out ? (
            <p className="member-panel-access">
              {t("panel.access", {
                summary: roleListSummary("see", accessOf(limited), server),
              })}
            </p>
          ) : null}
          {incomplete ? (
            <div className="p-4">
              <SkeletonRows count={6} avatars />
            </div>
          ) : (
            <MemberList
              groups={groups}
              server={server}
              me={me}
              meUser={meUser}
              seats={seats}
              live={live}
              session={session}
              names={names}
              onOpenProfile={(memberId) => {
                setDrawerOpen(false);
                setProfile({ serverId, memberId });
              }}
            />
          )}
        </aside>
      </WorkspaceDrawer>
      <MemberProfileDialog
        server={server}
        memberId={profile?.serverId === serverId ? profile.memberId : null}
        onClose={() => setProfile(null)}
      />
    </>
  );
});

type VoiceSession = {
  status: string;
  serverId: string | null;
  channelId: string | null;
  muted: boolean;
  deafened: boolean;
};

function MemberList({
  groups,
  server,
  me,
  meUser,
  seats,
  live,
  session,
  names,
  onOpenProfile,
}: {
  groups: MemberGroup<Member>[];
  server: ServerDetail;
  me: string | undefined;
  meUser: User | null;
  seats: Record<string, VoiceFlags>;
  live: LiveMap;
  session: VoiceSession;
  names: Map<string, string>;
  onOpenProfile: (memberId: string) => void;
}) {
  const t = useT(membersCatalog);
  const scrollRef = useRef<HTMLDivElement>(null);
  const rows = useMemo(() => memberListRows(groups), [groups]);
  const sizes = useListSizes();
  const memberCount = groups.reduce(
    (total, group) => total + group.members.length,
    0,
  );
  // Not on the React Compiler; the warning is about memoising its return value.
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: (index) => memberRowEstimate(rows[index], sizes),
    getItemKey: (index) => rows[index]?.key ?? index,
    // A hidden list (the drawer closed, or still closed on the first render
    // on a wide screen) measures every row as 0. That size would stay
    // cached, and the list would jump once it shows: keep the guess.
    measureElement: (element, entry, instance) =>
      measureElement(element, entry, instance) ||
      memberRowEstimate(rows[instance.indexFromElement(element)], sizes),
    overscan: 10,
    // The first rows render before the list is measured.
    initialRect: { width: 0, height: 600 },
  });
  // Rows out of view keep the height of the previous density. Before the
  // paint: the rows in view report their new height right after it.
  useLayoutEffect(() => virtualizer.measure(), [sizes, virtualizer]);
  const items = virtualizer.getVirtualItems();
  // The list is one Tab stop; ↑ and ↓ move between the members. The key
  // hint is read once, on the first member, not on every row.
  const hintId = useId();
  const hintKey = rows.find((row) => row.kind === "member")?.key;
  const [focusedKey, setFocusedKey] = useState<string | null>(null);
  const stop = listStop(
    items.flatMap((item) => {
      const row = rows[item.index];
      return row?.kind === "member" ? [row.key] : [];
    }),
    focusedKey,
    undefined,
  );
  // The row that held focus. When it leaves the page (the member left, or
  // their status moved them out of view) focus would fall to the page; it
  // goes to the row now in its place instead, unless the user moved on.
  const lastFocused = useRef<{ element: HTMLElement; index: number } | null>(
    null,
  );
  useEffect(() => {
    const last = lastFocused.current;
    if (!last || last.element.isConnected) return;
    lastFocused.current = null;
    const active = document.activeElement;
    if (active && active !== document.body) return;
    if (scrollRef.current) focusMemberNear(scrollRef.current, last.index);
  }, [rows]);

  return (
    <div ref={scrollRef} className="member-panel-list">
      <p id={hintId} className="sr-only">
        {t("panel.keyHint")}
      </p>
      <div
        role="list"
        aria-label={t("panel.title")}
        style={{ height: virtualizer.getTotalSize() }}
        className="relative"
        onKeyDown={moveWithinList}
        onBlur={(event) => {
          const target = event.target as HTMLElement;
          if (
            target.isConnected &&
            !event.currentTarget.contains(event.relatedTarget as Node | null)
          )
            lastFocused.current = null;
        }}
      >
        {items.map((item) => {
          const row = rows[item.index];
          if (!row) return null;
          return (
            <div
              key={item.key}
              ref={virtualizer.measureElement}
              data-index={item.index}
              role="listitem"
              // Members count among members only (headings sit between
              // them as list items too): "3 of 1000", not "of 1002".
              aria-setsize={row.kind === "member" ? memberCount : undefined}
              aria-posinset={row.kind === "member" ? row.position : undefined}
              className={memberRowClass(row)}
              style={{ transform: `translateY(${item.start}px)` }}
              {...(row.kind === "member" ? LIST_ROW : {})}
              onFocus={(event) => {
                if (row.kind !== "member") return;
                lastFocused.current = {
                  element: event.target as HTMLElement,
                  index: item.index,
                };
                setFocusedKey(row.key);
              }}
            >
              {row.kind === "heading" ? (
                <h3 className="member-group-heading">
                  {row.label} {row.count}
                </h3>
              ) : (
                <MemberRow
                  listed={row.member}
                  server={server}
                  me={me}
                  meUser={meUser}
                  seats={seats}
                  live={live}
                  session={session}
                  names={names}
                  tabStop={row.key === stop}
                  hintId={row.key === hintKey ? hintId : undefined}
                  onOpenProfile={onOpenProfile}
                />
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}

/** Focuses the mounted member row nearest `index`: the one now in its
 * place, else the nearest before it. */
function focusMemberNear(list: HTMLElement, index: number): void {
  const buttons = new Map<number, HTMLElement>();
  for (const row of list.querySelectorAll<HTMLElement>("[data-index]")) {
    const button = row.querySelector<HTMLElement>("[data-row-item]");
    if (button) buttons.set(Number(row.dataset.index), button);
  }
  const target = neighbourRow([...buttons.keys()], index);
  if (target !== null) buttons.get(target)?.focus();
}

function memberRowClass(row: MemberListRow<Member>): string {
  if (row.kind === "heading")
    return `member-list-row is-heading${row.first ? " is-first" : ""}`;
  return `member-list-row member-row${row.presence === "x" ? " is-offline" : ""}`;
}

function MemberRow({
  listed,
  server,
  me,
  meUser,
  seats,
  live,
  session,
  names,
  tabStop,
  hintId,
  onOpenProfile,
}: {
  listed: Member;
  server: ServerDetail;
  me: string | undefined;
  meUser: User | null;
  seats: Record<string, VoiceFlags>;
  live: LiveMap;
  session: VoiceSession;
  names: Map<string, string>;
  /** Whether this row holds the list's one Tab stop. */
  tabStop: boolean;
  /** The key hint, on the list's first member. */
  hintId: string | undefined;
  onOpenProfile: (memberId: string) => void;
}) {
  const t = useT(membersCatalog);
  const tr = useT(rolesCatalog);
  const ts = useT(serversCatalog);
  const serverId = server.id;
  const self = listed.user_id === me;
  // The member's own presence, not the group's: do not disturb is in
  // "Online" and still shows its dot.
  const status = usePresenceStore((state) =>
    presenceOf(state.byServer, serverId, listed.user_id),
  );
  // Only moderators get others' ends, and everyone their own (GEL-113).
  const timeout = useActiveTimeout(listed.timeout_until);
  const timeoutMark = timeout
    ? ts("timeout.mark", { time: formatUntil(timeout) })
    : null;
  const owner = listed.role === "owner" || listed.user_id === server.owner_id;
  // Your own row follows your edits without a refetch.
  const member =
    self && meUser
      ? {
          ...listed,
          name: meUser.name,
          username: meUser.username,
          avatar_url: meUser.avatar_url,
          status_text: meUser.status_text,
          status_emoji: meUser.status_emoji,
          accent_color: meUser.accent_color,
          avatar_decoration: meUser.avatar_decoration,
          name_font: meUser.name_font,
          name_color: meUser.name_color,
        }
      : listed;
  // As the viewer sees them here (GEL-313, GEL-91).
  const person = { id: member.user_id, name: member.name };
  const name = useShownPerson()(person).name;
  const menu = usePersonMenu(person, {
    surface: "member-list",
    server: server,
    openProfile: () => onOpenProfile(member.user_id),
  });
  const profileLabel = t(owner ? "row.ownerProfileLabel" : "row.profileLabel", {
    name,
  });
  const style = nameStyle(member, server, {
    offline: status === "x" && !listed.bot,
  });
  const deactivated = listed.deactivated ? t("deactivated") : null;
  const tagLabel = style.tag ? t("tag.label", { tag: style.tag.text }) : null;
  const label = [
    profileLabel,
    listed.bot ? t("bot.label") : null,
    tagLabel,
    deactivated,
    timeoutMark,
  ]
    .filter(Boolean)
    .join(", ");
  const flags = flagsFor(seats, serverId, member.user_id, me, session);
  const statusText = statusLine(member);
  const isLive = isLiveIn(live, member.user_id);
  return (
    <>
      <button
        type="button"
        title={`${label}, @${member.username}`}
        aria-label={label}
        aria-describedby={hintId}
        aria-haspopup="dialog"
        tabIndex={tabStop ? 0 : -1}
        onClick={() => onOpenProfile(member.user_id)}
        className="member-profile-button"
        {...ROW_ITEM}
        {...menu.trigger}
      >
        {listed.bot ? (
          <Avatar
            id={member.user_id}
            name={member.name}
            url={memberPicture(member)}
            size="md"
            className="member-presence-avatar"
          />
        ) : (
          <PresenceAvatar
            id={member.user_id}
            name={member.name}
            url={memberPicture(member)}
            status={status}
            size="md"
            className="member-presence-avatar"
            decoration={member.avatar_decoration}
            accent={member.accent_color}
          />
        )}
        <span className="member-description">
          <strong>
            <StyledName style={style}>{name}</StyledName>
            <BotLabel of={member} />
            {style.tag ? <ServerTagChip tag={style.tag} inside /> : null}
            {owner && (
              <span className="member-owner" title={tr("owner")}>
                <CrownIcon size={14} />
              </span>
            )}
            {timeoutMark ? (
              <span className="member-timeout" title={timeoutMark}>
                <ClockIcon size={14} />
              </span>
            ) : null}
            {self && <small> ({t("row.you")})</small>}
            {deactivated ? <small> ({deactivated})</small> : null}
          </strong>
          {/* The group's heading says who is online; a row repeats only what
            is its own. */}
          {statusText ? (
            <span className="member-status-text" title={statusText}>
              {statusText}
            </span>
          ) : null}
          {isLive ? (
            <small>
              {flags
                ? t("row.liveIn", {
                    channel:
                      names.get(flags.channelId) ?? t("row.aVoiceChannel"),
                  })
                : t("row.live")}
            </small>
          ) : flags ? (
            <small>{names.get(flags.channelId) ?? t("row.inVoice")}</small>
          ) : null}
        </span>
        <span className="member-media-state">
          <VoiceStateIcons
            inVoice={flags !== null}
            muted={flags?.muted ?? false}
            deafened={flags?.deafened ?? false}
            modMuted={flags?.modMuted ?? false}
            modDeafened={flags?.modDeafened ?? false}
            channelName={flags ? names.get(flags.channelId) : undefined}
          />
          {isLive && (
            <LiveIcon
              size={20}
              aria-label={t("row.live")}
              aria-hidden={false}
            />
          )}
        </span>
      </button>
      {menu.menu}
    </>
  );
}

function flagsFor(
  seats: Record<string, VoiceFlags>,
  serverId: string,
  userId: string,
  selfId: string | undefined,
  session: VoiceSession,
): VoiceFlags | null {
  if (
    selfId &&
    userId === selfId &&
    session.status === "joined" &&
    session.serverId === serverId &&
    session.channelId
  ) {
    // What a moderator set comes with the gateway's roster (GEL-145).
    return {
      ...seats[userId],
      channelId: session.channelId,
      muted: session.muted,
      deafened: session.deafened,
    };
  }
  return seats[userId] ?? null;
}
