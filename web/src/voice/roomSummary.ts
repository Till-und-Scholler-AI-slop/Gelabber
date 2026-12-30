import { translate } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";

/** "Mia", "Mia und Lena", "Mia, Lena und Kim", "Mia, Lena und 2 weitere". */
export function nameList(names: readonly string[]): string {
  if (names.length <= 1) return names[0] ?? "";
  if (names.length === 2)
    return translate(voice, "names.two", { a: names[0], b: names[1] });
  if (names.length === 3)
    return translate(voice, "names.three", {
      a: names[0],
      b: names[1],
      c: names[2],
    });
  return translate(voice, "names.more", {
    a: names[0],
    b: names[1],
    more: names.length - 2,
  });
}

/** The viewer among the names of `liveSentence`: "Du" / "You". */
export function youName(): string {
  return translate(voice, "names.you");
}

/** "Mia ist live", "Mia und Lena sind live", "Du bist live", "Du und Mia
 * seid live". With `self`, the first name is the viewer's (`youName`). */
export function liveSentence(names: readonly string[], self: boolean): string {
  const key = self
    ? names.length === 1
      ? "isLive.self"
      : "isLive.selfAndOthers"
    : names.length === 1
      ? "isLive.one"
      : "isLive.many";
  return translate(voice, key, { names: nameList(names) });
}
