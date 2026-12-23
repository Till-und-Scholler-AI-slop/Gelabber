// Which server, category or conversation the notification dialog is open for.
import { create } from "zustand";

import type { NotificationScope } from "../messages/notificationSettings.ts";

export type NotificationTarget = {
  scope: NotificationScope;
  id: string;
  /** "#allgemein", a server's, a category's or a person's name. */
  name: string;
  /** A server channel or a category: inherits from this server. */
  serverId?: string;
  dm?: boolean;
  /** All direct messages (the rail's home tile): only "mark as read". */
  allDms?: boolean;
  /** A voice channel: its notifications are those of its chat (GEL-211),
   * and the menu says so, apart from the call's microphone mute. */
  voiceChat?: boolean;
  /** A forum (GEL-272): marking it read reads its followed posts. */
  forum?: boolean;
};

export const useNotificationTarget = create<{
  target: NotificationTarget | null;
}>(() => ({
  target: null,
}));

export function openNotificationSettings(target: NotificationTarget): void {
  useNotificationTarget.setState({ target });
}

/** Minutes left of a running mute, so a level change keeps its end. */
export function minutesUntil(until: string, now: number): number {
  return Math.max(1, Math.ceil((Date.parse(until) - now) / 60_000));
}
