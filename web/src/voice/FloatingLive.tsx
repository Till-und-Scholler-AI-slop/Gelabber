// The floating view's picture and its bar (GEL-147): "Zurück zum Anruf",
// the corner and "Schließen" over the same tile the stage shows. The tile
// plays the call's `MediaStream` as the stage does, so the picture is
// decoded once however many places show it, and this view exists only
// while the stage does not (FloatingLiveHost.tsx).

import { useRef, useState, type PointerEvent } from "react";

import { CloseIcon, LayoutIcon, SpeakerIcon } from "../components/Icons.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { pageZoom } from "../interface/zoom.ts";
import {
  closeFloatingLive,
  moveFloatingLive,
  nearestCorner,
  nextCorner,
  useFloatingLive,
  type FloatingLive as Live,
} from "./floatingLive.ts";
import { toggleSourceWatch } from "./session.ts";
import { VoiceTile } from "./VoiceTile.tsx";
import "./floating.css";

/** A press that moved less than this is not a drag. */
const DRAG_START_PX = 4;

export function FloatingLive({
  live,
  name,
  onBack,
}: {
  live: Live;
  /** The owner's name; "(du)" on the own Live. */
  name: string;
  /** "Zurück zum Anruf". */
  onBack: () => void;
}) {
  const t = useT(texts);
  const tc = useT(common);
  const corner = useFloatingLive((state) => state.corner);
  const area = useRef<HTMLDivElement>(null);
  const view = useRef<HTMLElement>(null);
  const drag = useRef<{ pointer: number; x: number; y: number } | null>(null);
  const [dragging, setDragging] = useState(false);

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    // The bar between its buttons is the handle.
    if (event.button !== 0 || (event.target as Element).closest("button, a"))
      return;
    drag.current = {
      pointer: event.pointerId,
      x: event.clientX,
      y: event.clientY,
    };
    event.currentTarget.setPointerCapture(event.pointerId);
  };
  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const start = drag.current;
    const element = view.current;
    if (!start || start.pointer !== event.pointerId || !element) return;
    const x = event.clientX - start.x;
    const y = event.clientY - start.y;
    if (!dragging && Math.hypot(x, y) < DRAG_START_PX) return;
    if (!dragging) setDragging(true);
    // The pointer moves in screen pixels, the style in the page's own.
    const zoom = pageZoom(element);
    element.style.translate = `${x / zoom}px ${y / zoom}px`;
  };
  const endDrag = (event: PointerEvent<HTMLDivElement>, drop: boolean) => {
    const start = drag.current;
    if (!start || start.pointer !== event.pointerId) return;
    drag.current = null;
    const element = view.current;
    if (drop && dragging && element && area.current) {
      const box = element.getBoundingClientRect();
      moveFloatingLive(
        nearestCorner(
          box.left + box.width / 2,
          box.top + box.height / 2,
          area.current.getBoundingClientRect(),
        ),
      );
    }
    if (element) element.style.translate = "";
    setDragging(false);
  };

  return (
    <div ref={area} className="live-float-area" data-corner={corner}>
      <section
        ref={view}
        className="live-float"
        aria-label={t("float.label")}
        data-dragging={dragging || undefined}
      >
        <div
          className="live-float-bar"
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={(event) => endDrag(event, true)}
          onPointerCancel={(event) => endDrag(event, false)}
        >
          <Button
            size="sm"
            variant="ghost"
            icon={<SpeakerIcon size={15} />}
            onClick={onBack}
            className="live-float-back"
          >
            {t("float.back")}
          </Button>
          <span className="live-float-grip" aria-hidden="true" />
          <IconButton
            size="xs"
            label={t("float.move")}
            icon={<LayoutIcon size={15} />}
            onClick={() => moveFloatingLive(nextCorner(corner))}
          />
          <IconButton
            size="xs"
            label={tc("close")}
            icon={<CloseIcon size={15} />}
            onClick={() => {
              closeFloatingLive(live.owner);
              // The button goes with the view: focus goes to the page
              // instead of nowhere, as when a Live's list goes.
              requestAnimationFrame(() => {
                if (document.activeElement !== document.body) return;
                (
                  document.getElementById("workspace-content") ??
                  document.getElementById("app-content")
                )?.focus({ preventScroll: true });
              });
            }}
          />
        </div>
        <VoiceTile
          key={live.owner}
          stream={live.stream}
          label={t("room.liveTile", { name })}
          own={live.own}
          screen
          liveCaption={{ name, watchers: null }}
          sourceWatch={
            live.own
              ? undefined
              : {
                  watching: true,
                  toggle: () => toggleSourceWatch(live.owner, "s"),
                  owner: live.owner,
                }
          }
        />
      </section>
    </div>
  );
}
