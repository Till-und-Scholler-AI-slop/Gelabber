// The rows of server settings › Mitglieder. A big server's list is virtual:
// only the rows near the view are in the page, as in the member list beside
// a channel (MemberPanel).

import {
  defaultRangeExtractor,
  useVirtualizer,
  type Range,
} from "@tanstack/react-virtual";
import {
  Fragment,
  memo,
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { flushSync } from "react-dom";

import { Avatar } from "../components/Avatar.tsx";
import { BotLabel } from "../components/BotLabel.tsx";
import { MemberActionsMenu } from "../components/MemberActions.tsx";
import { MemberRolePicker, RoleChips } from "../components/MemberRoles.tsx";
import { formatFull } from "../components/messageTime.ts";
import { PresenceAvatar } from "../components/PresenceAvatar.tsx";
import { latePicture } from "../components/latePicture.ts";
import { Badge } from "../components/ui/Badge.tsx";
import { useTooltip } from "../components/ui/Tooltip.tsx";
import { useT } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { formatDate } from "../i18n/format.ts";
import { memberPicture } from "../people/displayName.ts";
import { can } from "../servers/permissions.ts";
import type { Member, MemberJoin, ServerDetail } from "../servers/types.ts";
import { presenceOf, usePresenceStore } from "../ws/live.ts";

/** Up to this many members every row is in the page, so the browser's own
 * search finds them all; the page then opens in about half a second. */
const ALL_ROWS_MAX = 500;

/** `min-height` of `.server-settings-row`: a row whose controls fit beside
 * the name. Rows that wrap are measured once they are drawn. */
const ROW_HEIGHT = 56;

type RowsProps = {
  members: readonly Member[];
  children: (member: Member, lazyPicture: boolean) => ReactNode;
};

/** The list of `members`, each row drawn by `children`. `total` is the
 * server's member count: searching does not change the kind of list. */
export function MemberRows({
  total,
  ...rows
}: RowsProps & {
  total: number;
}) {
  if (total > ALL_ROWS_MAX) return <VirtualRows {...rows} />;
  return (
    <ul className="server-settings-list">
      {rows.members.map((member, index) => (
        <li key={member.user_id} className="server-settings-row">
          {rows.children(member, latePicture(index))}
        </li>
      ))}
    </ul>
  );
}

function VirtualRows({ members, children }: RowsProps) {
  const list = useRef<HTMLUListElement>(null);
  // Where the list starts in the scrolled page, below the other sections.
  const [top, setTop] = useState(0);
  // The member whose row, or a menu or dialog of it, had the focus last.
  const [focused, setFocused] = useState<string | null>(null);
  const kept =
    focused === null
      ? -1
      : members.findIndex((member) => member.user_id === focused);
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer<Element, HTMLLIElement>({
    count: members.length,
    getScrollElement: () => scrollerOf(list.current),
    estimateSize: () => ROW_HEIGHT,
    getItemKey: useCallback(
      (index: number) => members[index]?.user_id ?? index,
      [members],
    ),
    scrollMargin: top,
    overscan: 10,
    rangeExtractor: (range) => drawnRows(range, kept),
    // The first rows render before the page is measured.
    initialRect: { width: 0, height: 600 },
  });

  // Sections above load and change height at any time. Down to the list's
  // start the browser keeps the view in place then. Past it the virtualizer
  // does, for the rows it measures, and `measure` for the sections: the
  // browser doing so too would move the page twice.
  useLayoutEffect(() => {
    const scroller = scrollerOf(list.current);
    if (!scroller) return;
    let start = 0;
    let moved = false;
    const measure = () => {
      if (!list.current) return;
      const now =
        list.current.getBoundingClientRect().top -
        scroller.getBoundingClientRect().top +
        scroller.scrollTop;
      const shift = now - start;
      if (Math.abs(shift) >= 1) {
        start = now;
        moved = scroller.style.overflowAnchor === "none";
        if (moved) scroller.scrollTop += shift;
        else setTop(start);
      } else if (moved) {
        // Together with the new position, else other rows show for a frame.
        moved = false;
        flushSync(() => setTop(start));
      }
      scroller.style.overflowAnchor = scroller.scrollTop > start ? "none" : "";
    };
    measure();
    const resized = new ResizeObserver(measure);
    for (const content of scroller.children) resized.observe(content);
    // Before the virtualizer's listener draws other rows.
    const first = { capture: true, passive: true };
    scroller.addEventListener("scroll", measure, first);
    return () => {
      resized.disconnect();
      scroller.removeEventListener("scroll", measure, first);
      scroller.style.overflowAnchor = "";
    };
  }, []);

  const items = virtualizer.getVirtualItems();
  let end = top;
  return (
    <div className="server-settings-rows">
      <div aria-hidden="true" style={{ height: virtualizer.getTotalSize() }} />
      <ul ref={list} className="server-settings-list">
        {items.map((item) => {
          const member = members[item.index];
          if (!member) return null;
          const gap = item.start - end;
          end = item.end;
          return (
            <Fragment key={item.key}>
              {gap > 0 ? <Gap height={gap} /> : null}
              <li
                ref={virtualizer.measureElement}
                data-index={item.index}
                className="server-settings-row"
                aria-setsize={members.length}
                aria-posinset={item.index + 1}
                onFocus={() => setFocused(member.user_id)}
              >
                {/* A virtual row is near the view as it is. */}
                {children(member, false)}
              </li>
            </Fragment>
          );
        })}
      </ul>
    </div>
  );
}

/** The rows not drawn between two that are. */
function Gap({ height }: { height: number }) {
  return <li aria-hidden="true" style={{ height }} />;
}

const scrollerOf = (list: HTMLElement | null) =>
  list?.closest<HTMLElement>(".settings-scroll") ?? null;

/**
 * The rows near the view, and those Tab can reach next: the first and the
 * last, for coming from outside the list, and the focused row with its
 * neighbours. The focused row also holds its open menu or dialog.
 */
function drawnRows(range: Range, focused: number): number[] {
  const rows = new Set(defaultRangeExtractor(range));
  rows.add(0).add(range.count - 1);
  if (focused >= 0)
    for (const index of [focused - 1, focused, focused + 1])
      if (index >= 0 && index < range.count) rows.add(index);
  return [...rows].sort((a, b) => a - b);
}

const VIA_LABEL = {
  directory: "members.viaDirectory",
  request: "members.viaRequest",
  created: "members.viaCreated",
} as const;

export const MemberRow = memo(function MemberRow({
  server,
  member,
  join,
  flagged,
  selection,
  selected,
  lazyPicture,
  onToggle,
  onManageRoles,
}: {
  server: ServerDetail;
  member: Member;
  /** How they joined, see `JoinedLine`. */
  join: MemberJoin | null | undefined;
  flagged: boolean;
  /** The checkbox: none in the list, no right over this member, or whether
   * one more can be selected. */
  selection: "none" | "locked" | "full" | "open";
  selected: boolean;
  lazyPicture: boolean;
  onToggle: (userId: string) => void;
  onManageRoles: () => void;
}) {
  const t = useT(serverSettings);
  const status = usePresenceStore((s) =>
    presenceOf(s.byServer, server.id, member.user_id),
  );
  return (
    <>
      {selection !== "none" ? (
        <span className="server-settings-row__check">
          {selection !== "locked" ? (
            <input
              type="checkbox"
              className="ui-check"
              aria-label={t("members.select", { name: member.name })}
              checked={selected}
              disabled={!selected && selection === "full"}
              onChange={() => onToggle(member.user_id)}
            />
          ) : null}
        </span>
      ) : null}
      {member.bot ? (
        <Avatar
          id={member.user_id}
          name={member.name}
          url={memberPicture(member)}
          lazy={lazyPicture}
        />
      ) : (
        <PresenceAvatar
          id={member.user_id}
          name={member.name}
          url={memberPicture(member)}
          status={status}
          lazy={lazyPicture}
        />
      )}
      <div className="server-settings-row__main">
        <span className="server-settings-row__name">
          {member.name}
          <BotLabel of={member} />
        </span>
        <JoinedLine member={member} join={join} />
      </div>
      {flagged ? <Badge tone="warning">{t("members.flagged")}</Badge> : null}
      {member.role === "owner" ? (
        <Badge>{t("members.owner")}</Badge>
      ) : (
        <span className="server-settings-row__roles">
          <RoleChips server={server} roleIds={member.role_ids} />
          {can(server, "manage_server") ? (
            <MemberRolePicker
              server={server}
              member={member}
              onManage={onManageRoles}
            />
          ) : null}
        </span>
      )}
      <MemberActionsMenu
        server={server}
        member={member}
        fallback={
          // Keeps the column of the "…", so the badge and chips
          // line up.
          can(server, "moderate_members") ? (
            <span className="server-settings-row__menu-slot" aria-hidden />
          ) : null
        }
      />
    </>
  );
});

/**
 * "Beigetreten am 03.05.2026", the exact time on hover and keyboard focus,
 * and for moderators how: `join` is the member's entry, `null` for one
 * who joined before sources were kept, `undefined` without the list.
 */
function JoinedLine({
  member,
  join,
}: {
  member: Member;
  join: MemberJoin | null | undefined;
}) {
  const t = useT(serverSettings);
  const source =
    join === undefined
      ? null
      : join === null
        ? t("members.viaUnknown")
        : join.via === "invite"
          ? join.invited_by
            ? t("members.viaInviteBy", {
                code: join.invite_code,
                name: join.invited_by.name,
              })
            : t("members.viaInvite", { code: join.invite_code })
          : t(VIA_LABEL[join.via]);
  const at = formatFull(member.joined_at);
  const tip = useTooltip({ label: source ? `${at}, ${source}` : at });
  return (
    <span className="settings-hint">
      <time
        dateTime={member.joined_at}
        tabIndex={0}
        className="server-settings-joined"
        {...tip.trigger}
      >
        {t("members.joined", {
          date: formatDate(member.joined_at, { dateStyle: "medium" }),
        })}
      </time>
      {tip.tooltip}
    </span>
  );
}
