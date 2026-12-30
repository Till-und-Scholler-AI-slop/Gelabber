// GEL-282: a conversation's row menu pins it or lets it go, and closes it,
// except a message request, which is declined instead.
import { describe, expect, it, vi } from "vitest";

import type { MenuEntry } from "../components/rowMenuEntries.ts";
import { dmEntries } from "./rowMenu.ts";

const labels = (entries: MenuEntry[]) =>
  entries.map((entry) => ("label" in entry ? entry.label : entry.kind));
const choose = (entries: MenuEntry[], label: string) => {
  const entry = entries.find((one) => "label" in one && one.label === label);
  if (entry?.kind !== "item") throw new Error(`no entry ${label}`);
  entry.onSelect();
};

describe("a conversation's own row menu entries", () => {
  it("pins one that is not pinned, and closes it", () => {
    const actions = { pin: vi.fn(), close: vi.fn(), leave: vi.fn() };
    const entries = dmEntries({ kind: "dm" }, actions);
    expect(labels(entries)).toEqual(["Anpinnen", "Unterhaltung schließen"]);
    choose(entries, "Anpinnen");
    expect(actions.pin).toHaveBeenCalledWith(true);
    choose(entries, "Unterhaltung schließen");
    expect(actions.close).toHaveBeenCalledOnce();
  });

  it("lets a pinned one go", () => {
    const actions = { pin: vi.fn(), close: vi.fn(), leave: vi.fn() };
    const entries = dmEntries(
      { kind: "dm", pinned_at: "2026-12-21T06:00:00Z" },
      actions,
    );
    expect(labels(entries)).toEqual(["Abpinnen", "Unterhaltung schließen"]);
    choose(entries, "Abpinnen");
    expect(actions.pin).toHaveBeenCalledWith(false);
  });

  it("does not close a message request", () => {
    const entries = dmEntries(
      { kind: "dm", request: { incoming: false, remaining: 2 } },
      { pin: vi.fn(), close: vi.fn(), leave: vi.fn() },
    );
    expect(labels(entries)).toEqual(["Anpinnen"]);
  });

  it("leaves a group instead of closing it, after pin (GEL-311)", () => {
    const actions = { pin: vi.fn(), close: vi.fn(), leave: vi.fn() };
    const entries = dmEntries({ kind: "group" }, actions);
    expect(labels(entries)).toEqual(["Anpinnen", "Gruppe verlassen"]);
    choose(entries, "Gruppe verlassen");
    expect(actions.leave).toHaveBeenCalledOnce();
    expect(actions.close).not.toHaveBeenCalled();
  });
});
