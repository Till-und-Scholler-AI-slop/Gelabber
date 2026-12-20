// "Ton und Bild" on someone else's Live: its volume and mute (GEL-215), then
// "Bildqualität" (GEL-32). There a viewer on a weak download chooses for
// itself whether the Live keeps sharp text (the frame rate drops first) or
// stays smooth (the resolution drops first); "Wie gesendet" follows the
// owner's "Text scharf halten". The quality holds for this call. "Eigenes
// Fenster" (GEL-238) is there for every picture of someone else.

import { useEffect, useRef, useState, type KeyboardEvent } from "react";

import { CheckIcon, ExternalIcon, GearIcon } from "../components/Icons.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { notifyError } from "../components/toasts.ts";
import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { LiveSoundSettings } from "./LiveSound.tsx";
import { PictureStatsSwitch } from "./PictureStats.tsx";
import {
  canPopOut,
  popIn,
  popOut,
  preparePopout,
  usePoppedOut,
  type CallPicture,
} from "./popout.ts";
import { setLiveViewMode, useVoice, type LiveViewMode } from "./session.ts";
import "./room.css";

const CHOICES = [
  { mode: null, label: "view.auto", hint: "view.autoHint" },
  { mode: "sharp", label: "view.sharp", hint: "view.sharpHint" },
  { mode: "smooth", label: "view.smooth", hint: "view.smoothHint" },
] as const satisfies readonly {
  mode: LiveViewMode | null;
  label: string;
  hint: string;
}[];

export function PictureMenu({
  liveOwner,
  picture,
  name,
  strip = false,
}: {
  /** Whose watched Live it is; without one, a camera or the own Live. */
  liveOwner: string | undefined;
  /** The picture, if it is someone else's and plays here. */
  picture: CallPicture | undefined;
  name: string;
  strip?: boolean;
}) {
  const t = useT(voice);
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const toggle = () => setOpen((was) => !was);
  const label = t(liveOwner ? "view.label" : "view.options");
  return (
    <>
      {strip ? (
        <button
          ref={anchor}
          type="button"
          aria-haspopup="dialog"
          aria-expanded={open}
          className="voice-watch-button"
          onClick={toggle}
        >
          <GearIcon size={16} />
          <span>{label}</span>
        </button>
      ) : (
        <IconButton
          ref={anchor}
          size="sm"
          label={label}
          aria-haspopup="dialog"
          aria-expanded={open}
          icon={<GearIcon size={16} />}
          onClick={toggle}
          className={`voice-video-action${liveOwner ? "" : " voice-picture-options"}`}
        />
      )}
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={anchor}
        label={t(liveOwner ? "view.menuLabel" : "view.optionsLabel", { name })}
        placement={strip ? "top-end" : "bottom-end"}
        className="voice-share-menu"
      >
        {liveOwner ? (
          <>
            <LiveChoices userId={liveOwner} onDone={() => setOpen(false)} />
            <div role="separator" className="voice-menu-separator" />
          </>
        ) : null}
        {picture && canPopOut() ? (
          <PopoutItem picture={picture} onDone={() => setOpen(false)} />
        ) : null}
        <PictureStatsSwitch />
      </Popover>
    </>
  );
}

function PopoutItem({
  picture: { userId, kind },
  onDone,
}: {
  picture: CallPicture;
  onDone: () => void;
}) {
  const t = useT(voice);
  const out = usePoppedOut({ userId, kind });
  useEffect(
    () => (out ? undefined : preparePopout({ userId, kind })),
    [userId, kind, out],
  );
  return (
    <button
      type="button"
      className="voice-menu-item"
      onClick={() => {
        if (out) popIn();
        else
          popOut({ userId, kind }).catch(() =>
            notifyError(new Error(t("tile.popOutFailed"))),
          );
        onDone();
      }}
    >
      <ExternalIcon size={17} />
      <span>
        <strong>{t(out ? "tile.popIn" : "tile.popOut")}</strong>
      </span>
    </button>
  );
}

function LiveChoices({
  userId,
  onDone,
}: {
  userId: string;
  onDone: () => void;
}) {
  const t = useT(voice);
  const current = useVoice((s) => s.liveViewModes[userId] ?? null);
  return (
    <>
      <div
        role="group"
        aria-label={t("liveSound.title")}
        className="voice-quick voice-live-sound"
      >
        <LiveSoundSettings owner={userId} />
      </div>
      <h3 className="voice-live-menu-title">{t("view.quality")}</h3>
      <div
        role="menu"
        aria-label={t("view.quality")}
        className="voice-menu"
        onKeyDown={walkRadios}
      >
        {CHOICES.map((choice) => (
          <button
            key={choice.label}
            type="button"
            role="menuitemradio"
            aria-checked={current === choice.mode}
            data-view-mode={choice.mode ?? "auto"}
            className="voice-menu-item"
            onClick={() => {
              onDone();
              setLiveViewMode(userId, choice.mode);
            }}
          >
            {current === choice.mode ? (
              <CheckIcon size={17} />
            ) : (
              <span className="voice-menu-check" aria-hidden="true" />
            )}
            <span>
              <strong>{t(choice.label)}</strong>
              <small>{t(choice.hint)}</small>
            </span>
          </button>
        ))}
      </div>
    </>
  );
}

/** Up, down, Home and End walk the choices, as in any menu. */
function walkRadios(event: KeyboardEvent<HTMLElement>): void {
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
  const items = [
    ...event.currentTarget.querySelectorAll<HTMLElement>(
      '[role="menuitemradio"]',
    ),
  ];
  event.preventDefault();
  const at = items.indexOf(document.activeElement as HTMLElement);
  const next =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? items.length - 1
        : (at + (event.key === "ArrowDown" ? 1 : -1) + items.length) %
          items.length;
  items[next]?.focus();
}
