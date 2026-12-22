// Leaving a server from its menu (the server menu, the server tile's menu):
// the same question as the danger zone of its settings, and home only when
// the page open belongs to the server left.

import { useRouter } from "@tanstack/react-router";

import { useUserId } from "../auth/scope.ts";
import { confirmAction, type ConfirmRequest } from "../components/confirm.ts";
import { translate } from "../i18n/catalog.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { useLastChannel } from "./lastChannel.ts";
import { useLeaveServer } from "./queries.ts";

/** Whether `pathname` is a page of the server. */
export function inServer(pathname: string, serverId: string): boolean {
  const base = `/s/${serverId}`;
  return pathname === base || pathname.startsWith(`${base}/`);
}

/** Asks, leaves, and goes home when the server left is the one open.
 * Resolves false when declined. */
export async function confirmAndLeave(
  server: { id: string; name: string },
  deps: {
    confirm: (request: ConfirmRequest) => Promise<boolean>;
    leave: (id: string) => void;
    pathname: string;
    goHome: () => void;
  },
): Promise<boolean> {
  const ok = await deps.confirm({
    title: translate(serverSettings, "danger.leaveTitle", {
      name: server.name,
    }),
    confirmLabel: translate(serverSettings, "danger.leaveConfirm"),
  });
  if (!ok) return false;
  deps.leave(server.id);
  // Optimistic: the server is already gone from the rail. Another server's
  // page stays open.
  if (inServer(deps.pathname, server.id)) deps.goHome();
  return true;
}

/** Leaving as the menus do it: asks, leaves, and goes home from the
 * server's own pages, forgetting its last channel. */
export function useLeaveFromMenu(): (server: {
  id: string;
  name: string;
}) => Promise<boolean> {
  const router = useRouter();
  const userId = useUserId();
  const forget = useLastChannel((s) => s.forget);
  const leave = useLeaveServer();
  return (server) =>
    confirmAndLeave(server, {
      confirm: confirmAction,
      leave: (id) => leave.mutate(id),
      // Where the user is when they answer, not when the menu opened.
      get pathname() {
        return router.state.location.pathname;
      },
      goHome: () => {
        forget(userId, server.id);
        void router.navigate({ to: "/", replace: true, ignoreBlocker: true });
      },
    });
}
