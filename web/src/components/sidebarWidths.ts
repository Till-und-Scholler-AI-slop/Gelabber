// The sidebars' widths as the page gets them (GEL-34): the chosen ones,
// fitted to the window, and written where the stylesheets read them.

import { useEffect, useSyncExternalStore } from "react";

import {
  MEMBERS_BREAKPOINT,
  MEMBERS_DEFAULT,
  NAVIGATION_BREAKPOINT,
  RAIL_WIDTH,
  SIDEBAR_DEFAULT,
  SIDEBAR_DEFAULT_COARSE,
  fitWidths,
  useSidebarLayout,
  type Fitted,
} from "./sidebarLayout.ts";
import { useDrawnScale } from "../interface/drawnScale.ts";
import { scaleFactor } from "../interface/preferences.ts";
import { useMediaQuery } from "./useMediaQuery.ts";

function subscribeResize(onChange: () => void) {
  window.addEventListener("resize", onChange);
  return () => window.removeEventListener("resize", onChange);
}

/** The window's width in the page's pixels, which the text size enlarges. */
function useViewportWidth(): number {
  const factor = scaleFactor(useDrawnScale());
  const width = useSyncExternalStore(
    subscribeResize,
    () => window.innerWidth,
    () => 1280,
  );
  return width / factor;
}

/** The widths the columns get now: the chosen ones, fitted to the window. */
export function useFittedWidths(): Fitted {
  const viewport = useViewportWidth();
  const coarse = useMediaQuery("(pointer: coarse)");
  const sidebar = useSidebarLayout((state) => state.sidebar);
  const members = useSidebarLayout((state) => state.members);
  const collapsed = useSidebarLayout((state) => state.collapsed);
  const membersShown = useSidebarLayout((state) => state.membersShown > 0);
  return fitWidths({
    viewport,
    sidebar: sidebar ?? (coarse ? SIDEBAR_DEFAULT_COARSE : SIDEBAR_DEFAULT),
    members: members ?? MEMBERS_DEFAULT,
    collapsed,
    membersShown,
  });
}

/** How wide the page between the sidebars is now: the window without the
 * rail and the columns that stand beside the page at this width. */
export function usePageWidth(): number {
  const viewport = useViewportWidth();
  const fitted = useFittedWidths();
  const collapsed = useSidebarLayout((state) => state.collapsed);
  const membersShown = useSidebarLayout((state) => state.membersShown > 0);
  return pageWidth({ viewport, fitted, collapsed, membersShown });
}

/** How wide the page would be with the member list beside it and without
 * it, at this window and the chosen widths: the voice chat folds the list
 * away where only its room lets the chat stand beside the stage (GEL-211).
 * `members` is false where the list never stands beside the page (a
 * drawer at this width). */
export function usePageWidths(): {
  withMembers: number;
  withoutMembers: number;
  members: boolean;
} {
  const viewport = useViewportWidth();
  const coarse = useMediaQuery("(pointer: coarse)");
  const sidebar = useSidebarLayout((state) => state.sidebar);
  const members = useSidebarLayout((state) => state.members);
  const collapsed = useSidebarLayout((state) => state.collapsed);
  const width = (membersShown: boolean) =>
    pageWidth({
      viewport,
      fitted: fitWidths({
        viewport,
        sidebar: sidebar ?? (coarse ? SIDEBAR_DEFAULT_COARSE : SIDEBAR_DEFAULT),
        members: members ?? MEMBERS_DEFAULT,
        collapsed,
        membersShown,
      }),
      collapsed,
      membersShown,
    });
  return {
    withMembers: width(true),
    withoutMembers: width(false),
    members: viewport > MEMBERS_BREAKPOINT,
  };
}

export function pageWidth({
  viewport,
  fitted,
  collapsed,
  membersShown,
}: {
  viewport: number;
  fitted: Fitted;
  collapsed: boolean;
  membersShown: boolean;
}): number {
  const navigation =
    viewport > NAVIGATION_BREAKPOINT
      ? RAIL_WIDTH + (collapsed ? 0 : fitted.sidebar)
      : 0;
  const members =
    membersShown && viewport > MEMBERS_BREAKPOINT ? fitted.members : 0;
  return viewport - navigation - members;
}

/** Writes the fitted widths where the stylesheets read them: the columns,
 * the phone drawers and the call bar's left edge. */
export function useSidebarWidthVariables(): void {
  const fitted = useFittedWidths();
  const collapsed = useSidebarLayout((state) => state.collapsed);
  useEffect(() => {
    const root = document.documentElement.style;
    root.setProperty("--lr-sidebar-width", `${fitted.sidebar}px`);
    root.setProperty("--lr-members-width", `${fitted.members}px`);
    root.setProperty(
      "--lr-nav-edge",
      collapsed
        ? "var(--lr-rail-width)"
        : "calc(var(--lr-rail-width) + var(--lr-sidebar-width))",
    );
  }, [fitted.sidebar, fitted.members, collapsed]);
  useEffect(
    () => () => {
      const root = document.documentElement.style;
      root.removeProperty("--lr-sidebar-width");
      root.removeProperty("--lr-members-width");
      root.removeProperty("--lr-nav-edge");
    },
    [],
  );
}
