// The tools of the whiteboard (docs/native/ui-whiteboard.md §3).

import {
  ArrowToolIcon,
  EraserIcon,
  MoveIcon,
  NoteIcon,
  PenIcon,
  RectangleIcon,
} from "../components/Icons.tsx";

/** `draws`: puts something new on the board. `strokes`: in one of the three
 * sizes. */
export const TOOLS = [
  { id: "move", key: "V", Icon: MoveIcon, draws: false, strokes: false },
  { id: "pen", key: "P", Icon: PenIcon, draws: true, strokes: true },
  { id: "note", key: "N", Icon: NoteIcon, draws: true, strokes: false },
  { id: "rect", key: "R", Icon: RectangleIcon, draws: true, strokes: true },
  { id: "arrow", key: "A", Icon: ArrowToolIcon, draws: true, strokes: true },
  { id: "eraser", key: "E", Icon: EraserIcon, draws: false, strokes: false },
] as const;
export type Tool = (typeof TOOLS)[number]["id"];

export const toolOf = (id: Tool) => TOOLS.find((tool) => tool.id === id)!;

export const toolFor = (key: string): Tool | undefined =>
  TOOLS.find((tool) => tool.key === key.toUpperCase())?.id;

/** DOM ids of what the focus returns to: tool buttons and note stops. */
export const toolButtonId = (id: Tool) => `whiteboard-tool-${id}`;
export const noteStopId = (id: string) => `whiteboard-note-${id}`;
