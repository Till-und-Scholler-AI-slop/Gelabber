// The workspace's keyboard shortcuts (shellShortcuts.ts), listening on the
// whole page while the workspace is open.

import { useNavigate } from "@tanstack/react-router";
import { useEffect, useRef } from "react";

import { useUserId } from "../auth/scope.ts";
import { useDms } from "../dms/queries.ts";
import { isDmTopic } from "../messages/notify.ts";
import { unreadKind } from "../messages/notifyLevel.ts";
import { useBadges } from "../messages/useBadge.ts";
import {
  lastChannelsFor,
  railChannel,
  useLastChannel,
} from "../servers/lastChannel.ts";
import { isPendingId, useServer, useServers } from "../servers/queries.ts";
import { useVoiceRoster } from "../voice/roster.ts";
import { useSettingsEntry } from "../pages/lastSettingsArea.ts";
import { useVoice } from "../voice/voiceStore.ts";
import { forwardTypingToComposer, openComposerTool } from "./composerFocus.ts";
import { CHANNEL_LIST_TOGGLE_ID } from "./SidebarEdge.tsx";
import { toggleSidePanel } from "./sidePanel.ts";
import { matchesMediaQuery } from "./useMediaQuery.ts";
import { usePersonalRows } from "./voiceRows.ts";
import {
  NAVIGATION_BREAKPOINT,
  sidebarLayout,
  toggleChannelList,
} from "./sidebarLayout.ts";
import {
  nextUnread,
  shellShortcut,
  stepIndex,
  type ShellShortcut,
} from "./shellShortcuts.ts";
import { useListedChannelId } from "../forums/queries.ts";

function modalOpen(): boolean {
  try {
    return document.querySelector("dialog:modal") !== null;
  } catch {
    return false;
  }
}

/**
 * Strg+Alt+S folds the channel list on wide screens. Phones and narrow
 * windows keep their drawer, and Kino has no channel list to fold. Focus
 * inside the list moves to its button before the list goes, so it does
 * not fall back to the page.
 */
export function foldChannelList(): void {
  const narrow = matchesMediaQuery(`(max-width: ${NAVIGATION_BREAKPOINT}px)`);
  if (narrow || document.documentElement.hasAttribute("data-kino")) return;
  const folding = !sidebarLayout().collapsed;
  const list = document.querySelector(".workspace-navigation");
  if (folding && list?.contains(document.activeElement))
    document
      .getElementById(CHANNEL_LIST_TOGGLE_ID)
      ?.focus({ preventScroll: true });
  toggleChannelList();
}

/**
 * A shortcut runs only when nothing else used its keys first, such as a
 * field that handles Alt+↑ itself. Such a listener may have been added
 * after this one, so the decision waits until the key has passed every
 * listener: one more listener, added while the event is on its way down,
 * runs last on its way back up.
 */
function listenLast(
  onShortcut: (shortcut: ShellShortcut, event: KeyboardEvent) => void,
): () => void {
  const onCapture = (event: KeyboardEvent) => {
    if (event.repeat || event.isComposing) return;
    const shortcut = shellShortcut(event);
    if (!shortcut) return;
    const late = (bubbled: KeyboardEvent) => {
      window.removeEventListener("keydown", late);
      if (bubbled !== event || event.defaultPrevented || modalOpen()) return;
      event.preventDefault();
      onShortcut(shortcut, event);
    };
    window.addEventListener("keydown", late);
  };
  window.addEventListener("keydown", onCapture, true);
  return () => window.removeEventListener("keydown", onCapture, true);
}

export function useShellShortcuts({
  serverId,
  channelId,
  dms: onDms,
  onSwitcher,
  onInbox,
  onHelp,
}: {
  serverId: string | undefined;
  channelId: string | undefined;
  /** The direct messages are open. */
  dms: boolean;
  onSwitcher: () => void;
  /** Strg/⌘+I: open or close the inbox (GEL-221). */
  onInbox: () => void;
  onHelp: () => void;
}) {
  const navigate = useNavigate();
  const userId = useUserId();
  const { data: servers } = useServers();
  const { data: server } = useServer(serverId);
  // As the list shows them; a folded category's are among them.
  const listedId = useListedChannelId(server, channelId);
  const { rows: listed } = usePersonalRows(server, listedId);
  const { data: dms } = useDms();
  const badges = useBadges();
  const byUser = useLastChannel((s) => s.byUser);
  const settingsEntry = useSettingsEntry();

  const run = (shortcut: ShellShortcut) => {
    if (shortcut.kind === "switcher") return onSwitcher();
    if (shortcut.kind === "inbox") return onInbox();
    if (shortcut.kind === "help") return onHelp();
    if (shortcut.kind === "channels") return foldChannelList();
    if (shortcut.kind === "members") return toggleSidePanel();
    if (
      shortcut.kind === "emoji" ||
      shortcut.kind === "gif" ||
      shortcut.kind === "attach"
    )
      return openComposerTool(shortcut.kind);
    if (shortcut.kind === "settings")
      return void navigate({
        to: "/settings/$area",
        params: { area: settingsEntry },
      });
    if (shortcut.kind === "call") {
      const { status, serverId: server, channelId } = useVoice.getState();
      if (status !== "joined" || !server || !channelId) return;
      return void (isDmTopic(server, channelId)
        ? // A call in a direct message or a group (GEL-322).
          navigate({ to: "/d/$channelId", params: { channelId } })
        : navigate({
            to: "/s/$serverId/c/$channelId",
            params: { serverId: server, channelId },
          }));
    }
    if (shortcut.kind === "server") {
      const list = servers ?? [];
      const at = stepIndex(
        list.length,
        list.findIndex((row) => row.id === serverId),
        shortcut.step,
      );
      const next = at === null ? undefined : list[at];
      if (!next) return;
      const target = railChannel(
        lastChannelsFor(byUser, userId)[next.id],
        Object.keys(useVoiceRoster.getState().byServer[next.id] ?? {}).length >
          0,
      );
      void (target
        ? navigate({
            to: "/s/$serverId/c/$channelId",
            params: { serverId: next.id, channelId: target },
          })
        : navigate({ to: "/s/$serverId", params: { serverId: next.id } }));
      return;
    }
    // Channels of the server open, or the direct messages.
    const ids = server
      ? listed
          .flatMap((row) => (row.kind === "channel" ? [row.channel.id] : []))
          .filter((id) => !isPendingId(id))
      : onDms
        ? (dms ?? []).map((dm) => dm.id)
        : [];
    const index = listedId ? ids.indexOf(listedId) : -1;
    const at =
      shortcut.kind === "channel"
        ? stepIndex(ids.length, index, shortcut.step)
        : nextUnread(
            ids.map((id) => {
              const badge = badges.get(id);
              const kind = badge ? unreadKind(badge) : null;
              return shortcut.kind === "mention"
                ? kind === "mention"
                : kind !== null;
            }),
            index,
            shortcut.step,
          );
    const next = at === null ? undefined : ids[at];
    if (!next) return;
    void (server
      ? navigate({
          to: "/s/$serverId/c/$channelId",
          params: { serverId: server.id, channelId: next },
        })
      : navigate({ to: "/d/$channelId", params: { channelId: next } }));
  };
  const latest = useRef(run);
  useEffect(() => {
    latest.current = run;
  });
  useEffect(() => listenLast((shortcut) => latest.current(shortcut)), []);
  useEffect(forwardTypingToComposer, []);
}
