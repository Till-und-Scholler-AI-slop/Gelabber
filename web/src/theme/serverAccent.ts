// The accent colour of the server that is open (GEL-232): a layer over the
// theme like the gallery's preview, never written to the account or the
// first-paint cache.

import { useRouterState } from "@tanstack/react-router";
import { useLayoutEffect } from "react";
import { create } from "zustand";
import { isColor, type ThemeDocument } from "./model.ts";

export const useServerAccent = create<{ accent: string | null }>(() => ({
  accent: null,
}));

/** Suggests `accent` of the server `serverId` for the whole app while the
 * caller is on the page. The server's settings are drawn in the viewer's own
 * theme, like every settings page. */
export function useSuggestedAccent(
  serverId: string,
  accent: string | null | undefined,
): void {
  const onSettings = useRouterState({
    select: (s) => s.location.pathname === `/s/${serverId}/settings`,
  });
  const suggested = !onSettings && isColor(accent) ? accent : null;
  useLayoutEffect(() => {
    useServerAccent.setState({ accent: suggested });
    return () => useServerAccent.setState({ accent: null });
  }, [suggested]);
}

/** The server accent to draw with, or null for the theme's own: a theme tried
 * on in the gallery shows as it is, and so does every theme of an account
 * that switched server accents off. */
export function accentShown(
  { useServerAccents }: Pick<ThemeDocument, "useServerAccents">,
  accent: string | null,
  preview: string | null,
): string | null {
  return useServerAccents && preview === null ? accent : null;
}
