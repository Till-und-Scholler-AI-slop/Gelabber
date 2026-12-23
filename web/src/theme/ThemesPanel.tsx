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
  builtinTheme,
  themeName,
  themeShown,
} from "./presets.ts";
import {
  COLOR_KEYS,
  contrastIssues,
  fadeTheme,
  fixContrast,
  importTheme,
  MAX_IMPORT_BYTES,
  MAX_THEMES,
  SIDEBAR_COLOR_KEYS,
  withSidebarColors,
  type ThemeDefinition,
  type ThemeMode,
} from "./model.ts";
import {
  changeTheme,
  discardPendingTheme,
  retryThemes,
  syncThemes,
  useAccountThemes,
} from "./account.ts";
import {
  chooseTheme,
  ownThemeId,
  setDeviceTheme,
  useDeviceTheme,
} from "./device.ts";
import {
  endThemePreview,
  escapeEndsPreview,
  galleryPreview,
  previewTheme,
} from "./preview.ts";
import { dismissContrastHint, useContrastOffer } from "./contrast.ts";
import { useInterfacePreferences } from "../interface/preferences.ts";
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
  const url = URL.createObjectURL(
    new Blob([JSON.stringify(theme, null, 2)], { type: "application/json" }),
  );
  const link = document.createElement("a");
  link.href = url;
  link.download = `${theme.name.replace(/[^\p{L}\p{N}-]+/gu, "-")}.gelabber-theme.json`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function ColorField({
  name,
  value,
  onChange,
}: {
  name: string;
  value: string;
  onChange: (color: string) => void;
}) {
  const [editing, setEditing] = useState<string | null>(null);
  const t = useT(themes);
  return (
    <label className="theme-color-field">
      <span>{name}</span>
      <div>
        <input
          type="color"
          className="ui-color"
          aria-label={t("color.pickLabel", { name })}
          value={value}
          onChange={(e) => {
            setEditing(null);
            onChange(e.target.value);
          }}
        />
        <Input
          aria-label={t("color.hexLabel", { name })}
          value={editing ?? value}
          pattern="#[0-9a-fA-F]{6}"
          required
          maxLength={7}
          onChange={(e) => {
            setEditing(e.target.value);
            if (/^#[0-9a-fA-F]{6}$/.test(e.target.value))
              onChange(e.target.value);
          }}
          onFocus={(e) => e.target.select()}
          onBlur={() => setEditing(null)}
        />
      </div>
    </label>
  );
}

export function ThemesPanel() {
  const t = useT(themes);
  const tc = useT(common);
  const state = useAccountThemes();
  const [filter, setFilter] = useState<Filter>("all");
  // The card tried on, or null for the account's theme, which then follows
  // a sync or another device without turning into a preview of the old one.
  const [picked, setPicked] = useState<string | null>(null);
  const [draft, setDraft] = useState<ThemeDefinition | null>(null);
  const [baseline, setBaseline] = useState("");
  const [notice, setNotice] = useState<InlineStatusValue>(null);
  const file = useRef<HTMLInputElement>(null);
  const cards = useRef<(HTMLButtonElement | null)[]>([]);
  const all = [...BUILTIN_THEMES, ...state.doc.customThemes];
  // What this device shows: its own theme, else the account's.
  const deviceTheme = useDeviceTheme((s) => s.id);
  const own = ownThemeId(state.doc, deviceTheme);
  const active = own ?? state.doc.active;
  const selected = picked ?? active;
  const nameOf = (id: string) =>
    id === "system"
      ? t("system.name")
      : themeName(all.find((theme) => theme.id === id) ?? builtinTheme("dark"));
  const chosen = themeShown(selected, state.doc, systemDark());
  const shown = draft ?? chosen;
  const saturation = useInterfacePreferences((s) => s.saturation);
  const offer = useContrastOffer(themeShown(active, state.doc, systemDark()));
  const dirty = draft !== null && JSON.stringify(draft) !== baseline;
  const preview = galleryPreview(picked, active, draft !== null);
  const previewing = preview !== null;
  const blocked =
    state.status === "saving" ||
    state.status === "loading" ||
    state.status === "error" ||
    !!state.pending;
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
    shouldBlockFn: () => blockThemeLeave(dirty),
    enableBeforeUnload: dirty,
  });
  useEffect(() => {
    void syncThemes();
  }, []);
  // The gallery tries a theme on across the whole app. Leaving settings or
  // this area puts the account's theme back.
  useEffect(() => {
    if (preview) previewTheme(preview);
    else endThemePreview();
  }, [preview]);
  useEffect(() => endThemePreview, []);
  const revert = () => {
    setPicked(null);
    setNotice(null);
  };
  useEffect(() => {
    if (!previewing) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (!escapeEndsPreview(event)) return;
      event.preventDefault();
      setPicked(null);
      setNotice(null);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [previewing]);
  const abandon = async () => !dirty || (await confirmDiscardThemeDraft());
  const open = async (theme: ThemeDefinition, isNew: boolean) => {
    if (!(await abandon())) return;
    setDraft(theme);
    setBaseline(isNew ? "" : JSON.stringify(theme));
    setNotice(null);
  };
  // Choosing only previews: no scrolling, and focus stays on the card.
  const choose = async (id: string) => {
    if (!(await abandon())) return;
    setDraft(null);
    setPicked(id === active ? null : id);
    setNotice(null);
  };
  const keep = async (id: string) => {
    const name = nameOf(id);
    if (await chooseTheme(id, state.doc)) {
      setPicked(null);
      setNotice({
        tone: "success",
        message: t("notice.applied", { name }),
      });
    } else
      setNotice({
        tone: "error",
        message: tc("notSaved"),
      });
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
          setDraft({ ...draft, colors: { ...draft.colors, [key]: color } })
        }
      />
    ) : null;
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
            <Button
              size="sm"
              disabled={blocked}
              onClick={async () => {
                if (!(await abandon())) return;
                setDraft(null);
                await keep(offer.id);
              }}
            >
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
            : t("device.on", { name: nameOf(state.doc.active) })
        }
        checked={own !== null}
        onChange={(event) => {
          setDeviceTheme(event.target.checked ? active : null);
          setPicked(null);
          setNotice(null);
        }}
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
            {options.map(({ id, theme }, index) => {
              const colors = theme && fadeTheme(theme, saturation).colors;
              return (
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
                  {theme && colors ? (
                    <>
                      <ThemePreview theme={theme} small />
                      <span className="theme-card-description">
                        <strong>{themeName(theme)}</strong>
                        <span>
                          {t(`mode.${theme.mode}`)} ·{" "}
                          {t(`style.${theme.style}`)}
                        </span>
                        <span className="theme-swatches" aria-hidden="true">
                          {[
                            colors.background,
                            colors.surface,
                            colors.text,
                            colors.accent,
                          ].map((color, i) => (
                            <i key={i} style={{ background: color }} />
                          ))}
                        </span>
                      </span>
                    </>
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
              );
            })}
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
                {draft && (
                  <Button
                    size="sm"
                    onClick={() => setDraft(fixContrast(draft))}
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
                if (
                  await changeTheme({
                    kind: "save",
                    theme: { ...draft, name: draft.name.trim() },
                    keepActive: own !== null,
                  })
                ) {
                  if (own !== null) setDeviceTheme(draft.id);
                  setPicked(null);
                  setDraft(null);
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
                  onChange={(e) => setDraft({ ...draft, name: e.target.value })}
                />
              </label>
              <div className="theme-editor-pair">
                <label>
                  {t("editor.mode")}
                  <Select
                    value={draft.mode}
                    onChange={(e) =>
                      setDraft({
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
                      setDraft({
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
                <div className="theme-color-grid">
                  {COLOR_KEYS.map(colorField)}
                </div>
                <Switch
                  label={t("editor.sidebars")}
                  checked={draft.colors.sidebarText !== undefined}
                  onChange={(e) =>
                    setDraft(withSidebarColors(draft, e.target.checked))
                  }
                />
                {draft.colors.sidebarText && (
                  <div className="theme-color-grid theme-sidebar-colors">
                    {SIDEBAR_COLOR_KEYS.map(colorField)}
                  </div>
                )}
              </fieldset>
              <div className="themes-actions">
                <Button
                  variant="primary"
                  type="submit"
                  disabled={blocked || !draft.name.trim()}
                >
                  {t("editor.save")}
                </Button>
                <Button
                  variant="ghost"
                  onClick={async () => {
                    if (await abandon()) setDraft(null);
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
                        setPicked(null);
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
            </div>
          )}
        </div>
      </div>
      {previewing ? (
        <div
          className="themes-preview-bar"
          role="region"
          aria-label={t("workbench.preview")}
        >
          <span>
            <T
              catalog={themes}
              k="previewBar.showing"
              params={{ name: nameOf(selected) }}
              tags={{ b: (text) => <strong>{text}</strong> }}
            />
          </span>
          <div className="themes-actions">
            <Button
              variant="primary"
              disabled={blocked}
              onClick={() => keep(selected)}
            >
              {t("action.keep")}
            </Button>
            <Button variant="ghost" onClick={revert}>
              {t("action.revert", { name: nameOf(active) })}
            </Button>
          </div>
        </div>
      ) : null}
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
