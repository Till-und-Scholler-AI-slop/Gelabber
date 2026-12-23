// "Bild zuschneiden" (GEL-328): where a picked picture is cut before it is
// uploaded. Drag, pinch, the wheel, the arrow keys, + and - and the slider
// move and zoom it under a mask the shape of where it is shown. PictureEditor
// uses the same stage for a picture in a message (GEL-345).

import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type PointerEvent,
} from "react";

import {
  ZOOM_MAX,
  ZOOM_MIN,
  cropRect,
  defaultView,
  normaliseView,
  type CropRect,
  type CropTarget,
  type CropView,
} from "../auth/avatarImage.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { pageZoom } from "../interface/zoom.ts";
import {
  drawTurned,
  moveEdges,
  turnedSize,
  type Edges,
  type Turns,
} from "../messages/pictureCrop.ts";
import { Modal } from "./Modal.tsx";
import { Button } from "./ui/Button.tsx";
import "./imageCrop.css";

/** The share of the stage the mask fits the target's aspect ratio into. */
const MASK_BOX = { width: 0.9, height: 0.8 };
/** An arrow key moves the image as a drag of this share of the mask. */
const ARROW_STEP = 0.05;
const ZOOM_KEY_STEP = 1.25;
/** Wheel pixels per zoom step of 1.1; a line counts as a third of a notch. */
const WHEEL_STEP = 100;
const WHEEL_LINE = 100 / 3;

type Size = { width: number; height: number };
type Placed = { scale: number; x: number; y: number };
export type Change = (view: CropView, rect: CropRect) => CropView;

export function ImageCropDialog({
  image,
  target,
  onApply,
  onCancel,
}: {
  /** The decoded picture; null keeps the dialog closed. */
  image: ImageBitmap | null;
  target: CropTarget;
  /** The chosen part of `image`, in its pixels. */
  onApply: (crop: CropRect) => void;
  onCancel: () => void;
}) {
  const t = useT(common);
  // Each picture starts centred at zoom 1.
  const [shown, setShown] = useState(image);
  const [view, setView] = useState<CropView | null>(null);
  if (shown !== image) {
    setShown(image);
    setView(null);
  }
  const source = image ?? { width: 0, height: 0 };
  const current = view ?? defaultView(source.width, source.height);
  const rect = cropRect(
    source.width,
    source.height,
    target.width,
    target.height,
    current,
  );
  const change = (next: Change) =>
    setView((previous) => {
      const from = previous ?? defaultView(source.width, source.height);
      return normaliseView(
        source.width,
        source.height,
        target.width,
        target.height,
        next(
          from,
          cropRect(
            source.width,
            source.height,
            target.width,
            target.height,
            from,
          ),
        ),
      );
    });
  const apply = () => onApply(rect);
  const hintId = useId();

  return (
    <Modal
      open={image !== null}
      onClose={onCancel}
      title={t("crop.title")}
      footer={
        <>
          <Button variant="ghost" onClick={onCancel}>
            {t("cancel")}
          </Button>
          <Button variant="primary" onClick={apply}>
            {t("apply")}
          </Button>
        </>
      }
    >
      {image ? (
        <div
          className="image-crop"
          onKeyDown={(event) => {
            if (event.key !== "Enter") return;
            event.preventDefault();
            apply();
          }}
        >
          <CropStage
            image={image}
            target={target}
            rect={rect}
            zoom={current.zoom}
            change={change}
            label={t("crop.stage")}
            describedBy={hintId}
          />
          <p id={hintId} className="sr-only">
            {t("crop.stageHint")}
          </p>
          <CropZoom zoom={current.zoom} max={ZOOM_MAX} change={change} />
        </div>
      ) : null}
    </Modal>
  );
}

export function CropZoom({
  zoom,
  max,
  change,
}: {
  zoom: number;
  max: number;
  change: (next: Change) => void;
}) {
  const t = useT(common);
  const id = useId();
  return (
    <div className="image-crop__zoom">
      <label htmlFor={id} className="ui-label">
        {t("crop.zoom")}
      </label>
      <input
        id={id}
        type="range"
        className="lr-range"
        min={ZOOM_MIN}
        max={max}
        step="any"
        value={zoom}
        style={
          {
            "--lr-range-value": `${((zoom - ZOOM_MIN) / (max - ZOOM_MIN)) * 100}%`,
          } as CSSProperties
        }
        onChange={(event) => {
          const zoom = Number(event.target.value);
          change((from) => ({ ...from, zoom }));
        }}
      />
    </div>
  );
}

/** Where the mask sits on a stage of `stage`, in CSS pixels. */
function maskOf(stage: Size, target: Size) {
  const fit = Math.min(
    (MASK_BOX.width * stage.width) / target.width,
    (MASK_BOX.height * stage.height) / target.height,
  );
  const width = target.width * fit;
  const height = target.height * fit;
  return {
    x: (stage.width - width) / 2,
    y: (stage.height - height) / 2,
    width,
    height,
  };
}

