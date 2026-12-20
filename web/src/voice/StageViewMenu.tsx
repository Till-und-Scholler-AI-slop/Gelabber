// The stage header's menu: the stage in full screen and what the stage
// leaves out on this device (GEL-180), behind a button of its own beside
// the views. Where the header is 640 wide or less, as beside the chat,
// Raster, Fokus and Kino do not fit as buttons with their words: there one
// button names the current view and the menu holds them too (GEL-512).

import {
  useState,
  type ComponentType,
  type KeyboardEvent,
  type RefObject,
} from "react";

import {
  CheckIcon,
  ChevronIcon,
  ExpandIcon,
  FocusIcon,
  GridIcon,
  MoreIcon,
  TheaterIcon,
} from "../components/Icons.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { useMediaSettings } from "./settings.ts";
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

/** The views as entries of the menu, where the header has no room for them. */
export type StageViews = {
  view: StageView;
  onView: (next: StageView) => void;
  onKino: (() => void) | null;
};

/** With `views` one button "Raster ▾" (the current view) and in its menu
 * Raster and Fokus to choose from, and Kino where `onKino` is given;
 * without, "…". Either way the menu goes on with the stage in full screen,
 * where `onFullscreen` is given, and what the stage leaves out. `button` is
 * the button's ref, where the focus comes back after Kino or the full
 * screen. `kino`: Kino is on (K starts it too), and the menu closes. */
export function StageViewMenu({
  views,
  onFullscreen,
  kino,
  button,
}: {
  views: StageViews | null;
  onFullscreen: (() => void) | null;
  kino: boolean;
  button: RefObject<HTMLButtonElement | null>;
}) {
  const t = useT(voice);
  const [open, setOpen] = useState(false);
  const hideOwnPicture = useMediaSettings((s) => s.hideOwnPicture);
  const onlyWithPicture = useMediaSettings((s) => s.onlyWithPicture);
  const patch = useMediaSettings((s) => s.patch);
  // Kino hides the header the menu hangs from.
  if (kino && open) setOpen(false);
  const current = VIEWS.find((each) => each.view === views?.view) ?? VIEWS[0];
  const name = t(current.label);
  const label = views ? t("room.viewLabel") : t("room.stageOptions");
  return (
    <>
      <button
        ref={button}
        type="button"
        className={`voice-stage-kino ${views ? "voice-stage-view-menu" : "voice-stage-options"}`}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={views ? t("room.viewMenu", { view: name }) : label}
        title={label}
        onClick={() => setOpen((was) => !was)}
      >
        {views ? (
          <>
            <current.Icon size={15} />
            <span>{name}</span>
            <ChevronIcon size={12} />
          </>
        ) : (
          <MoreIcon size={16} />
        )}
      </button>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={button}
        label={label}
        role="menu"
        placement="bottom-end"
        className="voice-stage-view-popover"
      >
        <div role="none" className="voice-menu" onKeyDown={walkItems}>
          {views
            ? VIEWS.map((each) => (
                <button
                  key={each.view}
                  type="button"
                  role="menuitemradio"
                  aria-checked={each.view === views.view}
                  className="voice-menu-item"
                  onClick={() => {
                    setOpen(false);
                    if (each.view !== views.view) views.onView(each.view);
                  }}
                >
                  <each.Icon size={17} />
                  <span>
                    <strong>{t(each.label)}</strong>
                  </span>
                  {each.view === views.view ? (
                    <CheckIcon size={17} className="voice-stage-view-check" />
                  ) : null}
                </button>
              ))
            : null}
          {views?.onKino ? (
            <MenuAction
              Icon={TheaterIcon}
              label={t("room.cinema")}
              shortcut="K"
              onPress={views.onKino}
              close={() => setOpen(false)}
            />
          ) : null}
          {onFullscreen ? (
            <MenuAction
              Icon={ExpandIcon}
              label={t("room.stageFullscreen")}
              onPress={onFullscreen}
              close={() => setOpen(false)}
            />
          ) : null}
          {views || onFullscreen ? (
            <div role="separator" className="voice-menu-separator" />
          ) : null}
          <MenuSwitch
            label={t("room.hideOwnPicture")}
            on={hideOwnPicture}
            onChange={(next) => patch({ hideOwnPicture: next })}
          />
          <MenuSwitch
            label={t("room.onlyWithPicture")}
            on={onlyWithPicture}
            onChange={(next) => patch({ onlyWithPicture: next })}
          />
        </div>
      </Popover>
    </>
  );
}

/** An entry that closes the menu and does its part. */
function MenuAction({
  Icon,
  label,
  shortcut,
  onPress,
  close,
}: {
  Icon: ComponentType<{ size?: number }>;
  label: string;
  shortcut?: string;
  onPress: () => void;
  close: () => void;
}) {
  return (
    <button
      type="button"
      role="menuitem"
      aria-keyshortcuts={shortcut}
      className="voice-menu-item"
      onClick={() => {
        close();
        onPress();
      }}
    >
      <Icon size={17} />
      <span>
        <strong>{label}</strong>
      </span>
      {shortcut ? (
        <kbd className="voice-stage-view-key" aria-hidden="true">
          {shortcut}
        </kbd>
      ) : null}
    </button>
  );
}

/** A choice that stays, with the menu open to see what it does. */
function MenuSwitch({
  label,
  on,
  onChange,
}: {
  label: string;
  on: boolean;
  onChange: (next: boolean) => void;
}) {
  return (
    <button
      type="button"
      role="menuitemcheckbox"
      aria-checked={on}
      className="voice-menu-item voice-menu-switch"
      onClick={() => onChange(!on)}
    >
      <span>
        <strong>{label}</strong>
      </span>
      <span className="voice-menu-switch-track" aria-hidden="true" />
    </button>
  );
}

/** Up, down, Home and End walk the entries, as in any menu. */
function walkItems(event: KeyboardEvent<HTMLElement>): void {
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
  const items = [
    ...event.currentTarget.querySelectorAll<HTMLElement>(
      '[role="menuitemradio"], [role="menuitem"], [role="menuitemcheckbox"]',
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
