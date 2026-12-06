// The stage header's view as one menu (GEL-512): where the header is 640
// wide or less, as beside the chat, Raster, Fokus and Kino do not fit as
// buttons with their words. One button names the current view and opens
// a menu of the views and Kino.

import { useState, type KeyboardEvent, type RefObject } from "react";

import {
  CheckIcon,
  ChevronIcon,
  FocusIcon,
  GridIcon,
  TheaterIcon,
} from "../components/Icons.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import type { StageView } from "./stageView.ts";
import "./room.css";

const VIEWS = [
  { view: "raster", label: "room.viewGrid", Icon: GridIcon },
  { view: "fokus", label: "room.viewFocus", Icon: FocusIcon },
] as const satisfies readonly {
  view: StageView;
  label: string;
  Icon: typeof GridIcon;
}[];

/** One button "Raster ▾" (the current view) and its menu: Raster and
 * Fokus to choose from, Kino where `onKino` is given. `button` is the
 * button's ref, where the focus comes back after Kino. `kino`: Kino is
 * on (K starts it too), and the menu closes. */
export function StageViewMenu({
  view,
  onView,
  onKino,
  kino,
  button,
}: {
  view: StageView;
  onView: (next: StageView) => void;
  onKino: (() => void) | null;
  kino: boolean;
  button: RefObject<HTMLButtonElement | null>;
}) {
  const t = useT(voice);
  const [open, setOpen] = useState(false);
  // Kino hides the header the menu hangs from.
  if (kino && open) setOpen(false);
  const current = VIEWS.find((each) => each.view === view) ?? VIEWS[0];
  const name = t(current.label);
  return (
    <>
      <button
        ref={button}
        type="button"
        className="voice-stage-kino voice-stage-view-menu"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={t("room.viewMenu", { view: name })}
        title={t("room.viewLabel")}
        onClick={() => setOpen((was) => !was)}
      >
        <current.Icon size={15} />
        <span>{name}</span>
        <ChevronIcon size={12} />
      </button>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={button}
        label={t("room.viewLabel")}
        role="menu"
        placement="bottom-end"
        className="voice-stage-view-popover"
      >
        <div role="none" className="voice-menu" onKeyDown={walkItems}>
          {VIEWS.map((each) => (
            <button
              key={each.view}
              type="button"
              role="menuitemradio"
              aria-checked={each.view === view}
              className="voice-menu-item"
              onClick={() => {
                setOpen(false);
                if (each.view !== view) onView(each.view);
              }}
            >
              <each.Icon size={17} />
              <span>
                <strong>{t(each.label)}</strong>
              </span>
              {each.view === view ? (
                <CheckIcon size={17} className="voice-stage-view-check" />
              ) : null}
            </button>
          ))}
          {onKino ? (
            <button
              type="button"
              role="menuitem"
              aria-keyshortcuts="K"
              className="voice-menu-item"
              onClick={() => {
                setOpen(false);
                onKino();
              }}
            >
              <TheaterIcon size={17} />
              <span>
                <strong>{t("room.cinema")}</strong>
              </span>
              <kbd className="voice-stage-view-key" aria-hidden="true">
                K{/* i18n-ok */}
              </kbd>
            </button>
          ) : null}
        </div>
      </Popover>
    </>
  );
}

/** Up, down, Home and End walk the entries, as in any menu. */
function walkItems(event: KeyboardEvent<HTMLElement>): void {
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
  const items = [
    ...event.currentTarget.querySelectorAll<HTMLElement>(
      '[role="menuitemradio"], [role="menuitem"]',
    ),
  ];
  event.preventDefault();
  const at = items.indexOf(document.activeElement as HTMLElement);
  const down = event.key === "ArrowDown";
  // From outside the entries (a sheet's title) ↓ goes to the first, ↑ to
  // the last.
  const next =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? items.length - 1
        : at === -1
          ? down
            ? 0
            : items.length - 1
          : (at + (down ? 1 : -1) + items.length) % items.length;
  items[next]?.focus();
}
