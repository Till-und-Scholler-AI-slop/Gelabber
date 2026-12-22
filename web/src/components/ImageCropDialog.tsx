// "Bild zuschneiden" (GEL-328): where a picked picture is cut before it is
// uploaded. Drag, pinch, the wheel, the arrow keys, + and - and the slider
// move and zoom it under a mask the shape of where it is shown.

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
import { Modal } from "./Modal.tsx";
import { Button } from "./ui/Button.tsx";
import "./imageCrop.css";

/** The stage the mask sizes were drawn for; a narrower one scales them. */
const STAGE_WIDTH = 400;
/** The box the mask fits the target's aspect ratio into on that stage. */
const MASK_BOX = { width: 360, height: 240 };
/** An arrow key moves the image as a drag of this share of the mask. */
const ARROW_STEP = 0.05;
const ZOOM_KEY_STEP = 1.25;
/** Wheel pixels per zoom step of 1.1; a line counts as a third of a notch. */
const WHEEL_STEP = 100;
const WHEEL_LINE = 100 / 3;

type Size = { width: number; height: number };
type Change = (view: CropView, rect: CropRect) => CropView;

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
  const zoomId = useId();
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
          <div className="image-crop__zoom">
            <label htmlFor={zoomId} className="ui-label">
              {t("crop.zoom")}
            </label>
            <input
              id={zoomId}
              type="range"
              className="lr-range"
              min={ZOOM_MIN}
              max={ZOOM_MAX}
              step="any"
              value={current.zoom}
              style={
                {
                  "--lr-range-value": `${((current.zoom - ZOOM_MIN) / (ZOOM_MAX - ZOOM_MIN)) * 100}%`,
                } as CSSProperties
              }
              onChange={(event) => {
                const zoom = Number(event.target.value);
                change((from) => ({ ...from, zoom }));
              }}
            />
          </div>
        </div>
      ) : null}
    </Modal>
  );
}

/** Where the mask sits on a stage of `stage`, in CSS pixels. */
function maskOf(stage: Size, target: CropTarget) {
  const scale = stage.width / STAGE_WIDTH;
  const fit = Math.min(
    (MASK_BOX.width * scale) / target.width,
    (MASK_BOX.height * scale) / target.height,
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

function CropStage({
  image,
  target,
  rect,
  zoom,
  change,
  label,
  describedBy,
}: {
  image: ImageBitmap;
  target: CropTarget;
  rect: CropRect;
  zoom: number;
  change: (next: Change) => void;
  label: string;
  describedBy: string;
}) {
  const stageRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState<Size>({ width: 0, height: 0 });
  const mask = maskOf(size, target);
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
    const measure = () => {
      const box = stage.getBoundingClientRect();
      setSize((previous) =>
        previous.width === box.width && previous.height === box.height
          ? previous
          : { width: box.width, height: box.height },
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
    const density = window.devicePixelRatio || 1;
    canvas.width = Math.round(size.width * density);
    canvas.height = Math.round(size.height * density);
    context.setTransform(density, 0, 0, density, 0, 0);
    context.clearRect(0, 0, size.width, size.height);
    const scale = mask.width / rect.width;
    context.imageSmoothingQuality = "high";
    context.drawImage(
      image,
      mask.x - rect.x * scale,
      mask.y - rect.y * scale,
      image.width * scale,
      image.height * scale,
    );
  }, [image, rect.x, rect.y, rect.width, mask.x, mask.y, mask.width, size]);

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
    if (event.pointerType === "mouse" && event.button !== 0) return;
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
    if (pointers.current.size === 1) pan(now.x - last.x, now.y - last.y);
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
      />
    </div>
  );
}
