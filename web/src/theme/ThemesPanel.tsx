import { useBlocker } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";

import { confirmAction } from "../components/confirm.ts";
import { SettingsGroup } from "../components/SettingsRows.tsx";
import { PlusIcon } from "../components/Icons.tsx";
import type { MenuEntry } from "../components/rowMenuEntries.ts";
import { Button } from "../components/ui/Button.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import type { InlineStatusValue } from "../components/ui/useInlineStatus.ts";
import { T, translate, useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { themes } from "../i18n/catalogs/themes.ts";
import { randomUuid } from "../lib/uuid.ts";
import {
  changeTheme,
  discardPendingTheme,
  retryThemes,
  syncThemes,
  themesBusy,
} from "./account.ts";
import { themesOf, useThemeChoice } from "./choice.ts";
import { dismissContrastHint, useContrastOffer } from "./contrast.ts";
import { chooseTheme } from "./device.ts";
import { blockThemeLeave } from "./discardDraft.ts";
import {
  importTheme,
  isCustomId,
  MAX_IMPORT_BYTES,
  MAX_THEMES,
  type ThemeDefinition,
} from "./model.ts";
import { themeName } from "./presets.ts";
import {
  closeDraft,
  draftChanged,
  openDraft,
  previewTheme,
  useThemePreview,
} from "./preview.ts";
import { SendThemeDialog } from "./SendThemeDialog.tsx";
import { ThemeEditor } from "./ThemeEditor.tsx";
import { themeFile } from "./themeFile.ts";
import { ThemeTiles } from "./ThemeTiles.tsx";
import "./themes.css";

const MODES = ["light", "dark"] as const;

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

/** Every theme (GEL-919): one press uses it. Its "…" copies, tries on,
 * exports and sends it, and edits or deletes one's own. */
export function ThemesPanel() {
  const t = useT(themes);
  const tc = useT(common);
  const choice = useThemeChoice();
  const { state } = choice;
  const [sending, setSending] = useState<ThemeDefinition | null>(null);
  const [notice, setNotice] = useState<InlineStatusValue>(null);
  const { preview, draft } = useThemePreview();
  const file = useRef<HTMLInputElement>(null);
  const offer = useContrastOffer(choice.theme);
  const dirty = draftChanged(draft);
  const blocked = themesBusy(state);
  const canCreate = state.doc.customThemes.length < MAX_THEMES && !blocked;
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
  const open = (theme: ThemeDefinition, isNew: boolean) => {
    openDraft(theme, isNew ? null : theme);
    setNotice(null);
  };
  const done = async (change: Promise<boolean>, message?: string) => {
    const ok = await change;
    setNotice(
      ok
        ? message
          ? { tone: "success", message }
          : null
        : { tone: "error", message: tc("notSaved") },
    );
    return ok;
  };
  const askDelete = async (theme: ThemeDefinition) => {
    if (
      await confirmAction({
        title: t("delete.title", { name: themeName(theme) }),
        confirmLabel: tc("delete"),
      })
    )
      await done(
        changeTheme({ kind: "delete", id: theme.id }),
        t("notice.deleted"),
      );
  };
  const menu = (theme: ThemeDefinition): MenuEntry[] => {
    const own = isCustomId(theme.id);
    return [
      ...(own
        ? [
            {
              kind: "item" as const,
              label: t("action.edit"),
              disabled: blocked,
              onSelect: () =>
                open({ ...theme, colors: { ...theme.colors } }, false),
            },
          ]
        : []),
      {
        kind: "item",
        label: t("action.tryOn"),
        onSelect: () => previewTheme({ kind: "listed", id: theme.id }),
      },
      {
        kind: "item",
        label: t("action.copy"),
        disabled: !canCreate,
        onSelect: () => open(copyTheme(theme), true),
      },
      {
        kind: "item",
        label: t("action.export"),
        onSelect: () => exportTheme(theme),
      },
      {
        kind: "item",
        label: t("action.send"),
        onSelect: () => setSending(theme),
      },
      ...(own
        ? [
            { kind: "separator" as const },
            {
              kind: "item" as const,
              label: tc("delete"),
              danger: true,
              disabled: blocked,
              onSelect: () => void askDelete(theme),
            },
          ]
        : []),
    ];
  };
  const send = (
    <SendThemeDialog theme={sending} onClose={() => setSending(null)} />
  );
  if (draft)
    return (
      <>
        <ThemeEditor
          draft={draft.theme}
          onSaved={() =>
            setNotice({ tone: "success", message: t("notice.saved") })
          }
          onExport={exportTheme}
          onSend={setSending}
        />
        {send}
      </>
    );
  return (
    <div className="themes-panel">
      <div className="themes-actions">
        <Button
          size="sm"
          icon={<PlusIcon size={16} />}
          disabled={!canCreate}
          onClick={() => open(copyTheme(choice.theme), true)}
        >
          {t("action.new")}
        </Button>
        <Button
          size="sm"
          disabled={!canCreate}
          onClick={() => file.current?.click()}
        >
          {t("action.import")}
        </Button>
        <InlineStatus status={notice} />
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
            open(theme, true);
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
              onClick={() => void done(chooseTheme(offer.id, state.doc))}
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
      {MODES.map((mode) => (
        <SettingsGroup key={mode} title={t(`mode.${mode}`)}>
          <ThemeTiles
            label={t(`mode.${mode}`)}
            themes={themesOf(state.doc, mode)}
            chosen={choice.chosen}
            disabled={blocked}
            onTake={(theme) => void done(choice.take(theme))}
            menu={menu}
          />
        </SettingsGroup>
      ))}
      <p className="setting-hint themes-credit">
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
      {send}
    </div>
  );
}
