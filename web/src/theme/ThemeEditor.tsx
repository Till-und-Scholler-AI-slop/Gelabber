import { useRef, useState } from "react";

import { MoreIcon } from "../components/Icons.tsx";
import { RowMenu } from "../components/RowMenu.tsx";
import {
  SelectRow,
  SettingRow,
  SettingsFold,
  SettingsGroup,
  StripRow,
  SwitchRow,
} from "../components/SettingsRows.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Input } from "../components/ui/Input.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { themes } from "../i18n/catalogs/themes.ts";
import { themesBusy, useAccountThemes } from "./account.ts";
import { ColorField } from "./ColorField.tsx";
import { saveTheme } from "./device.ts";
import { confirmDiscardThemeDraft } from "./discardDraft.ts";
import {
  canSave,
  COLOR_KEYS,
  contrastIssues,
  firstGradient,
  fixContrast,
  GRADIENT_ANGLES,
  GRADIENT_FROM,
  GRADIENT_KEYS,
  isHighContrast,
  randomColors,
  SIDEBAR_COLOR_KEYS,
  THEME_STYLES,
  withGradient,
  withSidebarColors,
  type Gradient,
  type GradientKey,
  type ThemeDefinition,
  type ThemeMode,
  type ThemeStyle,
} from "./model.ts";
import {
  closeDraft,
  draftChanged,
  editDraft,
  previewTheme,
  useThemePreview,
} from "./preview.ts";
import { ThemePreview } from "./ThemePreview.tsx";

type ColorKey = (typeof COLOR_KEYS | typeof SIDEBAR_COLOR_KEYS)[number];

/** The colours that make most of a theme; the others fold. */
const MAIN_COLORS = ["accent", "background", "text"] as const;
const MORE_COLORS = COLOR_KEYS.filter(
  (key) => !(MAIN_COLORS as readonly string[]).includes(key),
);

