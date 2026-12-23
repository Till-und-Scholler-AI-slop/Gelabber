import { afterEach, describe, expect, it, vi } from "vitest";

import { builtinTheme } from "./presets.ts";
import {
  closeDraft,
  draftChanged,
  editDraft,
  endThemePreview,
  escapeEndsPreview,
  forgetThemePreview,
  openDraft,
  previewDefinition,
  previewOver,
  previewTheme,
  useThemePreview,
} from "./preview.ts";
import { applyDefinition } from "./theme.ts";

const nord = builtinTheme("nord");
const shown = () => {
  const { preview, draft } = useThemePreview.getState();
  return previewDefinition(preview, draft);
};

describe("theme preview", () => {
  afterEach(() => {
    forgetThemePreview();
    vi.unstubAllGlobals();
  });

  it("is over once the theme tried on is the one in use", () => {
    const preview = { kind: "listed", id: "nord" } as const;
    expect(previewOver(preview, "dark")).toBe(preview);
    // Kept here, or on another device of the account.
    expect(previewOver(preview, "nord")).toBeNull();
    // A theme from a file is none of the account's.
    const file = { kind: "file", theme: nord } as const;
    expect(previewOver(file, "nord")).toBe(file);
  });

  it("shows the draft as it is edited, and keeps it when the preview ends", () => {
    openDraft(nord, nord);
    expect(shown()).toBeNull();
    previewTheme({ kind: "draft" });
    editDraft({ ...nord, name: "Mein Nord" });
    expect(shown()?.name).toBe("Mein Nord");
    endThemePreview();
    expect(shown()).toBeNull();
    const { draft } = useThemePreview.getState();
    expect(draft?.theme.name).toBe("Mein Nord");
    expect(draftChanged(draft)).toBe(true);
  });

  it("ends with the draft it shows, not with another one's", () => {
    openDraft(nord, null);
    previewTheme({ kind: "draft" });
    closeDraft();
    expect(useThemePreview.getState()).toEqual({ preview: null, draft: null });
    previewTheme({ kind: "file", theme: nord });
    closeDraft();
    expect(shown()).toBe(nord);
  });

  it("counts a new theme as changed, one opened to edit only once it is", () => {
    openDraft(nord, null);
    expect(draftChanged(useThemePreview.getState().draft)).toBe(true);
    openDraft(nord, nord);
    expect(draftChanged(useThemePreview.getState().draft)).toBe(false);
  });

  it("ends on an Esc that nothing nearer used", () => {
    const esc = {
      key: "Escape",
      defaultPrevented: false,
      isComposing: false,
      shiftKey: false,
      ctrlKey: false,
      metaKey: false,
      altKey: false,
      target: { tagName: "TEXTAREA" } as unknown as EventTarget,
    };
    // Also in the message field, where the focus is while looking around.
    expect(escapeEndsPreview(esc, false)).toBe(true);
    expect(escapeEndsPreview({ ...esc, key: "Enter" }, false)).toBe(false);
    expect(escapeEndsPreview({ ...esc, defaultPrevented: true }, false)).toBe(
      false,
    );
    // Shift+Esc marks a whole server as read.
    expect(escapeEndsPreview({ ...esc, shiftKey: true }, false)).toBe(false);
    expect(escapeEndsPreview(esc, true)).toBe(false);
  });

  it("never keeps a preview for the next start", () => {
    const stored = new Map<string, string>();
    const setProperty = vi.fn();
    vi.stubGlobal("document", {
      documentElement: {
        classList: { toggle: vi.fn() },
        dataset: {},
        style: { setProperty },
      },
      querySelector: () => null,
    });
    vi.stubGlobal("localStorage", {
      setItem: (key: string, value: string) => stored.set(key, value),
    });
    applyDefinition(builtinTheme("nord"), false, { remember: false });
    expect(setProperty).toHaveBeenCalled();
    expect(stored.size).toBe(0);
    applyDefinition(builtinTheme("dark"));
    expect(stored.has("gelabber.theme.paint")).toBe(true);
  });
});
