// Unread state outside the page: the tab title, the favicon and the
// installed app's badge (issues #239, #240, #246). One summary drives all.
// The title also names the place the user is in (GEL-315).
import { useEffect } from "react";
import { create } from "zustand";

import { usePendingRequestCount } from "../friends/queries.ts";
import { useOperatorUnread } from "../operatorMessages/queries.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { outsideBadgeOf, sumBadges } from "./notifyLevel.ts";
import { useMuteClock } from "./notificationSettings.ts";
import { useReadState, useReadingChannel } from "./readState.ts";

export type UnreadMark = {
  /** The number for badges; 0 shows none. */
  count: number;
  /** Something is unread at all, counted or not. */
  any: boolean;
};

/** What is unread, without the conversation being read right now: the
 * number counts mentions and direct messages, `any` also the conversations
 * that only show a dot (notifyLevel.ts `outsideBadgeOf`). Muted ones and
 * those on "Only @mentions" add only their mentions. Without `dot`
 * (the switch `unreadDot`, GEL-204) `any` is what counts. */
export function unreadMark(
  rows: readonly Parameters<typeof outsideBadgeOf>[0][],
  reading: string | null,
  now: number,
  dot = true,
): UnreadMark {
  const badge = sumBadges(rows.map((row) => outsideBadgeOf(row, reading, now)));
  return {
    count: badge.count,
    any: badge.count > 0 || (dot && badge.dot),
  };
}

/** `(3) Gelabber`, `(99+) Gelabber` from 100 on, `• Gelabber` for unread
 * messages without a number, the plain title otherwise. A `place` goes
 * before the app's name: `(3) #allgemein · Server – Gelabber`. */
export function titleWith(place: string | null, mark: UnreadMark): string {
  const base = place ? `${place} – Gelabber` : "Gelabber";
  if (mark.count > 0)
    return `(${mark.count > 99 ? "99+" : mark.count}) ${base}`;
  return mark.any ? `• ${base}` : base;
}

/** The place the shown page names, `null` on pages that name none. */
const usePlace = create<{ place: string | null }>(() => ({ place: null }));

/** Names the shown page in the title while it is mounted: a channel as
 * `#Kanal · Server`, a DM as its person, settings as "Einstellungen". The
 * text follows renames because the page renders with the new name. */
export function usePlaceTitle(place: string | null): void {
  useEffect(() => {
    usePlace.setState({ place });
    return () => usePlace.setState({ place: null });
  }, [place]);
}

/** `#Kanal · Server`, the place of a server's channel. */
export function channelPlace(channel: string, server: string): string {
  return `#${channel} · ${server}`;
}

type BadgeNavigator = {
  setAppBadge?: (count?: number) => Promise<void>;
  clearAppBadge?: () => Promise<void>;
};

/** The installed app's icon (PWA). Browsers without it, or a tab that is not
 * installed, ignore it. */
export function setAppBadge(
  count: number,
  nav: BadgeNavigator | undefined = typeof navigator === "undefined"
    ? undefined
    : (navigator as BadgeNavigator),
): void {
  try {
    const done = count > 0 ? nav?.setAppBadge?.(count) : nav?.clearAppBadge?.();
    done?.catch(() => {});
  } catch {
    // Not allowed here (an insecure origin, a sandboxed frame).
  }
}

let originalIcon: string | null = null;
let dottedIcon: Promise<string | null> | null = null;
let iconWanted = false;

function iconLink(): HTMLLinkElement | null {
  return document.querySelector<HTMLLinkElement>('link[rel="icon"]');
}

/** The favicon with a red dot in its corner, drawn once. */
function drawDotted(source: string): Promise<string | null> {
  return new Promise((resolve) => {
    const image = new Image();
    image.onload = () => {
      try {
        const size = 64;
        const canvas = document.createElement("canvas");
        canvas.width = canvas.height = size;
        const context = canvas.getContext("2d");
        if (!context) return resolve(null);
        context.drawImage(image, 0, 0, size, size);
        const radius = size * 0.24;
        const centre = size - radius - 2;
        // A clear ring sets the dot off from the icon.
        context.globalCompositeOperation = "destination-out";
        context.beginPath();
        context.arc(centre, centre, radius + 3, 0, Math.PI * 2);
        context.fill();
        context.globalCompositeOperation = "source-over";
        context.fillStyle = "#e5484d";
        context.beginPath();
        context.arc(centre, centre, radius, 0, Math.PI * 2);
        context.fill();
        resolve(canvas.toDataURL("image/png"));
      } catch {
        resolve(null);
      }
    };
    image.onerror = () => resolve(null);
    image.src = source;
  });
}

function showIconDot(on: boolean): void {
  const link = iconLink();
  if (!link) return;
  iconWanted = on;
  originalIcon ??= link.getAttribute("href");
  if (!on) {
    if (originalIcon) link.setAttribute("href", originalIcon);
    return;
  }
  if (!originalIcon) return;
  dottedIcon ??= drawDotted(originalIcon);
  void dottedIcon.then((dotted) => {
    // Read in the meantime: the plain icon stays.
    if (dotted && iconWanted) iconLink()?.setAttribute("href", dotted);
  });
}

function showMark(mark: UnreadMark): void {
  showIconDot(mark.any);
  setAppBadge(mark.count);
}

/** Mounted once per signed-in account; signing out clears everything. */
export function useUnreadIndicators(): void {
  const reading = useReadingChannel();
  const now = useMuteClock();
  const { data } = useReadState();
  const dot = useMediaSettings((settings) => settings.unreadDot);
  const place = usePlace((state) => state.place);
  const mark = unreadMark(data ?? [], reading, now, dot);
  // Unread official messages count as direct messages (GEL-191), and so
  // do the requests that wait for an answer (GEL-242).
  const waiting = useOperatorUnread() + usePendingRequestCount();
  const count = mark.count + waiting;
  const any = mark.any || waiting > 0;
  useEffect(() => {
    document.title = titleWith(place, { count, any });
  }, [place, count, any]);
  useEffect(() => {
    showMark({ count, any });
  }, [count, any]);
  useEffect(
    () => () => {
      document.title = titleWith(null, { count: 0, any: false });
      showMark({ count: 0, any: false });
    },
    [],
  );
}
