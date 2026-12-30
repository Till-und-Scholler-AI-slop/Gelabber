// A server's menu, the same from its name over the channels and from its tile
// on the rail, and the dialogs it opens.

import { useNavigate } from "@tanstack/react-router";
import {
  useEffect,
  useState,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";

import { useUserId } from "../auth/scope.ts";
import { useOpenJoinRequests } from "../discover/queries.ts";
import { EventDialog } from "../events/EventDialog.tsx";
import { serverSettingsHash } from "../pages/serverSettingsPages.ts";
import { useFlagCount } from "../reports/queries.ts";
import { openReport } from "../reports/reportTarget.ts";
import { activeJoinsPause, PauseJoinsDialog } from "../servers/JoinsPause.tsx";
import { useLeaveFromMenu } from "../servers/leave.ts";
import { changeListOptions, useListOptions } from "../servers/listOptions.ts";
import { can, mayPauseJoins } from "../servers/permissions.ts";
import { usePreview } from "../servers/preview.ts";
import { useResumeJoins, useServer } from "../servers/queries.ts";
import { RoleChoiceDialog } from "../servers/RoleChoice.tsx";
import { selfAssignableRoles } from "../servers/roles.ts";
import { openRules } from "../servers/rulesState.ts";
import type { Server, ServerDetail } from "../servers/types.ts";
import { InviteDialog } from "./InviteDialog.tsx";
import { useNavigationDrawer } from "./navigationDrawer.ts";
import { RowMenu, useNotificationEntries } from "./RowMenu.tsx";
import { serverEntries, type ServerRailActions } from "./rowMenuEntries.ts";
import { CategoryDialog, ChannelDialog } from "./ServerDialogs.tsx";
import { ServerProfileDialog } from "./ServerProfileDialog.tsx";
import type { PopoverPlacement } from "./ui/Popover.tsx";

/** What the menu asks for in a dialog. */
type ServerAsk =
  "invite" | "channel" | "category" | "event" | "profile" | "roles" | "pause";

export type ServerDialogs = {
  show: (ask: ServerAsk) => void;
  /** To render outside the phone's drawer, which closes as one opens. */
  dialogs: ReactElement | null;
};

/** The dialogs of `server`'s menu, which outlast the menu. `categoryId`: the
 * category a new channel goes into. */
export function useServerDialogs(
  server: Pick<Server, "id" | "blocked">,
  categoryId: string | null = null,
): ServerDialogs {
  const [asked, setAsked] = useState<{
    ask: ServerAsk;
    open: boolean;
    turn: number;
  } | null>(null);
  const detail = useServer(asked ? server.id : undefined).data;
  const onClose = () => setAsked((was) => was && { ...was, open: false });
  return {
    show: (ask) =>
      setAsked((was) => ({ ask, open: true, turn: (was?.turn ?? 0) + 1 })),
    dialogs:
      asked && detail
        ? createPortal(
            <AskedDialog
              ask={asked.ask}
              open={asked.open}
              turn={asked.turn}
              server={detail}
              categoryId={categoryId}
              onClose={onClose}
            />,
            document.body,
          )
        : null,
  };
}

function AskedDialog({
  ask,
  open,
  turn,
  server,
  categoryId,
  onClose,
}: {
  ask: ServerAsk;
  open: boolean;
  turn: number;
  server: ServerDetail;
  categoryId: string | null;
  onClose: () => void;
}) {
  // Mounted closed and opened next, as each expects.
  const [ready, setReady] = useState(0);
  useEffect(() => {
    const frame = requestAnimationFrame(() => setReady(turn));
    return () => cancelAnimationFrame(frame);
  }, [turn]);
  const props = { server, open: open && ready === turn, onClose };
  switch (ask) {
    case "invite":
      return <InviteDialog {...props} />;
    case "channel":
      return (
        <ChannelDialog
          server={server}
          state={props.open ? { mode: "create", categoryId } : null}
          onClose={onClose}
        />
      );
    case "category":
      return (
        <CategoryDialog
          server={server}
          state={props.open ? { mode: "create" } : null}
          onClose={onClose}
        />
      );
    case "event":
      return <EventDialog key={turn} {...props} event={null} />;
    case "profile":
      return <ServerProfileDialog {...props} />;
    case "roles":
      return <RoleChoiceDialog {...props} />;
    case "pause":
      return (
        <PauseJoinsDialog
          serverId={server.id}
          open={props.open}
          onClose={onClose}
        />
      );
  }
}

export function ServerMenu({
  server,
  anchor,
  open = true,
  onClose,
  onAsk,
  rail = null,
  intro,
  placement,
}: {
  server: Server;
  anchor: RefObject<HTMLElement | null>;
  open?: boolean;
  onClose: () => void;
  /** `useServerDialogs`'s `show`. */
  onAsk: (ask: ServerAsk) => void;
  /** Its places on the rail; absent away from it. */
  rail?: ServerRailActions | null;
  intro?: ReactNode;
  placement?: PopoverPlacement;
}) {
  const userId = useUserId();
  const navigate = useNavigate();
  const { closeFirst } = useNavigationDrawer();
  // A blocked server answers nothing.
  const detail = useServer(server.blocked ? undefined : server.id).data;
  const options = useListOptions(userId, server.id);
  const requests = useOpenJoinRequests(server);
  const flags = useFlagCount(server);
  const preview = usePreview(server.id) !== null;
  const resume = useResumeJoins(server.id);
  const leave = useLeaveFromMenu();
  const notifications = useNotificationEntries({
    scope: "server",
    id: server.id,
    name: server.name,
  });
  const owner = server.role === "owner";
  const paused = !preview && activeJoinsPause(server.joins_pause) !== null;
  const ask = (what: ServerAsk) => () => closeFirst(() => onAsk(what));
  const settings = (hash?: string) =>
    void navigate({
      to: "/s/$serverId/settings",
      params: { serverId: server.id },
      ...(hash ? { hash } : {}),
    });
  return (
    <RowMenu
      open={open}
      onClose={onClose}
      anchor={anchor}
      label={server.name}
      intro={intro}
      placement={placement}
      entries={serverEntries(
        {
          owner,
          invites: can(server, "create_invites"),
          creates: detail !== undefined && can(server, "manage_channels"),
          events:
            detail?.channels.some((channel) => channel.kind === "voice") ??
            false,
          settings: can(server, "manage_server"),
          preview,
          hideMuted: options.hideMuted,
          avatarsOnly: options.avatarsOnly,
          chooses:
            detail !== undefined &&
            !owner &&
            !preview &&
            selfAssignableRoles(detail).length > 0,
          rules: Boolean(detail?.rules),
          requests,
          flags,
          paused,
          pauses: mayPauseJoins(server) && !preview,
        },
        {
          invite: ask("invite"),
          createChannel: ask("channel"),
          createCategory: ask("category"),
          createEvent: ask("event"),
          toggle: (option) =>
            changeListOptions(userId, server.id, (now) => ({
              [option]: !now[option],
            })),
          editProfile: ask("profile"),
          chooseRoles: ask("roles"),
          showRules: () => closeFirst(() => openRules(server.id)),
          openSettings: () => settings(),
          openRequests: () => settings(serverSettingsHash("offen")),
          openFlags: () => settings(serverSettingsHash("offen")),
          pauseJoins: ask("pause"),
          resumeJoins: () => resume.mutate(),
          report: () =>
            closeFirst(() =>
              openReport({ kind: "server", id: server.id, name: server.name }),
            ),
          leave: () => closeFirst(() => void leave(server)),
        },
        notifications,
        rail,
      )}
    />
  );
}