export function CropStage({
  image,
  turns = 0,
  target,
  rect,
  zoom,
  change,
  onCrop,
  label,
  describedBy,
}: {
  image: ImageBitmap;
  turns?: Turns;
  target: Pick<CropTarget, "width" | "height" | "shape">;
  /** The crop, in pixels of the turned picture. */
  rect: CropRect;
  zoom: number;
  change: (next: Change) => void;
  /** Lets each edge of the crop be moved; without it the crop keeps the
   *  target's aspect ratio. */
  onCrop?: (rect: CropRect) => void;
  label: string;
  describedBy: string;
}) {
  const stageRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState<Size>({ width: 0, height: 0 });
  // How the picture lies on the stage: `scale` CSS pixels to one of its own,
  // its corner at (x, y). While an edge is dragged it stays where it was, so
  // the edge follows the finger; then the mask fills its box again.
  const [held, setHeld] = useState<Placed | null>(null);
  const fit = maskOf(size, target);
  const fitScale = fit.width / rect.width;
  const placed = held ?? {
    scale: fitScale,
    x: fit.x - rect.x * fitScale,
    y: fit.y - rect.y * fitScale,
  };
  const mask = {
    x: placed.x + rect.x * placed.scale,
    y: placed.y + rect.y * placed.scale,
    width: rect.width * placed.scale,
    height: rect.height * placed.scale,
  };
  // Pointers on the stage and, with two, where the pinch started.
  const pointers = useRef(new Map<number, { x: number; y: number }>());
  const pinch = useRef<{ distance: number; zoom: number } | null>(null);
  const latest = useRef({ change, zoom });
  useLayoutEffect(() => {
    latest.current = { change, zoom };
  });

  useLayoutEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;
    // `showModal()` focuses it, so the keys work at once.
    stage.setAttribute("autofocus", "");
    // It is open already where the picture had to load first.
    if (stage.closest("dialog")?.open) stage.focus({ preventScroll: true });
    const measure = () => {
      const box = stage.getBoundingClientRect();
      const factor = pageZoom(stage);
      const width = box.width / factor;
      const height = box.height / factor;
      setSize((previous) =>
        previous.width === width && previous.height === height
          ? previous
          : { width, height },
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(stage);
    return () => observer.disconnect();
  }, []);

  // The whole picture, scaled so `rect` lands on the mask; drawn at the
  // screen's pixel density, from the full source.
  useLayoutEffect(() => {
    const canvas = canvasRef.current;
    const context = canvas?.getContext("2d");
    // A closed bitmap (the dialog leaving) has no pixels left to draw.
    if (!canvas || !context || size.width === 0 || image.width === 0) return;
    const density = (window.devicePixelRatio || 1) * pageZoom(canvas);
    canvas.width = Math.round(size.width * density);
    canvas.height = Math.round(size.height * density);
    context.setTransform(density, 0, 0, density, 0, 0);
    context.clearRect(0, 0, size.width, size.height);
    drawTurned(context, image, turns, placed.x, placed.y, placed.scale);
  }, [image, turns, placed.x, placed.y, placed.scale, size]);

  // React's wheel listener is passive; this one keeps the page still.
  useEffect(() => {
    const stage = stageRef.current;
    if (!stage) return;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      const pixels =
        event.deltaMode === WheelEvent.DOM_DELTA_LINE
          ? event.deltaY * WHEEL_LINE
          : event.deltaMode === WheelEvent.DOM_DELTA_PAGE
            ? event.deltaY * WHEEL_STEP
            : event.deltaY;
      latest.current.change((view) => ({
        ...view,
        zoom: view.zoom * 1.1 ** (-pixels / WHEEL_STEP),
      }));
    };
    stage.addEventListener("wheel", onWheel, { passive: false });
    return () => stage.removeEventListener("wheel", onWheel);
  }, []);

  /** Moves the image by (dx, dy) CSS pixels on the mask. */
  const pan = (dx: number, dy: number) =>
    change((view, crop) => ({
      ...view,
      cx: view.cx - (dx * crop.width) / mask.width,
      cy: view.cy - (dy * crop.height) / mask.height,
    }));

  const distance = () => {
    const [a, b] = [...pointers.current.values()];
    return a && b ? Math.hypot(a.x - b.x, a.y - b.y) : 0;
  };

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (held || (event.pointerType === "mouse" && event.button !== 0)) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    pointers.current.set(event.pointerId, {
      x: event.clientX,
      y: event.clientY,
    });
    if (pointers.current.size === 2)
      pinch.current = { distance: distance(), zoom: latest.current.zoom };
  };
  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const last = pointers.current.get(event.pointerId);
    if (!last) return;
    const now = { x: event.clientX, y: event.clientY };
    pointers.current.set(event.pointerId, now);
    const started = pinch.current;
    if (started && pointers.current.size === 2) {
      const ratio = started.distance > 0 ? distance() / started.distance : 1;
      change((view) => ({ ...view, zoom: started.zoom * ratio }));
      return;
    }
    if (pointers.current.size !== 1) return;
    const factor = pageZoom(event.currentTarget);
    pan((now.x - last.x) / factor, (now.y - last.y) / factor);
  };
  const onPointerEnd = (event: PointerEvent<HTMLDivElement>) => {
    pointers.current.delete(event.pointerId);
    if (pointers.current.size < 2) pinch.current = null;
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const step = { x: ARROW_STEP * mask.width, y: ARROW_STEP * mask.height };
    switch (event.key) {
      case "ArrowLeft":
        pan(-step.x, 0);
        break;
      case "ArrowRight":
        pan(step.x, 0);
        break;
      case "ArrowUp":
        pan(0, -step.y);
        break;
      case "ArrowDown":
        pan(0, step.y);
        break;
      case "+":
      case "=":
        change((view) => ({ ...view, zoom: view.zoom * ZOOM_KEY_STEP }));
        break;
      case "-":
        change((view) => ({ ...view, zoom: view.zoom / ZOOM_KEY_STEP }));
        break;
      default:
        return;
    }
    event.preventDefault();
  };

  return (
    <div
      ref={stageRef}
      role="group"
      aria-label={label}
      aria-describedby={describedBy}
      tabIndex={0}
      className="image-crop__stage"
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerEnd}
      onPointerCancel={onPointerEnd}
      onKeyDown={onKeyDown}
    >
      <canvas ref={canvasRef} className="image-crop__canvas" />
      <div
        className="image-crop__mask"
        data-shape={target.shape}
        style={
          {
            left: mask.x,
            top: mask.y,
            width: mask.width,
            height: mask.height,
            "--image-crop-scale": mask.width / 64,
          } as CSSProperties
        }
      >
        {onCrop ? (
          <CropEdges
            source={turnedSize(image, turns)}
            rect={rect}
            placed={placed}
            onCrop={onCrop}
            onHold={(on) => setHeld(on ? placed : null)}
          />
        ) : null}
      </div>
    </div>
  );
}

