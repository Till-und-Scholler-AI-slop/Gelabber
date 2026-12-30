// "Ansicht" in the header of a call: the stage in full screen, how it lays
// its pictures out, and what it leaves out on this device (GEL-180).

import { useRef, useState } from "react";

import { ExpandIcon, GridIcon, RoomIcon } from "../components/Icons.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { CallMenu, CallMenuItem, CallMenuSwitch } from "./callMenu.tsx";
import { useMediaSettings } from "./settings.ts";

/** A way to lay the stage out, on or off; absent where it changes nothing. */
type Choice = { on: boolean; set: (on: boolean) => void } | null;

export function StageViewMenu({
  onFullscreen,
  even,
  room,
}: {
  onFullscreen: (() => void) | null;
  /** All pictures and people the same size. */
  even: Choice;
  /** The people around a table. */
  room: Choice;
}) {
  const t = useT(voice);
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const hideOwnPicture = useMediaSettings((s) => s.hideOwnPicture);
  const onlyWithPicture = useMediaSettings((s) => s.onlyWithPicture);
  const patch = useMediaSettings((s) => s.patch);
  const label = t("room.viewLabel");
  const close = () => setOpen(false);
  const pick = (choice: NonNullable<Choice>) => () => {
    close();
    choice.set(!choice.on);
  };
  return (
    <>
      <button
        ref={button}
        type="button"
        className="lr-header-icon voice-header-word"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={label}
        title={label}
        onClick={() => setOpen((was) => !was)}
      >
        <GridIcon size={18} />
        <span aria-hidden="true">{label}</span>
      </button>
      <Popover
        open={open}
        onClose={close}
        anchor={button}
        label={label}
        role="menu"
        placement="bottom-end"
        className="voice-call-popover"
      >
        <CallMenu>
          {onFullscreen ? (
            <CallMenuItem
              icon={<ExpandIcon size={16} />}
              label={t("tile.fullscreen")}
              keys="F"
              onSelect={() => {
                close();
                // Leaving full screen gives the focus back to it.
                button.current?.focus();
                onFullscreen();
              }}
            />
          ) : null}
          {even ? (
            <CallMenuItem
              icon={<GridIcon size={16} />}
              label={t("room.even")}
              checked={even.on}
              toggle
              onSelect={pick(even)}
            />
          ) : null}
          {room ? (
            <CallMenuItem
              icon={<RoomIcon size={16} />}
              label={t("room.viewRoom")}
              checked={room.on}
              toggle
              onSelect={pick(room)}
            />
          ) : null}
          {onFullscreen || even || room ? (
            <hr className="shell-menu-separator" />
          ) : null}
          <CallMenuSwitch
            label={t("room.hideOwnPicture")}
            on={hideOwnPicture}
            onChange={(next) => patch({ hideOwnPicture: next })}
          />
          <CallMenuSwitch
            label={t("room.onlyWithPicture")}
            on={onlyWithPicture}
            onChange={(next) => patch({ onlyWithPicture: next })}
          />
        </CallMenu>
      </Popover>
    </>
  );
}
