// The floating bars at the bottom of the whiteboard: the tools with colour
// and stroke, and the zoom (docs/native/ui-whiteboard.md §2, §3).

import {
  FitIcon,
  MinusIcon,
  PlusIcon,
  UndoIcon,
} from "../components/Icons.tsx";
import { isMac, keyNames } from "../components/shellShortcuts.ts";
import { IconButton } from "../components/ui/IconButton.tsx";
import { useT } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import {
  COLORS,
  SIZES,
  STROKES,
  type BoardColor,
  type StrokeSize,
} from "./elements.ts";
import { COLOR_TOKENS } from "./paint.ts";
import { toolButtonId, toolOf, TOOLS, type Tool } from "./toolset.ts";

export function ToolBar({
  tool,
  onTool,
  color,
  onColor,
  size,
  onSize,
  full,
  canUndo,
  onUndo,
  readOnly,
}: {
  tool: Tool;
  /** `keyboard`: pressed with Enter, Space or a screen reader. */
  onTool: (tool: Tool, keyboard: boolean) => void;
  color: BoardColor;
  onColor: (color: BoardColor) => void;
  size: StrokeSize;
  onSize: (size: StrokeSize) => void;
  full: boolean;
  canUndo: boolean;
  onUndo: () => void;
  /** Why the user cannot draw: only the move tool shows, with this. */
  readOnly: string | null;
}) {
  const t = useT(servers);
  const mac = isMac();
  const { mod } = keyNames(mac);
  const undoKey = mac ? `${mod}Z` : `${mod}+Z`; // i18n-ok
  const tools = readOnly ? TOOLS.slice(0, 1) : TOOLS;
  return (
    <div className="whiteboard-bar">
      <div role="group" aria-label={t("whiteboard.tools")}>
        {tools.map(({ id, key, Icon, ...kind }) => {
          const label = t(`whiteboard.tool.${id}`);
          return (
            <IconButton
              key={id}
              id={toolButtonId(id)}
              size="sm"
              label={label}
              title={`${label} (${key})`}
              aria-keyshortcuts={key}
              icon={<Icon size={18} />}
              pressed={tool === id}
              disabled={full && kind.draws}
              onClick={(event) => onTool(id, event.detail === 0)}
            />
          );
        })}
      </div>
      {readOnly ? (
        <p className="whiteboard-bar__reason">{readOnly}</p>
      ) : (
        <>
          <div
            role="group"
            aria-label={t("whiteboard.colors")}
            data-idle={!toolOf(tool).draws}
          >
            {COLORS.map((name) => (
              <IconButton
                key={name}
                size="sm"
                className="whiteboard-swatch"
                label={t(`whiteboard.color.${name}`)}
                icon={
                  <span style={{ background: `var(${COLOR_TOKENS[name]})` }} />
                }
                pressed={color === name}
                onClick={() => onColor(name)}
              />
            ))}
          </div>
          <div
            role="group"
            aria-label={t("whiteboard.sizes")}
            data-idle={!toolOf(tool).strokes}
          >
            {SIZES.map((name) => (
              <IconButton
                key={name}
                size="sm"
                className="whiteboard-stroke"
                label={t(`whiteboard.size.${name}`)}
                icon={<span style={{ height: STROKES[name] }} />}
                pressed={size === name}
                disabled={!toolOf(tool).strokes}
                onClick={() => onSize(name)}
              />
            ))}
          </div>
          <IconButton
            size="sm"
            label={t("whiteboard.undo")}
            title={`${t("whiteboard.undo")} (${undoKey})`}
            aria-keyshortcuts={mac ? "Meta+Z" : "Control+Z"}
            icon={<UndoIcon size={18} />}
            disabled={!canUndo}
            onClick={onUndo}
          />
        </>
      )}
    </div>
  );
}

export function ZoomBar({
  scale,
  onStep,
  onReset,
  onShowAll,
}: {
  scale: number;
  onStep: (way: 1 | -1) => void;
  onReset: () => void;
  onShowAll: () => void;
}) {
  const t = useT(servers);
  const percent = Math.round(scale * 100);
  return (
    <div
      className="whiteboard-bar"
      role="group"
      aria-label={t("whiteboard.zoom")}
    >
      <IconButton
        size="sm"
        label={t("whiteboard.zoomOut")}
        icon={<MinusIcon size={16} />}
        onClick={() => onStep(-1)}
      />
      <button
        type="button"
        className="whiteboard-percent"
        aria-label={t("whiteboard.zoomReset", { percent })}
        onClick={onReset}
      >
        {t("whiteboard.percent", { percent })}
      </button>
      <IconButton
        size="sm"
        label={t("whiteboard.zoomIn")}
        icon={<PlusIcon size={16} />}
        onClick={() => onStep(1)}
      />
      <IconButton
        size="sm"
        label={t("whiteboard.showAll")}
        icon={<FitIcon size={16} />}
        onClick={onShowAll}
      />
    </div>
  );
}
