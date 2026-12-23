// Draws the whiteboard's shapes on a canvas, in the reader's theme
// (docs/native/ui-whiteboard.md §1).

import {
  COLORS,
  STROKES,
  type BoardColor,
  type Note,
  type Shape,
} from "./elements.ts";
import {
  arrowHead,
  boundsOf,
  boxesMeet,
  NOTE,
  noteHeightOf,
  wrapText,
  type Box,
  type Size,
  type View,
} from "./geometry.ts";

/** The custom property each colour stands for. */
export const COLOR_TOKENS: Record<BoardColor, string> = {
  text: "--lr-text",
  accent: "--lr-accent",
  red: "--lr-role-red",
  amber: "--lr-role-amber",
  green: "--lr-role-green",
  blue: "--lr-role-blue",
  violet: "--lr-role-violet",
};

export type Look = {
  colors: Record<BoardColor, string>;
  note: string;
  noteBorder: string;
  font: string;
};

/** The theme's colours and font as the element has them now. */
export function lookOf(element: HTMLElement): Look {
  const probe = document.createElement("span");
  element.append(probe);
  const style = getComputedStyle(probe);
  const color = (token: string) => {
    probe.style.color = `var(${token})`;
    return style.color;
  };
  const look = {
    colors: Object.fromEntries(
      COLORS.map((name) => [name, color(COLOR_TOKENS[name])]),
    ) as Record<BoardColor, string>,
    note: color("--lr-elevated"),
    noteBorder: color("--lr-border-strong"),
    font: style.fontFamily,
  };
  probe.remove();
  return look;
}

/** How a font sets the notes, and the boxes that follow from it. */
export class Layout {
  private readonly context = document.createElement("canvas").getContext("2d")!;
  private readonly notes = new WeakMap<Note, string[]>();
  private readonly boxes = new WeakMap<Shape, Box>();
  /** From a line's top to its baseline, as CSS places it. */
  readonly baseline: number;

  constructor(readonly font: string) {
    this.context.font = `${NOTE.font}px ${font}`;
    const { fontBoundingBoxAscent: up, fontBoundingBoxDescent: down } =
      this.context.measureText("x");
    this.baseline = (NOTE.line - up - down) / 2 + up;
  }

  linesOf(note: Note): string[] {
    let lines = this.notes.get(note);
    if (!lines) {
      lines = wrapText(
        note.data.text,
        NOTE.width - NOTE.left - NOTE.right,
        (text) => this.context.measureText(text).width,
      );
      this.notes.set(note, lines);
    }
    return lines;
  }

  boxOf(shape: Shape): Box {
    let box = this.boxes.get(shape);
    if (!box) {
      box = boundsOf(shape, (note) => noteHeightOf(this.linesOf(note).length));
      this.boxes.set(shape, box);
    }
    return box;
  }
}

function drawNote(
  context: CanvasRenderingContext2D,
  note: Note,
  look: Look,
  layout: Layout,
): void {
  const { x, y, w, h } = layout.boxOf(note);
  context.save();
  context.beginPath();
  context.roundRect(x, y, w, h, 6);
  context.fillStyle = look.note;
  context.fill();
  context.clip();
  context.fillStyle = look.colors[note.data.color];
  context.fillRect(x, y, 4, h);
  context.restore();
  context.beginPath();
  context.roundRect(x + 0.5, y + 0.5, w - 1, h - 1, 5.5);
  context.strokeStyle = look.noteBorder;
  context.lineWidth = 1;
  context.stroke();
  context.fillStyle = look.colors.text;
  context.font = `${NOTE.font}px ${layout.font}`;
  layout
    .linesOf(note)
    .forEach((line, index) =>
      context.fillText(
        line,
        x + NOTE.left,
        y + NOTE.block + index * NOTE.line + layout.baseline,
      ),
    );
}

function drawShape(
  context: CanvasRenderingContext2D,
  shape: Shape,
  look: Look,
  layout: Layout,
): void {
  if (shape.kind === "note") return drawNote(context, shape, look, layout);
  context.strokeStyle = look.colors[shape.data.color];
  context.lineWidth = STROKES[shape.data.size];
  context.beginPath();
  switch (shape.kind) {
    case "pen": {
      const { points } = shape.data;
      // A canvas draws no caps on a line without length.
      if (points.length === 2) {
        context.arc(points[0], points[1], STROKES[shape.data.size] / 2, 0, 7);
        context.fillStyle = look.colors[shape.data.color];
        context.fill();
        return;
      }
      context.moveTo(points[0], points[1]);
      for (let i = 2; i < points.length; i += 2)
        context.lineTo(points[i], points[i + 1]);
      break;
    }
    case "rect":
      context.rect(shape.data.x, shape.data.y, shape.data.w, shape.data.h);
      break;
    case "arrow": {
      const { x, y, x2, y2 } = shape.data;
      const [left, right] = arrowHead(shape);
      context.moveTo(x, y);
      context.lineTo(x2, y2);
      context.moveTo(left.x, left.y);
      context.lineTo(x2, y2);
      context.lineTo(right.x, right.y);
      break;
    }
  }
  context.stroke();
}

/** Draws `shapes`, the first at the bottom, on a canvas `size` large in CSS
 * px, which has `density` pixels for each of them. */
export function paint(
  canvas: HTMLCanvasElement,
  shapes: Iterable<Shape>,
  {
    view,
    size,
    density,
    look,
    layout,
  }: { view: View; size: Size; density: number; look: Look; layout: Layout },
): void {
  const context = canvas.getContext("2d")!;
  context.setTransform(1, 0, 0, 1, 0, 0);
  context.clearRect(0, 0, canvas.width, canvas.height);
  const scale = view.scale * density;
  context.setTransform(scale, 0, 0, scale, -view.x * scale, -view.y * scale);
  context.lineCap = "round";
  context.lineJoin = "round";
  const seen = {
    x: view.x,
    y: view.y,
    w: size.width / view.scale,
    h: size.height / view.scale,
  };
  for (const shape of shapes)
    if (boxesMeet(layout.boxOf(shape), seen))
      drawShape(context, shape, look, layout);
}
