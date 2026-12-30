import type { ThemeDefinition } from "./model.ts";
import { themeName } from "./presets.ts";
import { ThemeSwatch } from "./ThemePreview.tsx";

/** A theme on its card in a chat: its colours and its name. */
export function ThemeFace({ theme }: { theme: ThemeDefinition }) {
  return (
    <>
      <ThemeSwatch theme={theme} />
      <strong className="theme-tile-name">{themeName(theme)}</strong>
    </>
  );
}
