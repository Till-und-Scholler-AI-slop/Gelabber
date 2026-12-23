import { useEffect, useRef, useState } from "react";
import { CheckIcon, ScreenIcon } from "../components/Icons.tsx";
import { useBlocker } from "@tanstack/react-router";
import { confirmAction } from "../components/confirm.ts";
import { Button } from "../components/ui/Button.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { Input } from "../components/ui/Input.tsx";
import { Select } from "../components/ui/Select.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import type { InlineStatusValue } from "../components/ui/useInlineStatus.ts";
import { ChipGroup } from "../components/ui/ChipGroup.tsx";
import { nextChipIndex } from "../components/ui/chipKeys.ts";
import { T, translate, useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { themes } from "../i18n/catalogs/themes.ts";
import { randomUuid } from "../lib/uuid.ts";
import { blockThemeLeave, confirmDiscardThemeDraft } from "./discardDraft.ts";
import {
  BUILTIN_THEMES,
  themeName,
  themeShown,
  themeTitle,
} from "./presets.ts";
import {
  canSave,
  COLOR_KEYS,
  contrastIssues,
  firstGradient,
  fixContrast,
  GRADIENT_ANGLES,
  GRADIENT_FROM,
  GRADIENT_KEYS,
  importTheme,
  isHighContrast,
  MAX_IMPORT_BYTES,
  MAX_THEMES,
  randomColors,
  SIDEBAR_COLOR_KEYS,
  withGradient,
  withSidebarColors,
  type Gradient,
  type GradientKey,
  type ThemeDefinition,
  type ThemeMode,
} from "./model.ts";
import {
  changeTheme,
  discardPendingTheme,
  retryThemes,
  syncThemes,
  themesBusy,
  useAccountThemes,
} from "./account.ts";
import {
  chooseTheme,
  ownThemeId,
  saveTheme,
  setDeviceTheme,
  useDeviceTheme,
} from "./device.ts";
import {
  closeDraft,
  draftChanged,
  editDraft,
  endThemePreview,
  openDraft,
  previewTheme,
  useThemePreview,
} from "./preview.ts";
import { ColorField } from "./ColorField.tsx";
import { SendThemeDialog } from "./SendThemeDialog.tsx";
import { ThemeFace } from "./ThemeFace.tsx";
import { themeFile } from "./themeFile.ts";
import { dismissContrastHint, useContrastOffer } from "./contrast.ts";
import { ThemePreview } from "./ThemePreview.tsx";
import "./themes.css";

// Their names are the `themes` catalog's `color.<key>`, `style.<style>` and
// `filter.<filter>`.
const STYLES = ["clear", "soft", "terminal"] as const;
const FILTERS = ["all", "light", "dark", "own"] as const;
type Filter = (typeof FILTERS)[number];
const MODES = ["light", "dark"] as const satisfies readonly ThemeMode[];
const systemDark = () => matchMedia("(prefers-color-scheme: dark)").matches;
function copyTheme(theme: ThemeDefinition): ThemeDefinition {
  return {
    ...theme,
    id: `custom-${randomUuid()}`,
    name: translate(themes, "copy.name", {
      name: themeName(theme).slice(0, 48),
    }),
    colors: { ...theme.colors },
  };
}
function exportTheme(theme: ThemeDefinition) {
  const file = themeFile(theme);
  const url = URL.createObjectURL(file);
  const link = document.createElement("a");
  link.href = url;
  link.download = file.name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export function ThemesPanel() {
  const t = useT(themes);
  const tc = useT(common);
  const state = useAccountThemes();
  const [filter, setFilter] = useState<Filter>("all");
  const [sending, setSending] = useState<ThemeDefinition | null>(null);
  const { preview, draft: opened } = useThemePreview();
  const draft = opened?.theme ?? null;
  const [notice, setNotice] = useState<InlineStatusValue>(null);
  const file = useRef<HTMLInputElement>(null);
  const cards = useRef<(HTMLButtonElement | null)[]>([]);
  const all = [...BUILTIN_THEMES, ...state.doc.customThemes];
  // What this device shows: its own theme, else the account's.
  const deviceTheme = useDeviceTheme((s) => s.id);
  const own = ownThemeId(state.doc, deviceTheme);
  const active = own ?? state.doc.active;
  const selected = preview?.kind === "listed" ? preview.id : active;
  const chosen = themeShown(selected, state.doc, systemDark());
  const shown = draft ?? chosen;
  const offer = useContrastOffer(themeShown(active, state.doc, systemDark()));
  const dirty = draftChanged(opened);
  const blocked = themesBusy(state);
  const issues = contrastIssues(shown);
  const canCreate = state.doc.customThemes.length < MAX_THEMES;
  const options: { id: string; theme: ThemeDefinition | null }[] = [
    ...(filter === "all" ? [{ id: "system", theme: null }] : []),
    ...all
      .filter(
        (t) =>
          filter === "all" ||
          (filter === "own" ? t.id.startsWith("custom-") : t.mode === filter),
      )
      .map((theme) => ({ id: theme.id, theme })),
  ];
  const checkedIndex = options.findIndex((option) => option.id === selected);
  useBlocker({
    // A draft tried on comes along; any other ends here.
    shouldBlockFn: async () => {
      if (preview?.kind === "draft") return false;
      if (await blockThemeLeave(dirty)) return true;
      closeDraft();
      return false;
    },
    enableBeforeUnload: dirty,
  });
  useEffect(() => {
    void syncThemes();
  }, []);
  const abandon = async () => !dirty || (await confirmDiscardThemeDraft());
  const open = async (theme: ThemeDefinition, isNew: boolean) => {
    if (!(await abandon())) return;
    openDraft(theme, isNew ? null : theme);
    setNotice(null);
  };
  // Choosing only previews: no scrolling, and focus stays on the card.
  const choose = async (id: string) => {
    if (!(await abandon())) return;
    closeDraft();
    if (id === active) endThemePreview();
    else previewTheme({ kind: "listed", id });
    setNotice(null);
  };
  const use = async (theme: ThemeDefinition) => {
    if (!(await abandon())) return;
    if (await chooseTheme(theme.id, state.doc)) {
      closeDraft();
      endThemePreview();
      setNotice({
        tone: "success",
        message: t("notice.applied", { name: themeName(theme) }),
      });
    } else setNotice({ tone: "error", message: tc("notSaved") });
  };
  const chooseSystem = async (mode: ThemeMode, id: string) => {
    // Not disabled while a choice saves: the select would lose the focus.
    if (state.status === "saving") return;
    const system = { ...state.doc.system, [mode]: id };
    setNotice(
      (await changeTheme({ kind: "system", system }))
        ? { tone: "success", message: tc("saved") }
        : { tone: "error", message: tc("notSaved") },
    );
  };
  const chooseServerAccents = async (on: boolean) => {
    if (state.status === "saving") return;
    setNotice(
      (await changeTheme({ kind: "serverAccents", on }))
        ? { tone: "success", message: tc("saved") }
        : { tone: "error", message: tc("notSaved") },
    );
  };
  const colorField = (
    key: (typeof COLOR_KEYS | typeof SIDEBAR_COLOR_KEYS)[number],
  ) => {
    const value = draft?.colors[key];
    return draft && value ? (
      <ColorField
        key={key}
        name={t(`color.${key}`)}
        value={value}
        onChange={(color) =>
          editDraft({ ...draft, colors: { ...draft.colors, [key]: color } })
        }
      />
    ) : null;
  };
  const gradientFields = (theme: ThemeDefinition, key: GradientKey) => {
    const flat = isHighContrast(theme);
    const gradient = flat ? undefined : theme.gradients?.[key];
    const name = t(`color.${GRADIENT_FROM[key]}`);
    const edit = (next: Gradient | null) =>
      editDraft(withGradient(theme, key, next));
    return (
      <div key={key}>
        <Switch
          label={t(`gradient.${key}`)}
          description={flat ? t("gradient.highContrast") : undefined}
          disabled={flat}
          checked={gradient !== undefined}
          onChange={(e) =>
            edit(e.target.checked ? firstGradient(theme, key) : null)
          }
        />
        {gradient && (
          <div className="theme-color-grid theme-more-colors">
            <ColorField
              name={t("gradient.to", { name })}
              value={gradient.to}
              onChange={(to) => edit({ ...gradient, to })}
            />
            <label>
              {t("gradient.angle", { name })}
              <Select
                value={gradient.angle}
                onChange={(e) =>
                  edit({
                    ...gradient,
                    angle: Number(e.target.value) as Gradient["angle"],
                  })
                }
              >
                {GRADIENT_ANGLES.map((angle) => (
                  <option key={angle} value={angle}>
                    {t(`gradient.angle${angle}`)}
                  </option>
                ))}
              </Select>
            </label>
          </div>
        )}
      </div>
    );
  };
  return (
    <div className="themes-panel">
      <div className="themes-toolbar">
        <div className="themes-actions">
          <Button
            size="sm"
            disabled={!canCreate || blocked}
            onClick={() => open(copyTheme(chosen), true)}
          >
            {t("action.copy")}
          </Button>
          <Button
            size="sm"
            disabled={!canCreate || blocked}
            onClick={() => file.current?.click()}
          >
            {t("action.import")}
          </Button>
        </div>
      </div>
      <input
        ref={file}
        className="theme-file"
        type="file"
        accept=".json,.gelabber-theme.json,application/json"
        aria-label={t("action.importLabel")}
        onChange={async (e) => {
          const selectedFile = e.target.files?.[0];
          e.target.value = "";
          if (!selectedFile) return;
          if (selectedFile.size > MAX_IMPORT_BYTES) {
            setNotice({
              tone: "error",
              message: t("error.fileTooLarge"),
            });
            return;
          }
          try {
            const theme = importTheme(await selectedFile.text());
            void open(theme, true);
          } catch (error) {
            setNotice({
              tone: "error",
              message:
                error instanceof Error
                  ? error.message
                  : t("notice.importFailed"),
            });
          }
        }}
      />
      {(state.error || state.status === "saving") && (
        <div className="themes-sync" role="status">
          <span>
            {state.status === "saving" ? t("sync.saving") : state.error}
          </span>
          {state.status !== "saving" && (
            <div className="themes-actions">
              <Button size="sm" onClick={() => void retryThemes()}>
                {state.pending ? t("action.retryApply") : tc("tryAgain")}
              </Button>
              {state.pending && (
                <Button
                  size="sm"
                  onClick={async () => {
                    if (
                      await confirmAction({
                        title: t("discardPending.title"),
                        message: t("discardPending.message"),
                        confirmLabel: t("action.loadSaved"),
                      })
                    )
                      void discardPendingTheme();
                  }}
                >
                  {t("action.loadSaved")}
                </Button>
              )}
            </div>
          )}
        </div>
      )}
      {offer && (
        <div className="themes-sync" role="status">
          <span>{t("contrastHint.text")}</span>
          <div className="themes-actions">
            <Button size="sm" disabled={blocked} onClick={() => use(offer)}>
              {t("contrastHint.use", { name: themeName(offer) })}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => dismissContrastHint()}
            >
              {t("contrastHint.dismiss")}
            </Button>
          </div>
        </div>
      )}
      <Switch
        className="themes-device"
        label={t("device.label")}
        description={
          own === null
            ? t("device.off")
            : t("device.on", { name: themeTitle(state.doc.active, state.doc) })
        }
        checked={own !== null}
        onChange={(event) => {
          setDeviceTheme(event.target.checked ? active : null);
          if (preview?.kind === "listed") endThemePreview();
          setNotice(null);
        }}
      />
      <Switch
        className="themes-device"
        label={t("serverAccents.label")}
        description={t("serverAccents.hint")}
        checked={state.doc.useServerAccents}
        disabled={blocked && state.status !== "saving"}
        onChange={(event) => void chooseServerAccents(event.target.checked)}
      />
      <InlineStatus className="themes-notice" status={notice} />
      <ChipGroup
        className="themes-filter"
        label={t("filter.label")}
        options={FILTERS.map((value) => ({
          value,
          label: t(`filter.${value}`),
        }))}
        value={filter}
        onChange={setFilter}
      />
      <div className="themes-layout">
        <div>
          <div
            className="themes-gallery"
            role="radiogroup"
            aria-label={t("gallery.label")}
          >
            {options.map(({ id, theme }, index) => (
              <button
                key={id}
                ref={(element) => {
                  cards.current[index] = element;
                }}
                type="button"
                role="radio"
                aria-checked={selected === id}
                tabIndex={
                  index === (checkedIndex >= 0 ? checkedIndex : 0) ? 0 : -1
                }
                className={theme ? "theme-card" : "theme-card theme-system"}
                onClick={() => void choose(id)}
                onKeyDown={(event) => {
                  const next = nextChipIndex(
                    event.key,
                    index,
                    options.map(() => false),
                  );
                  if (next === null) return;
                  event.preventDefault();
                  cards.current[next]?.focus();
                  void choose(options[next].id);
                }}
              >
                {theme ? (
                  <ThemeFace theme={theme} />
                ) : (
                  <>
                    <span className="theme-system-symbol">
                      <ScreenIcon size={32} />
                    </span>
                    <strong>{t("system.name")}</strong>
                    <span>{t("system.hint")}</span>
                  </>
                )}
                {active === id && (
                  <b className="theme-active">{t("gallery.active")}</b>
                )}
                {selected === id && (
                  <span className="theme-check" aria-hidden="true">
                    <CheckIcon size={14} />
                  </span>
                )}
              </button>
            ))}
          </div>
          {filter === "own" && state.doc.customThemes.length === 0 && (
            <p className="themes-empty">{t("gallery.empty")}</p>
          )}
        </div>
        <div className="theme-workbench">
          <header>
            <span className="theme-eyebrow">
              {draft ? t("workbench.draft") : t("workbench.preview")}
            </span>
            <h3>
              {draft
                ? draft.name || t("workbench.newTheme")
                : selected === "system"
                  ? t("system.title")
                  : themeName(chosen)}
            </h3>
          </header>
          {selected === "system" && !draft && (
            <div className="theme-system-pair">
              {MODES.map((mode) => (
                <label key={mode}>
                  {t(`mode.${mode}`)}
                  <Select
                    value={state.doc.system[mode]}
                    disabled={blocked && state.status !== "saving"}
                    onChange={(e) => void chooseSystem(mode, e.target.value)}
                  >
                    {all
                      .filter((theme) => theme.mode === mode)
                      .map((theme) => (
                        <option key={theme.id} value={theme.id}>
                          {themeName(theme)}
                        </option>
                      ))}
                  </Select>
                </label>
              ))}
              <p>{t("system.pickHint")}</p>
            </div>
          )}
          <div className="theme-large-preview">
            <ThemePreview theme={shown} />
            {issues.length > 0 && (
              <div className="theme-contrast" role="status">
                <strong>{t("contrast.title")}</strong>
                {issues.map((issue) => (
                  <p key={issue}>{issue}</p>
                ))}
                {draft && !canSave(draft) && <p>{t("gradient.blocked")}</p>}
                {draft && (
                  <Button
                    size="sm"
                    onClick={() => editDraft(fixContrast(draft))}
                  >
                    {t("contrast.fix")}
                  </Button>
                )}
              </div>
            )}
          </div>
          {draft ? (
            <form
              className="theme-editor"
              onSubmit={async (e) => {
                e.preventDefault();
                if (await saveTheme(draft)) {
                  closeDraft();
                  setNotice({
                    tone: "success",
                    message: t("notice.saved"),
                  });
                }
              }}
            >
              <label>
                {t("editor.name")}
                <Input
                  required
                  maxLength={60}
                  value={draft.name}
                  onChange={(e) =>
                    editDraft({ ...draft, name: e.target.value })
                  }
                />
              </label>
              <div className="theme-editor-pair">
                <label>
                  {t("editor.mode")}
                  <Select
                    value={draft.mode}
                    onChange={(e) =>
                      editDraft({
                        ...draft,
                        mode: e.target.value as ThemeDefinition["mode"],
                      })
                    }
                  >
                    <option value="dark">{t("mode.dark")}</option>
                    <option value="light">{t("mode.light")}</option>
                  </Select>
                </label>
                <label>
                  {t("editor.style")}
                  <Select
                    value={draft.style}
                    onChange={(e) =>
                      editDraft({
                        ...draft,
                        style: e.target.value as ThemeDefinition["style"],
                      })
                    }
                  >
                    {STYLES.map((style) => (
                      <option key={style} value={style}>
                        {t(`style.${style}`)}
                      </option>
                    ))}
                  </Select>
                </label>
              </div>
              <fieldset>
                <legend>{t("editor.colors")}</legend>
                <Button
                  size="sm"
                  className="theme-random"
                  onClick={() => editDraft(randomColors(draft))}
                >
                  {t("action.random")}
                </Button>
                <div className="theme-color-grid">
                  {COLOR_KEYS.map(colorField)}
                </div>
                <Switch
                  label={t("editor.sidebars")}
                  checked={draft.colors.sidebarText !== undefined}
                  onChange={(e) =>
                    editDraft(withSidebarColors(draft, e.target.checked))
                  }
                />
                {draft.colors.sidebarText && (
                  <div className="theme-color-grid theme-more-colors">
                    {SIDEBAR_COLOR_KEYS.map(colorField)}
                  </div>
                )}
                {GRADIENT_KEYS.map((key) => gradientFields(draft, key))}
              </fieldset>
              <div className="themes-actions">
                <Button
                  variant="primary"
                  type="submit"
                  disabled={blocked || !draft.name.trim() || !canSave(draft)}
                >
                  {t("editor.save")}
                </Button>
                <Button
                  disabled={preview?.kind === "draft"}
                  onClick={() => previewTheme({ kind: "draft" })}
                >
                  {t("action.tryOn")}
                </Button>
                <Button
                  disabled={!draft.name.trim()}
                  onClick={() =>
                    setSending({ ...draft, name: draft.name.trim() })
                  }
                >
                  {t("action.send")}
                </Button>
                <Button
                  variant="ghost"
                  onClick={async () => {
                    if (await abandon()) closeDraft();
                  }}
                >
                  {tc("cancel")}
                </Button>
              </div>
            </form>
          ) : (
            <div className="themes-actions">
              <Button
                size="sm"
                disabled={!canCreate || blocked}
                onClick={() => open(copyTheme(chosen), true)}
              >
                {t("action.copy")}
              </Button>
              {chosen.id.startsWith("custom-") && selected !== "system" && (
                <>
                  <Button
                    size="sm"
                    disabled={blocked}
                    onClick={() =>
                      open({ ...chosen, colors: { ...chosen.colors } }, false)
                    }
                  >
                    {t("action.edit")}
                  </Button>
                  <Button
                    size="sm"
                    variant="danger-outline"
                    disabled={blocked}
                    onClick={async () => {
                      if (
                        (await confirmAction({
                          title: t("delete.title", { name: themeName(chosen) }),
                          confirmLabel: tc("delete"),
                        })) &&
                        (await changeTheme({ kind: "delete", id: chosen.id }))
                      ) {
                        endThemePreview();
                        setNotice({
                          tone: "success",
                          message: t("notice.deleted"),
                        });
                      }
                    }}
                  >
                    {tc("delete")}
                  </Button>
                </>
              )}
              <Button size="sm" onClick={() => exportTheme(chosen)}>
                {t("action.export")}
              </Button>
              <Button size="sm" onClick={() => setSending(chosen)}>
                {t("action.send")}
              </Button>
            </div>
          )}
        </div>
      </div>
      <SendThemeDialog theme={sending} onClose={() => setSending(null)} />
      <p className="themes-footnote">
        {state.status === "ready"
          ? t("footnote.synced")
          : t("footnote.account")}{" "}
        <T
          catalog={themes}
          k="footnote.credit"
          tags={{
            link: (text) => (
              <a
                href="https://github.com/omacom/omarchy/tree/quattro/themes"
                target="_blank"
                rel="noreferrer"
              >
                {text}
              </a>
            ),
          }}
        />
      </p>
    </div>
  );
}
