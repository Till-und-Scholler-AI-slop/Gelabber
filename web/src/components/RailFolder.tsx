// A folder of servers on the rail (GEL-192): its tile, which opens and
// closes it in place, and its tooltip. Its servers' tiles are the list's
// (ServerRail.tsx).

import { useId, useMemo, type CSSProperties } from "react";

import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { formatList } from "../i18n/format.ts";
import { UnreadBadge } from "../messages/UnreadBadge.tsx";
import { useBadge } from "../messages/useBadge.ts";
import { folderLabel, type RailGroup } from "../servers/railLayout.ts";
import { useVoice } from "../voice/session.ts";
import { FolderIcon, SpeakerIcon } from "./Icons.tsx";
import { RowMenu } from "./RowMenu.tsx";
import { ServerIconFace } from "./ServerIcon.tsx";
import { folderTint, tileInitials, tileTint } from "./initials.ts";
import type { TileOrder } from "./railOrder.ts";
import { ROW_ITEM } from "./rowKeys.ts";
import { folderEntries, type FolderMenuActions } from "./rowMenuEntries.ts";
import { useRowMenu } from "./rowMenuTrigger.ts";

function useServerIds({ servers }: RailGroup): ReadonlySet<string> {
  return useMemo(() => new Set(servers.map(({ id }) => id)), [servers]);
}

export function FolderTile({
  group,
  activeId,
  tabStop,
  onToggle,
  onTip,
  onTipEnd,
  order,
  menuActions,
}: {
  group: RailGroup;
  activeId: string | undefined;
  tabStop: boolean;
  onToggle: () => void;
  onTip: (element: HTMLElement, keyboard: boolean) => void;
  onTipEnd: () => void;
  order: TileOrder;
  menuActions: Omit<FolderMenuActions, "moves" | "color">;
}) {
  const t = useT(shell);
  const unreadId = useId();
  const aboutId = useId();
  const { folder, servers, open } = group;
  const serverIds = useServerIds(group);
  const badge = useBadge({ serverIds });
  const label = folderLabel(folder, servers);
  // Open, its servers' own tiles show these.
  const unread = !open && (badge.count > 0 || badge.dot);
  const active = !open && activeId !== undefined && serverIds.has(activeId);
  const calling =
    useVoice((s) => s.channelId !== null && serverIds.has(s.serverId ?? "")) &&
    !open;
  const menu = useRowMenu(onTipEnd);
  const { onPointerLeave: endHold, ...trigger } = menu.trigger;
  return (
    <>
      <button
        type="button"
        aria-label={label}
        aria-expanded={open}
        aria-describedby={open ? aboutId : `${unreadId} ${aboutId}`}
        aria-current={active || undefined}
        tabIndex={tabStop ? 0 : -1}
        className={[
          "server-tile server-folder-tile",
          open ? "is-open" : "",
          active ? "is-active" : "",
          unread ? "is-unread" : "",
          order.dragged ? "is-dragged" : "",
          order.target ? "is-target" : "",
        ].join(" ")}
        style={folderTint(folder)}
        onPointerEnter={(event) => {
          if (event.pointerType === "mouse") onTip(event.currentTarget, false);
        }}
        onPointerLeave={() => {
          onTipEnd();
          endHold?.();
        }}
        onFocus={(event) => {
          if (event.currentTarget.matches(":focus-visible"))
            onTip(event.currentTarget, true);
        }}
        onBlur={onTipEnd}
        onClick={() => {
          onTipEnd();
          onToggle();
        }}
        {...trigger}
        onKeyDown={(event) => {
          if (!order.onKey(event)) trigger.onKeyDown(event);
        }}
        onPointerDown={(event) => {
          order.onPointerDown(event);
          trigger.onPointerDown?.(event);
        }}
        draggable
        onDragStart={(event) => {
          onTipEnd();
          order.onDragStart(event);
        }}
        onDragEnd={order.onDragEnd}
        {...ROW_ITEM}
      >
        {open ? (
          <FolderIcon size={22} />
        ) : (
          <span className="server-folder-grid" aria-hidden="true">
            {servers.slice(0, 4).map((server) => (
              <span
                key={server.id}
                className="server-folder-face"
                style={
                  { "--server-tile": tileTint(server.id) } as CSSProperties
                }
              >
                <ServerIconFace
                  url={server.icon_url}
                  fallback={Array.from(tileInitials(server.name))[0]}
                />
              </span>
            ))}
          </span>
        )}
        {calling ? (
          <span
            className="server-tile-call is-own"
            data-call="own"
            aria-hidden="true"
          >
            <SpeakerIcon size={13} />
          </span>
        ) : null}
        {active && unread ? (
          <span className="server-tile-news" aria-hidden="true" />
        ) : null}
        {open ? null : (
          <UnreadBadge
            id={unreadId}
            serverIds={serverIds}
            rail
            showDot={false}
          />
        )}
        <span id={aboutId} className="sr-only">
          {[
            t("railFolder.about", { count: servers.length }),
            ...(calling ? [t("rail.ownLabel")] : []),
          ].join(". ")}
        </span>
      </button>
      {menu.open ? (
        <RowMenu
          open
          onClose={menu.close}
          anchor={menu.anchor}
          label={label}
          entries={folderEntries({
            ...menuActions,
            moves: order.moves,
            color: folder.color,
          })}
        />
      ) : null}
    </>
  );
}

export function FolderTip({
  group,
  top,
  left,
}: {
  group: RailGroup;
  top: number;
  left: number;
}) {
  const t = useT(shell);
  const badge = useBadge({ serverIds: useServerIds(group) });
  const { folder, servers } = group;
  const summary =
    badge.count > 99
      ? t("rail.mentionsOver99")
      : badge.count > 0
        ? t("rail.mentions", { count: badge.count })
        : badge.dot
          ? t("rail.unread")
          : null;
  return (
    <div className="server-tile-tip" aria-hidden="true" style={{ top, left }}>
      <strong>{folderLabel(folder, servers)}</strong>
      {folder.name ? (
        <span>{formatList(servers.map((server) => server.name))}</span>
      ) : null}
      {summary ? <span>{summary}</span> : null}
    </div>
  );
}
