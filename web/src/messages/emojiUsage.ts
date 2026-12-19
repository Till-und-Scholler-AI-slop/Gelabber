// How often and how recently this account used each emoji on this device:
// inserted into a draft or given as a reaction. The emoji picker opens with
// the most used ones. Kept per browser and per own account, like the user
// volumes (`voice/userVolume.ts`), so a shared computer never mixes two
// histories; it never leaves the device.

import { create } from "zustand";

import { parseEmojiToken } from "./serverEmoji.ts";

export type EmojiUse = "insert" | "reaction";
/** Two scores that decay with one shared time; `at` is ms since the epoch. */
export type EmojiUsageEntry = { insert: number; reaction: number; at: number };
/** By emoji. */
export type EmojiUsage = Record<string, EmojiUsageEntry>;

export const EMOJI_USAGE_PREFIX = "gelabber.emoji-usage:";
/** A use counts half after 30 days: one use today beats three two months ago. */
export const HALF_LIFE_MS = 30 * 24 * 60 * 60 * 1000;
/** How many emoji are kept per account; the least used go first. */
export const MAX_TRACKED = 64;
/** How many the picker's "Frequently used" section shows. */
export const FREQUENT_MAX = 16;

/** What a score from `at` is worth at `now`; a clock set back does not grow it. */
function decay(at: number, now: number): number {
  return now > at ? 0.5 ** ((now - at) / HALF_LIFE_MS) : 1;
}

function valueOf(
  entry: EmojiUsageEntry,
  kind: EmojiUse | "all",
  now: number,
): number {
  const score =
    kind === "all"
      ? entry.insert + entry.reaction
      : kind === "insert"
        ? entry.insert
        : entry.reaction;
  return score * decay(entry.at, now);
}

/** The emoji with a value above 0 for `kind`, best first, ties broken by
 * the later use and then the emoji itself so the order is always the same. */
function ranked(
  usage: EmojiUsage,
  kind: EmojiUse | "all",
  now: number,
): string[] {
  return Object.entries(usage)
    .map(([emoji, entry]) => ({
      emoji,
      at: entry.at,
      value: valueOf(entry, kind, now),
    }))
    .filter((item) => item.value > 0)
    .sort(
      (a, b) =>
        b.value - a.value ||
        b.at - a.at ||
        (a.emoji < b.emoji ? -1 : a.emoji > b.emoji ? 1 : 0),
    )
    .map((item) => item.emoji);
}

/** `usage` after one use of `emoji` at `now`: both scores decay, the used
 * one grows by 1, and only the MAX_TRACKED most used stay (the emoji just
 * used always among them). */
export function recordedUse(
  usage: EmojiUsage,
  emoji: string,
  kind: EmojiUse,
  now: number,
): EmojiUsage {
  const old = usage[emoji];
  const factor = old ? decay(old.at, now) : 1;
  const entry: EmojiUsageEntry = {
    insert: (old?.insert ?? 0) * factor + (kind === "insert" ? 1 : 0),
    reaction: (old?.reaction ?? 0) * factor + (kind === "reaction" ? 1 : 0),
    at: old ? Math.max(old.at, now) : now,
  };
  const next: EmojiUsage = { ...usage, [emoji]: entry };
  const keys = Object.keys(next);
  if (keys.length <= MAX_TRACKED) return next;
  const others = { ...next };
  delete others[emoji];
  const kept: EmojiUsage = { [emoji]: entry };
  for (const other of ranked(others, "all", now).slice(0, MAX_TRACKED - 1))
    kept[other] = next[other];
  return kept;
}

/** The emoji with a value above 0 for `kind`, best first, at most `limit`. */
export function rankEmoji(
  usage: EmojiUsage,
  kind: EmojiUse | "all",
  limit: number,
  now: number,
): string[] {
  return ranked(usage, kind, now).slice(0, Math.max(0, limit));
}

/** Every emoji of `usage`, the most used now first. */
export function emojiByUse(usage: EmojiUsage): string[] {
  return rankEmoji(usage, "all", MAX_TRACKED, Date.now());
}

/** What was stored, without malformed entries. */
export function sanitizeEmojiUsage(saved: unknown): EmojiUsage {
  if (!saved || typeof saved !== "object" || Array.isArray(saved)) return {};
  const usage: EmojiUsage = {};
  for (const [emoji, value] of Object.entries(saved)) {
    if (!emoji || !value || typeof value !== "object") continue;
    const { insert, reaction, at } = value as Record<string, unknown>;
    if (
      typeof insert !== "number" ||
      typeof reaction !== "number" ||
      typeof at !== "number" ||
      !Number.isFinite(insert) ||
      !Number.isFinite(reaction) ||
      !Number.isFinite(at) ||
      insert < 0 ||
      reaction < 0 ||
      insert + reaction <= 0
    )
      continue;
    usage[emoji] = { insert, reaction, at };
  }
  return usage;
}

/** Whose usage the store holds: the signed-in account, or nobody. */
let owner: string | null = null;

function load(account: string | null): EmojiUsage {
  if (!account) return {};
  try {
    return sanitizeEmojiUsage(
      JSON.parse(localStorage.getItem(EMOJI_USAGE_PREFIX + account) ?? "null"),
    );
  } catch {
    return {};
  }
}

function save(account: string, usage: EmojiUsage): void {
  try {
    const key = EMOJI_USAGE_PREFIX + account;
    if (Object.keys(usage).length === 0) localStorage.removeItem(key);
    else localStorage.setItem(key, JSON.stringify(usage));
  } catch {
    // Storage disabled or full: the history lasts for this page only.
  }
}

/** The bound account's usage; `{}` when signed out. */
export const useEmojiUsage = create<{ usage: EmojiUsage }>(() => ({
  usage: {},
}));

/**
 * Switches to the usage of the account that now owns the tab (null:
 * nobody). Called from `releaseUserScope` on every identity change, like
 * the user volumes, so this module needs no session import.
 */
export function bindEmojiUsageAccount(account: string | null): void {
  if (account === owner) return;
  owner = account;
  useEmojiUsage.setState({ usage: load(account) });
}

/**
 * Counts one use for the bound account and writes it at once. It reads the
 * stored usage first, so a use another tab wrote in between is kept.
 * Signed out, or for "", nothing is counted; nor is a server's own emoji,
 * which the other servers do not have.
 */
export function recordEmojiUse(
  emoji: string,
  kind: EmojiUse,
  now: number = Date.now(),
): void {
  if (!owner || !emoji || parseEmojiToken(emoji)) return;
  let stored: EmojiUsage;
  try {
    const raw = localStorage.getItem(EMOJI_USAGE_PREFIX + owner);
    stored =
      raw === null
        ? useEmojiUsage.getState().usage
        : sanitizeEmojiUsage(JSON.parse(raw));
  } catch {
    stored = useEmojiUsage.getState().usage;
  }
  const usage = recordedUse(stored, emoji, kind, now);
  save(owner, usage);
  useEmojiUsage.setState({ usage });
}

/** Another tab of this browser wrote (null key: storage cleared). */
export function syncEmojiUsageFromStorage(key: string | null): void {
  if (!owner) return;
  if (key !== null && key !== EMOJI_USAGE_PREFIX + owner) return;
  useEmojiUsage.setState({ usage: load(owner) });
}

if (typeof window !== "undefined" && window.addEventListener) {
  window.addEventListener("storage", (event) =>
    syncEmojiUsageFromStorage(event.key),
  );
}

/** Tests: forget the usage and the account in memory; storage stays. */
export function resetEmojiUsageForTests(): void {
  owner = null;
  useEmojiUsage.setState({ usage: {} });
}
