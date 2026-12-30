// The rules of the texts, as desktop/i18n/tests/wording.rs has them for the
// app (GEL-918, GEL-919): one word per thing, one form for errors and one
// punctuation. A message says what to write instead. What has to break a
// rule is listed here with its reason.
import { expect, it } from "vitest";

import type { Catalog } from "./catalog.ts";
import type { Locale } from "./locale.ts";

const modules = import.meta.glob<Record<string, unknown>>("./catalogs/*.ts", {
  eager: true,
});

/** Catalogs that are not read. */
const OTHERS: Record<string, string> = {
  chat: "GEL-981 redraws the chat and its texts, and takes this line away",
  emoji: "GEL-981, as chat",
  forums: "GEL-981, as chat",
  voice: "GEL-981, as chat",
  landing: "the landing page has a voice of its own",
  public: "the public pages have a voice of their own",
};

/** [what is not written, what stands instead]; `*` ends the start of a word. */
type Rule = readonly [not: string, write: string];

const WORDS: Record<Locale, readonly Rule[]> = {
  de: [
    ["besitz übertragen", "Server übergeben"],
    ["inhaberschaft übertragen", "Server übergeben"],
    ["anheften", "anpinnen"],
    ["angeheftet*", "angepinnt"],
    ["sprachaktivität", "Sprachaktivierung"],
    ["sprachübertragung", "Sprachaktivierung"],
    ["rauschunterdrückung", "Rauschfilter"],
    ["berechtigung*", "Recht"],
    ["stream*", "Live"],
    ["avatar*", "Profilbild"],
    ["mail", "E-Mail"],
    ["mails", "E-Mails"],
    ["dm", "Direktnachricht"],
    ["dms", "Direktnachrichten"],
    ["dm-liste", "Direktnachrichten"],
    ["registrieren", "Konto anlegen"],
    ["abschalten", "ausschalten"],
    ["audit-log", "Verlauf"],
    ["afk*", "Kanal für Abwesende"],
    ["anprobieren", "Vorschau"],
    ["hierher holen", "Hierher wechseln"],
    ["leute holen", "Mitglieder anrufen"],
    ["nachlaufzeit", "Senden nach dem Loslassen"],
    ["dichte", "Abstände"],
    ["domain*", "Webseite"],
    ["upload*", "Datei oder Hochladen"],
    ["popup*", "Hinweis in der App"],
    ["pop-up*", "Hinweis in der App"],
    ["nachschlagen", "Suche"],
    ["ptt", "Push-to-Talk"],
  ],
  en: [
    ["transfer ownership", "transfer server"],
    ["noise suppression", "noise filter"],
    ["stream*", "Live"],
    ["avatar*", "profile picture"],
    ["e-mail*", "email"],
    ["dms", "direct messages"],
    ["audit log", "history"],
    ["ptt", "push to talk"],
    ["popup*", "in-app notification"],
    ["pop-up*", "in-app notification"],
    ["look up", "search"],
  ],
};

const ERRORS: Record<Locale, readonly Rule[]> = {
  de: [
    ["bitte", "nothing: leave it out"],
    ["konnte nicht", "“X nicht geladen.”"],
    ["konnten nicht", "“X nicht geladen.”"],
    ["ließ sich nicht", "“X nicht geladen.”"],
    ["ließen sich nicht", "“X nicht geladen.”"],
    ["fehlgeschlagen", "“X nicht geladen.”"],
    ["noch mal", "“Versuche es noch einmal.”"],
    ["versuch es", "“Versuche es noch einmal.”"],
    ["versuche es erneut", "“Versuche es noch einmal.”"],
  ],
  en: [
    ["please", "nothing: leave it out"],
    ["could not be", "“X not loaded.”"],
    ["couldn’t be", "“X not loaded.”"],
    ["failed to", "“X not loaded.”"],
  ],
};

/** Texts that keep a word, by `namespace:key` and the word. */
const KEEP: Record<string, string> = {
  "auth:oidc.signUpWithGoogle registrieren":
    "Google's rules for its button give the wording",
  "operator:accounts.mailFailing mail": "the words of the log, to look for",
  "auth:forgot.noMail bitte": "asks someone else: the verb",
  "serverSettings:audit.change →": "old and new value, as in the app",
};

type Text = { at: string; ns: string; locale: Locale; text: string };

const texts: Text[] = Object.values(modules)
  .flatMap((module) => Object.values(module))
  .filter(
    (value): value is Catalog =>
      typeof value === "object" && value !== null && "ns" in value,
  )
  .filter(({ ns }) => !(ns in OTHERS))
  .flatMap((catalog) =>
    (["de", "en"] as const).flatMap((locale) =>
      Object.entries(catalog[locale]).flatMap(([key, entry]) =>
        (typeof entry === "string" ? [entry] : [entry.one, entry.other]).map(
          (text) => ({
            at: `${catalog.ns}:${key}`,
            ns: catalog.ns,
            locale,
            text,
          }),
        ),
      ),
    ),
  );

/** Whether `text` has the whole word `not`, or a word that starts with it. */
function says(text: string, not: string): boolean {
  const start = not.replace(/\*$/, "");
  const end = start === not ? "(?![\\p{L}\\p{N}_-])" : "";
  return new RegExp(`(?<![\\p{L}\\p{N}_-])${start}${end}`, "iu").test(
    text.replace(/\{\w+\}|<\/?\w+>/g, " "),
  );
}

function broken(rules: Record<Locale, readonly Rule[]>): string[] {
  return texts.flatMap(({ at, locale, text }) =>
    rules[locale]
      .filter(([not]) => says(text, not) && !(`${at} ${not}` in KEEP))
      .map(([not, write]) => `${at}: “${text}” says “${not}”. Write ${write}.`),
  );
}

it("reads the catalogs", () => {
  expect(texts.length).toBeGreaterThan(4000);
});

it("has one word per thing", () => {
  // The search takes old and foreign words, to lead to the new ones.
  expect(
    broken(WORDS).filter((at) => !at.startsWith("settingsSearch:")),
  ).toEqual([]);
});

it("has one form for errors and retries", () => {
  expect(broken(ERRORS)).toEqual([]);
});

it("has one punctuation", () => {
  const wrong = texts.flatMap(({ at, locale, text }) => {
    const said: string[] = [];
    if (/ [·•]/.test(text)) said.push("No middle dot: one fact, or a comma.");
    if (text.includes(";")) said.push("No semicolon: a full stop.");
    // "{start} – {end}" is a range.
    if (/ [–—] /.test(text.replace(/\} – \{/g, "")))
      said.push("No dash between words: a full stop or a comma.");
    if (text.includes("→") && !(`${at} →` in KEEP))
      said.push("No arrow: paths have “›”, buttons have none.");
    if (text.includes("...")) said.push("Write the one character “…”.");
    if (/^Noch (kein|keine|nichts|niemand) /.test(text) && !/[.?]$/.test(text))
      said.push("An empty list is said in a sentence, with a full stop.");
    // A path or an address with a gap in it is no pause.
    if (!/[/\\]/.test(text.replace(/<\/?\w+>/g, ""))) {
      if (locale === "de" && /(?<! )…/.test(text))
        said.push("German has a space before “…”: “Wird geladen …”.");
      if (locale === "en" && text.includes(" …"))
        said.push("English has no space before “…”: “Loading…”.");
    }
    return said.map((what) => `${at}: “${text}”. ${what}`);
  });
  expect(wrong).toEqual([]);
});
