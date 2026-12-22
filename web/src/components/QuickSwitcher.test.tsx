import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";

// The badge itself is UnreadBadge's (its own tests); here only whose it is.
vi.mock("../messages/UnreadBadge.tsx", () => ({
  UnreadBadge: ({
    channelId,
    serverId,
  }: {
    channelId?: string;
    serverId?: string;
  }) => <i data-badge={channelId ?? `server:${serverId}`} />,
}));

import { setLocale } from "../i18n/locale.ts";
import { Picker, type PickerOption } from "./Picker.tsx";
import { EntryBadge, ShortcutSheet, SwitchIcon } from "./QuickSwitcher.tsx";
import type { SwitchEntry } from "./quickSwitch.ts";

// The switcher's markup: a combobox over a listbox. Node has no <dialog>
// and no keyboard; the ranking is in quickSwitch.test.ts.
const option = (id: string, detail: string | null = null) =>
  ({
    id,
    value: id,
    label: `#${id}`,
    detail,
    icon: <b />,
  }) satisfies PickerOption<string>;

const picker = (options: PickerOption<string>[], query = "") =>
  renderToStaticMarkup(
    <Picker
      label="Server, Kanal oder Unterhaltung"
      placeholder="Server, Kanal oder Unterhaltung suchen"
      query={query}
      onQuery={() => {}}
      options={options}
      onPick={() => {}}
      empty={`Nichts gefunden für „${query}“.`}
    />,
  );

describe("quick switcher", () => {
  it("is a combobox that points at its highlighted option", () => {
    const html = picker([option("termine", "Spieleabend"), option("memes")]);
    const listId = /<ul id="([^"]+)" role="listbox"/.exec(html)?.[1];
    expect(listId).toBeTruthy();
    expect(html).toContain('role="combobox"');
    expect(html).toContain(`aria-controls="${listId}"`);
    expect(html).toContain('aria-expanded="true"');
    const active = /aria-activedescendant="([^"]+)"/.exec(html)?.[1];
    expect(html).toMatch(
      new RegExp(`id="${active}" role="option" aria-selected="true"`),
    );
    expect(html.match(/aria-selected="true"/g)).toHaveLength(1);
    expect(html).toContain("Spieleabend");
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    setLocale("de", { persist: false });
  });

  it("says how many match, in the interface's language", () => {
    expect(picker([option("termine"), option("memes")])).toMatch(
      /role="status"[^>]*>2 Treffer</,
    );
    expect(picker([option("termine")])).toMatch(
      /role="status"[^>]*>1 Treffer</,
    );
    setLocale("en", { persist: false });
    expect(picker([option("termine"), option("memes")])).toMatch(
      /role="status"[^>]*>2 matches</,
    );
    expect(picker([option("termine")])).toMatch(/role="status"[^>]*>1 match</);
  });

  it("shows a person's presence on their picture, and none on a channel", () => {
    const person: SwitchEntry = {
      id: "dm:d1",
      kind: "dm",
      label: "Mia",
      detail: null,
      target: { kind: "dm", channelId: "d1" },
      badge: { count: 0, dot: false },
      peerId: "u2",
      avatar: null,
    };
    const away = renderToStaticMarkup(<SwitchIcon entry={person} status="i" />);
    expect(away).toContain('class="gel-presence-dot gel-presence-i"');
    expect(away).toContain('aria-label="Abwesend"');
    const offline = renderToStaticMarkup(
      <SwitchIcon entry={person} status="x" />,
    );
    expect(offline).toContain('class="gel-presence-dot gel-presence-x"');
    expect(offline).toContain('aria-label="Offline"');
    const channel: SwitchEntry = {
      id: "channel:allgemein",
      kind: "text",
      label: "allgemein",
      detail: "Spieleabend",
      target: { kind: "channel", serverId: "s1", channelId: "allgemein" },
      badge: { count: 0, dot: false },
    };
    expect(
      renderToStaticMarkup(<SwitchIcon entry={channel} status={null} />),
    ).not.toContain("gel-presence-dot");
  });

  it("says so when nothing matches, also to screen readers", () => {
    const html = picker([], "zzz");
    expect(html).not.toContain('role="listbox"');
    expect(html).toContain('aria-expanded="false"');
    expect(html).not.toContain("aria-activedescendant");
    expect(html).toMatch(
      /class="shell-picker-empty" role="status">Nichts gefunden für „zzz“.</,
    );
  });

  it("shows command and option on a Mac", () => {
    vi.stubGlobal("navigator", { platform: "MacIntel" });
    const html = renderToStaticMarkup(
      <ShortcutSheet open onClose={() => {}} />,
    );
    expect(html).toContain(
      "<dt><kbd>⌘</kbd><kbd>K</kbd></dt><dd>Server, Kanal oder Unterhaltung öffnen</dd>",
    );
    expect(html).toContain(
      "<dt><kbd>⌥</kbd><kbd>⇧</kbd><kbd>↑ / ↓</kbd></dt>",
    );
    expect(html).toContain(
      "<dt><kbd>⌘</kbd><kbd>⇧</kbd><kbd>M</kbd></dt><dd>Stummschaltung ein oder aus</dd>",
    );
  });

  it("lists every shortcut with its keys", () => {
    vi.stubGlobal("navigator", { platform: "Linux x86_64" });
    const html = renderToStaticMarkup(
      <ShortcutSheet open onClose={() => {}} />,
    );
    expect(html).toContain("Tastenkürzel");
    expect(html).toContain(
      "<dt><kbd>Strg</kbd><kbd>K</kbd></dt><dd>Server, Kanal oder Unterhaltung öffnen</dd>",
    );
    expect(html).toContain(
      "<dt><kbd>Alt</kbd><kbd>Umschalt</kbd><kbd>↑ / ↓</kbd></dt>",
    );
    // The call's keys under their own heading, after the workspace's.
    expect(html).toMatch(
      /<h3 id="[^"]+" class="shortcut-group-title">Im Sprachkanal<\/h3>/,
    );
    expect(html.indexOf("Im Sprachkanal")).toBeGreaterThan(
      html.indexOf("Diese Übersicht"),
    );
    expect(html).toContain(
      "<dt><kbd>Strg</kbd><kbd>Umschalt</kbd><kbd>M</kbd></dt><dd>Stummschaltung ein oder aus</dd>",
    );
    // GEL-206: the message field, menus and the image viewer.
    expect(html).toContain(
      "<dt><kbd>Umschalt</kbd><kbd>Eingabe</kbd></dt><dd>Neue Zeile</dd>",
    );
    for (const title of ["In Menüs und Listen", "In der Bildansicht"])
      expect(html).toContain(`class="shortcut-group-title">${title}</h3>`);
  });

  // A voice channel's chat has unread messages too (GEL-211); its row in
  // the channel list shows them, and so does its entry here.
  it("shows the unread badge of a voice channel's chat", () => {
    const entry = (kind: SwitchEntry["kind"]): SwitchEntry => ({
      id: `channel:${kind}`,
      kind,
      label: kind,
      detail: "Zuhause",
      target: { kind: "channel", serverId: "s1", channelId: kind },
      badge: { count: 0, dot: true },
    });
    expect(renderToStaticMarkup(<EntryBadge entry={entry("voice")} />)).toBe(
      '<i data-badge="voice"></i>',
    );
    expect(renderToStaticMarkup(<EntryBadge entry={entry("text")} />)).toBe(
      '<i data-badge="text"></i>',
    );
  });
});