/** What moves the edges of a free crop. The corners move two at once, for a
 *  pointer only: the keyboard has each edge. */
const EDGES = [
  { x: -1, y: 0, label: "crop.left" },
  { x: 1, y: 0, label: "crop.right" },
  { x: 0, y: -1, label: "crop.top" },
  { x: 0, y: 1, label: "crop.bottom" },
] as const;
const CORNERS = [
  { x: -1, y: -1 },
  { x: 1, y: -1 },
  { x: -1, y: 1 },
  { x: 1, y: 1 },
] as const;

function CropEdges({
  source,
  rect,
  placed,
  onCrop,
  onHold,
}: {
  source: Size;
  rect: CropRect;
  placed: Placed;
  onCrop: (rect: CropRect) => void;
  onHold: (held: boolean) => void;
}) {
  const t = useT(common);
  const start = useRef<{ x: number; y: number; rect: CropRect } | null>(null);
  const drag = (edges: Edges) => ({
    onPointerDown: (event: PointerEvent<HTMLElement>) => {
      // Not the picture under it.
      event.stopPropagation();
      if (
        start.current ||
        (event.pointerType === "mouse" && event.button !== 0)
      )
        return;
      event.currentTarget.setPointerCapture(event.pointerId);
      start.current = { x: event.clientX, y: event.clientY, rect };
      onHold(true);
    },
    onPointerMove: (event: PointerEvent<HTMLElement>) => {
      const from = start.current;
      if (!from || !event.currentTarget.hasPointerCapture(event.pointerId))
        return;
      const scale = placed.scale * pageZoom(event.currentTarget);
      onCrop(
        moveEdges(
          source,
          from.rect,
          edges,
          (event.clientX - from.x) / scale,
          (event.clientY - from.y) / scale,
        ),
      );
    },
    // However it ends: up, cancelled, or the handle gone.
    onLostPointerCapture: () => {
      start.current = null;
      onHold(false);
    },
  });
  const step = (edges: Edges) => (event: KeyboardEvent) => {
    const x =
      Number(event.key === "ArrowRight") - Number(event.key === "ArrowLeft");
    const y =
      Number(event.key === "ArrowDown") - Number(event.key === "ArrowUp");
    if (x === 0 && y === 0) return;
    event.preventDefault();
    event.stopPropagation();
    onCrop(
      moveEdges(
        source,
        rect,
        edges,
        x * ARROW_STEP * rect.width,
        y * ARROW_STEP * rect.height,
      ),
    );
  };
  return (
    <>
      {EDGES.map(({ label, ...edges }) => {
        const at = edges.x
          ? (rect.x + (edges.x > 0 ? rect.width : 0)) / source.width
          : (rect.y + (edges.y > 0 ? rect.height : 0)) / source.height;
        return (
          <div
            key={label}
            role="slider"
            tabIndex={0}
            aria-label={t(label)}
            aria-orientation={edges.x ? "horizontal" : "vertical"}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(at * 100)}
            className="image-crop__edge"
            data-edge={label.slice("crop.".length)}
            onKeyDown={step(edges)}
            {...drag(edges)}
          />
        );
      })}
      {CORNERS.map((edges) => (
        <div
          key={`${edges.x} ${edges.y}`}
          className="image-crop__corner"
          data-x={edges.x}
          data-y={edges.y}
          {...drag(edges)}
        />
      ))}
    </>
  );
}
