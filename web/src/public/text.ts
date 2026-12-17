// The public pages' texts in one fixed language: they are written out at
// build time, once per language, so they never follow the app's language.

import { type TFunction, translateIn } from "../i18n/catalog.ts";
import { landing } from "../i18n/catalogs/landing.ts";
import { public as publicPages } from "../i18n/catalogs/public.ts";
import type { Locale } from "../i18n/locale.ts";

type Texts = typeof publicPages.de;

/** The keys whose text needs nothing filled in. */
export type PlainKey = {
  [K in keyof Texts]: Texts[K] extends `${string}{${string}}${string}`
    ? never
    : K;
}[keyof Texts] &
  string;

export type LandingTexts = TFunction<typeof landing.de>;

/** What someone wrote in the landing page's app. */
export type ChatKey = Extract<keyof typeof landing.de, `demo.chat.${string}`>;

export function textsIn(locale: Locale): (key: PlainKey) => string {
  return (key) => translateIn(locale, publicPages, key);
}

export function landingTextsIn(locale: Locale): LandingTexts {
  return (key, ...args) => translateIn(locale, landing, key, ...args);
}

/** The three commands of README.md "Quick start", the same in both languages. */
export const SELF_HOST_COMMANDS = [
  "cp deploy/compose/.env.example deploy/compose/.env",
  "cd deploy/compose",
  "docker compose up -d",
] as const;
