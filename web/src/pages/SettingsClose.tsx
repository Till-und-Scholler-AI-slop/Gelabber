// The way out of personal and server settings: the button at the right end
// of their headers, and Esc.

import { useNavigate } from "@tanstack/react-router";
import { useCallback, useEffect } from "react";

import { CloseIcon } from "../components/Icons.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { useT } from "../i18n/catalog.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { escapeClosesSettings, settingsOrigin } from "./settingsClose.ts";

function modalOpen(): boolean {
  try {
    return document.querySelector("dialog:modal") !== null;
  } catch {
    return false;
  }
}

/**
 * Closes settings: to where they were opened from, else to `fallback`. An
 * ordinary navigation, so unsaved changes ask first. Esc does the same while
 * mounted, unless anything else used the key: the decision waits until it has
 * passed every listener, as in useShellShortcuts.ts.
 */
function useSettingsClose(fallback: string): () => void {
  const navigate = useNavigate();
  const close = useCallback(
    () => void navigate({ href: settingsOrigin() ?? fallback }),
    [navigate, fallback],
  );
  useEffect(() => {
    // The listener of a press that never bubbled this far (something
    // stopped it) goes with the next press or with the page.
    let pending: ((bubbled: KeyboardEvent) => void) | null = null;
    const drop = () => {
      if (pending) window.removeEventListener("keydown", pending);
      pending = null;
    };
    const onCapture = (event: KeyboardEvent) => {
      drop();
      if (event.key !== "Escape") return;
      pending = (bubbled: KeyboardEvent) => {
        drop();
        if (bubbled !== event || !escapeClosesSettings(event, modalOpen()))
          return;
        event.preventDefault();
        close();
      };
      window.addEventListener("keydown", pending);
    };
    window.addEventListener("keydown", onCapture, true);
    return () => {
      window.removeEventListener("keydown", onCapture, true);
      drop();
    };
  }, [close]);
  return close;
}

/** The header's close button; Esc works while it is mounted. */
export function SettingsCloseButton({ fallback }: { fallback: string }) {
  const t = useT(settings);
  const close = useSettingsClose(fallback);
  return (
    <IconButton
      className="settings-close"
      label={t("closeLabel")}
      icon={<CloseIcon size={20} />}
      aria-keyshortcuts="Escape"
      onClick={close}
    />
  );
}
