import { describe, expect, it, vi } from "vitest";

import type { Account } from "../auth/accounts.ts";
import {
  accountEntries,
  type AccountActions,
  type AccountFacts,
} from "./accountEntries.ts";
import { choose, menuEntry, menuOutline } from "./menuOutline.testing.ts";

const account = (id: string, name: string, current = false): Account => ({
  id,
  name,
  username: name.toLowerCase(),
  avatar_url: null,
  avatar_decoration: null,
  accent_color: null,
  current,
  push: current,
});
const FACTS: AccountFacts = {
  mode: "auto",
  until: null,
  schedules: false,
  feedback: false,
  reply: false,
  waiting: null,
  keyboard: true,
  desktop: false,
  standalone: false,
  accounts: [account("u1", "Lena", true)],
  full: false,
};
const acts = () =>
  ({
    setMode: vi.fn(),
    choose: vi.fn(),
    openOperator: vi.fn(),
  }) as unknown as AccountActions;
const menu = (facts: Partial<AccountFacts> = {}, given = acts()) =>
  accountEntries({ ...FACTS, ...facts }, given);

describe("the account menu", () => {
  it("has your status, your profile, help and the way out", () => {
    const lines = menuOutline(menu()).map((line) => line.split(" ▸ ")[0]);
    expect(lines).toEqual([
      "Status setzen",
      "Anwesenheit",
      "—",
      "Profil",
      "Hilfe und Feedback",
      "—",
      "Konto wechseln",
      "Abmelden",
    ]);
  });

  it("asks how long you stay away, but not for automatic (#590, GEL-199)", () => {
    const given = acts();
    const entries = menu({ mode: "dnd", until: "Bis 18:30" }, given);
    const lengths =
      "15 Min. | 1 Std. | 3 Std. | 8 Std. | 1 Tag | 3 Tage | Immer";
    expect(menuOutline(entries)[1]).toBe(
      `Anwesenheit ▸ ( ) Automatisch | ( ) Abwesend ▸ ${lengths} | (•) Nicht stören [Bis 18:30] ▸ ${lengths} | ( ) Unsichtbar [In Sprachkanälen bist du sichtbar.] ▸ ${lengths}`,
    );
    choose(entries, "Anwesenheit", "Unsichtbar", "1 Std.");
    expect(given.setMode).toHaveBeenLastCalledWith("invisible", "1h");
    choose(entries, "Anwesenheit", "Automatisch");
    expect(given.setMode).toHaveBeenLastCalledWith("auto");
  });

  it("offers what this account, device and server have", () => {
    const all = menu({
      schedules: true,
      feedback: true,
      reply: true,
      desktop: true,
      standalone: true,
      waiting: 3,
    });
    expect(menuOutline(all).slice(3, 7)).toEqual([
      "Profil",
      "Geplante Nachrichten",
      "Betreiberbereich",
      "Hilfe und Feedback ▸ Tastenkürzel | Hilfe | Feedback geben [neue Antwort auf dein Feedback] | Desktop-App | Neu laden",
    ]);
    expect(menuEntry(all, "Betreiberbereich")).toMatchObject({
      detail: "3",
      dot: true,
    });
    expect(
      menuEntry(menu({ waiting: 0 }), "Betreiberbereich"),
    ).not.toHaveProperty("dot");
    // Only touch: no shortcuts.
    expect(menuOutline(menu({ keyboard: false }))[4]).toBe(
      "Hilfe und Feedback ▸ Hilfe",
    );
  });

  it("switches between the accounts signed in here (GEL-281)", () => {
    const given = acts();
    const two = [account("u1", "Lena", true), account("u2", "Verein")];
    const entries = menu({ accounts: two }, given);
    expect(menuOutline(entries)[6]).toBe(
      "Konto wechseln ▸ (•) Lena [@lena] | ( ) Verein [@verein] | — | Konto hinzufügen | — | Von allen Konten abmelden",
    );
    choose(entries, "Konto wechseln", "Verein");
    expect(given.choose).toHaveBeenCalledWith(two[1]);
    expect(
      menuEntry(menu({ full: true }), "Konto wechseln", "Konto hinzufügen"),
    ).toMatchObject({ disabled: true, hint: "Höchstens 5 Konten" });
  });
});
