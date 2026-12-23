import { useEffect, useRef } from "react";
import { useSession } from "../auth/session.ts";
import { useReducedMotion } from "../interface/useReducedMotion.ts";
import { applyDefinition } from "./theme.ts";
import { getGateway } from "../ws/client.ts";
import { systemThemes, themeShown } from "./presets.ts";
import {
  bindThemeAccount,
  followThemes,
  syncThemes,
  useAccountThemes,
} from "./account.ts";
import {
  DEVICE_THEME_KEY,
  ownThemeId,
  reloadDeviceTheme,
  useDeviceTheme,
} from "./device.ts";
import { displayedThemeId, useThemePreview } from "./preview.ts";
import { accentShown, useServerAccent } from "./serverAccent.ts";

export function ThemeController() {
  const sessionStatus = useSession((s) => s.status);
  const owner = useAccountThemes((s) => s.owner);
  const user = useSession((s) => s.user?.id ?? null);
  const doc = useAccountThemes((s) => s.doc);
  const device = useDeviceTheme((s) => s.id);
  const preview = useThemePreview((s) => s.id);
  const accent = accentShown(
    doc,
    useServerAccent((s) => s.accent),
    preview,
  );
  const reduced = useReducedMotion();
  // The theme last put on the page: another one crossfades in.
  const appliedId = useRef<string | null>(null);
  // Draws what counts now. A crossfade calls back some frames after it
  // started; a server's accent or an edit may have come in between.
  const paint = useRef(() => {});
  useEffect(() => {
    if (sessionStatus === "unknown") return;
    bindThemeAccount(user);
    void syncThemes();
    const refresh = () => {
      if (document.visibilityState === "visible") void syncThemes();
    };
    window.addEventListener("focus", refresh);
    window.addEventListener("online", refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      window.removeEventListener("focus", refresh);
      window.removeEventListener("online", refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [user, sessionStatus]);
  // Another device of the account changed its themes.
  useEffect(() => (user ? followThemes(getGateway()) : undefined), [user]);
  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key === DEVICE_THEME_KEY || event.key === null)
        reloadDeviceTheme();
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, []);
  useEffect(() => {
    if (sessionStatus === "unknown" || owner !== user) return;
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const shown = displayedThemeId(
      ownThemeId(doc, device) ?? doc.active,
      preview,
    );
    const apply = (fromSystem = false) => {
      const theme = themeShown(shown, doc, media.matches);
      const id = theme.id;
      paint.current = () =>
        applyDefinition(theme, shown === "system" && systemThemes(doc), {
          remember: preview === null,
          accent,
        });
      // A different theme (picked, tried on, the system's turn) crossfades
      // the page where the browser can; the first paint and edits to the
      // theme shown apply at once. The system's turn does not hold up an
      // open dialog: the page takes no clicks while it crossfades.
      const switched = appliedId.current !== null && appliedId.current !== id;
      appliedId.current = id;
      const busy =
        fromSystem && document.querySelector("dialog:modal") !== null;
      if (switched && !reduced && !busy && document.startViewTransition)
        document.startViewTransition(() => paint.current());
      else paint.current();
    };
    apply();
    if (shown !== "system") return;
    const onSystem = () => apply(true);
    media.addEventListener("change", onSystem);
    return () => media.removeEventListener("change", onSystem);
  }, [doc, device, preview, accent, owner, user, sessionStatus, reduced]);
  return null;
}