/** One's own theme, changed in place of the gallery. */
export function ThemeEditor({
  draft,
  onSaved,
  onExport,
  onSend,
}: {
  draft: ThemeDefinition;
  onSaved: () => void;
  onExport: (theme: ThemeDefinition) => void;
  onSend: (theme: ThemeDefinition) => void;
}) {
  const t = useT(themes);
  const tc = useT(common);
  const state = useAccountThemes();
  const triedOn = useThemePreview((s) => s.preview?.kind === "draft");
  const more = useRef<HTMLButtonElement>(null);
  const [menu, setMenu] = useState(false);
  const issues = contrastIssues(draft);
  const name = draft.name.trim();
  const flat = isHighContrast(draft);
  const color = (key: ColorKey) => {
    const value = draft.colors[key];
    return value ? (
      <SettingRow key={key} label={t(`color.${key}`)}>
        <ColorField
          name={t(`color.${key}`)}
          value={value}
          onChange={(color) =>
            editDraft({ ...draft, colors: { ...draft.colors, [key]: color } })
          }
        />
      </SettingRow>
    ) : null;
  };
  const gradient = (key: GradientKey) => {
    const now = flat ? undefined : draft.gradients?.[key];
    const area = t(`color.${GRADIENT_FROM[key]}`);
    const edit = (next: Gradient | null) =>
      editDraft(withGradient(draft, key, next));
    return (
      <div key={key}>
        <SwitchRow
          label={t(`gradient.${key}`)}
          disabled={flat}
          checked={now !== undefined}
          onChange={(on) => edit(on ? firstGradient(draft, key) : null)}
        />
        {now ? (
          <>
            <SettingRow label={t("gradient.second")}>
              <ColorField
                name={t("gradient.to", { name: area })}
                value={now.to}
                onChange={(to) => edit({ ...now, to })}
              />
            </SettingRow>
            <SelectRow
              label={t("gradient.angle", { name: area })}
              options={GRADIENT_ANGLES.map((angle) => ({
                value: String(angle),
                label: t(`gradient.angle${angle}`),
              }))}
              value={String(now.angle)}
              onChange={(angle) =>
                edit({ ...now, angle: Number(angle) as Gradient["angle"] })
              }
            />
          </>
        ) : null}
      </div>
    );
  };
  return (
    <form
      className="theme-editor"
      aria-label={t("editor.title")}
      onSubmit={async (event) => {
        event.preventDefault();
        if (await saveTheme(draft)) {
          closeDraft();
          onSaved();
        }
      }}
    >
      <ThemePreview theme={draft} />
      {issues.length > 0 ? (
        <div className="theme-contrast" role="status">
          <strong>{t("contrast.title")}</strong>
          {issues.map((issue) => (
            <p key={issue}>{issue}</p>
          ))}
          {canSave(draft) ? null : <p>{t("gradient.blocked")}</p>}
          <Button size="sm" onClick={() => editDraft(fixContrast(draft))}>
            {t("contrast.fix")}
          </Button>
        </div>
      ) : null}
      <SettingRow label={t("editor.name")} htmlFor="theme-name">
        <Input
          id="theme-name"
          required
          maxLength={60}
          value={draft.name}
          onChange={(event) =>
            editDraft({ ...draft, name: event.target.value })
          }
        />
      </SettingRow>
      <StripRow<ThemeMode>
        label={t("editor.mode")}
        options={(["light", "dark"] as const).map((value) => ({
          value,
          label: t(`mode.${value}`),
        }))}
        value={draft.mode}
        onChange={(mode) => editDraft({ ...draft, mode })}
      />
      <StripRow<ThemeStyle>
        label={t("editor.style")}
        options={THEME_STYLES.map((value) => ({
          value,
          label: t(`style.${value}`),
        }))}
        value={draft.style}
        onChange={(style) => editDraft({ ...draft, style })}
      />
      {MAIN_COLORS.map(color)}
      <div className="setting-actions">
        <Button size="sm" onClick={() => editDraft(randomColors(draft))}>
          {t("action.random")}
        </Button>
      </div>
      <SettingsFold setting="colors" title={t("editor.colors")}>
        {MORE_COLORS.map(color)}
        <SwitchRow
          label={t("editor.sidebars")}
          checked={draft.colors.sidebarText !== undefined}
          onChange={(on) => editDraft(withSidebarColors(draft, on))}
        />
        {SIDEBAR_COLOR_KEYS.map(color)}
        <SettingsGroup
          title={t("editor.gradients")}
          hint={flat ? t("gradient.highContrast") : null}
        >
          {GRADIENT_KEYS.map(gradient)}
        </SettingsGroup>
      </SettingsFold>
      <div className="theme-editor-bar">
        <IconButton
          ref={more}
          size="sm"
          label={t("editor.menu")}
          icon={<MoreIcon size={18} />}
          aria-haspopup="menu"
          aria-expanded={menu}
          onClick={() => setMenu((now) => !now)}
        />
        <RowMenu
          open={menu}
          onClose={() => setMenu(false)}
          anchor={more}
          label={t("editor.menu")}
          placement="top-start"
          entries={[
            {
              kind: "item",
              label: t("action.tryOn"),
              disabled: triedOn,
              onSelect: () => previewTheme({ kind: "draft" }),
            },
            {
              kind: "item",
              label: t("action.export"),
              disabled: !name,
              onSelect: () => onExport({ ...draft, name }),
            },
            {
              kind: "item",
              label: t("action.send"),
              disabled: !name,
              onSelect: () => onSend({ ...draft, name }),
            },
          ]}
        />
        <Button
          variant="ghost"
          onClick={async () => {
            const { draft: now } = useThemePreview.getState();
            if (!draftChanged(now) || (await confirmDiscardThemeDraft()))
              closeDraft();
          }}
        >
          {tc("cancel")}
        </Button>
        <Button
          variant="primary"
          type="submit"
          disabled={themesBusy(state) || !name || !canSave(draft)}
        >
          {t("editor.save")}
        </Button>
      </div>
    </form>
  );
}
