import { useEffect, useRef } from "react";
import { useSession } from "../auth/session.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { useReducedMotion } from "../interface/useReducedMotion.ts";
import { useContrastHintReset } from "./contrast.ts";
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
import {
  endThemePreview,
  forgetThemePreview,
  previewDefinition,
  previewOver,
  useThemePreview,
} from "./preview.ts";
import { accentShown, useServerAccent } from "./serverAccent.ts";

export function ThemeController() {
  const sessionStatus = useSession((s) => s.status);
  const owner = useAccountThemes((s) => s.owner);
  const user = useSession((s) => s.user?.id ?? null);
  const doc = useAccountThemes((s) => s.doc);
  const device = useDeviceTheme((s) => s.id);
  const { preview: tried, draft } = useThemePreview();
  const active = ownThemeId(doc, device) ?? doc.active;
  const preview = previewOver(tried, active);
  const previewing = preview !== null;
  const definition = previewDefinition(preview, draft);
  const shown = preview?.kind === "listed" ? preview.id : active;
  const accent = accentShown(
    doc,
    useServerAccent((s) => s.accent),
    previewing,
  );
  // Now the theme in use: over for good, not only while it is that one.
  const over = tried !== null && !previewing;
  useEffect(() => {
    if (over) endThemePreview();
  }, [over]);
  const reduced = useReducedMotion();
  const saturation = useInterfacePreferences((s) => s.saturation);
  useContrastHintReset();
  // The theme last put on the page: another one crossfades in.
  const appliedId = useRef<string | null>(null);
  // Draws what counts now. A crossfade calls back some frames after it
  // started; a server's accent or an edit may have come in between.
  const paint = useRef(() => {});
  useEffect(() => {
    if (sessionStatus === "unknown") return;
    if (useAccountThemes.getState().owner !== user) forgetThemePreview();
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
    const apply = (fromSystem = false) => {
      const theme = definition ?? themeShown(shown, doc, media.matches);
      const id = theme.id;
      paint.current = () =>
        applyDefinition(
          theme,
          !definition && shown === "system" && systemThemes(doc),
          { remember: !previewing, saturation, accent },
        );
      // A different theme (picked, tried on, the system's turn) crossfades
      // the page where the browser can; the first paint and edits to the
      // theme shown apply at once. The system's turn does not hold up an
      // open dialog: the page takes no clicks while it crossfades.
      const switched = appliedId.current !== null && appliedId.current !== id;
      appliedId.current = id;
      const busy =
        fromSystem && document.querySelector("dialog:modal") !== null;
      if (switched && !reduced && !busy && document.startViewTransition) {
        // The next change cuts one short that has not begun; the page has
        // the new colours anyway.
        document
          .startViewTransition(() => paint.current())
          .ready.catch(() => {});
      } else paint.current();
    };
    apply();
    if (definition || shown !== "system") return;
    const onSystem = () => apply(true);
    media.addEventListener("change", onSystem);
    return () => media.removeEventListener("change", onSystem);
  }, [
    doc,
    shown,
    definition,
    previewing,
    accent,
    owner,
    user,
    sessionStatus,
    reduced,
    saturation,
  ]);
  return null;
}
