// The presence modes of #590 at the top of the account menu: Automatic,
// Away, Do not disturb, Invisible. A mode other than Automatic asks for how
// long first, right below its row: the lengths a mute offers (GEL-199).

import { useId, useState } from "react";

import {
  PRESENCE_MODES,
  modeAt,
  setPresenceMode,
  usePresenceMode,
  type ModeDuration,
  type PresenceMode,
} from "../presence/mode.ts";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { MUTES } from "./notificationActions.ts";
import { notifyError } from "./toasts.ts";

/** The dot each mode shows, as on your avatar. */
const DOT: Record<PresenceMode, string> = {
  auto: "o",
  idle: "i",
  dnd: "d",
  invisible: "v",
};

export function PresenceModeMenu({ onDone }: { onDone: () => void }) {
  const t = useT(shell);
  const current = usePresenceMode((state) => modeAt(state));
  const [asking, setAsking] = useState<PresenceMode | null>(null);
  const heading = useId();

  const choose = (mode: PresenceMode, duration?: ModeDuration) => {
    setAsking(null);
    onDone();
    setPresenceMode(mode, duration).catch((error: unknown) => {
      notifyError(error, t("presenceMode.notSaved"));
    });
  };

  return (
    <div role="group" aria-labelledby={heading}>
      {/* A heading, not an entry: the menu's arrow keys step over it. */}
      <div id={heading} className="presence-mode__heading">
        {t("presenceMode.label")}
      </div>
      {PRESENCE_MODES.map((mode) => {
        const open = asking === mode;
        const hint =
          mode === "dnd" || mode === "invisible"
            ? t(`presenceMode.hint.${mode}`)
            : null;
        return (
          <div key={mode} className="presence-mode">
            <button
              type="button"
              role="menuitemradio"
              aria-checked={current === mode}
              aria-expanded={mode === "auto" ? undefined : open}
              className="shell-menu-item"
              data-presence-mode={mode}
              onClick={() => {
                if (mode === "auto") choose("auto");
                else setAsking(open ? null : mode);
              }}
            >
              <span
                className={`presence-mode__dot gel-presence-${DOT[mode]}`}
                aria-hidden="true"
              />
              <span className="shell-menu-label">
                {t(`presenceMode.${mode}`)}
                {hint && open ? <small>{hint}</small> : null}
              </span>
            </button>
            {open ? (
              <div
                role="group"
                aria-label={t("presenceMode.for")}
                className="presence-mode__durations"
              >
                {MUTES.map(({ duration, label }) => (
                  <button
                    key={duration}
                    type="button"
                    role="menuitem"
                    className="shell-menu-item"
                    data-duration={duration}
                    onClick={() => choose(mode, duration)}
                  >
                    {label}
                  </button>
                ))}
              </div>
            ) : null}
          </div>
        );
      })}
    </div>
  );
}
