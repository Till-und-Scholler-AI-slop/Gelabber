// A forum's tags as its dialog edits them; they are sent with its other
// changes, so "Abbrechen" leaves them as they are.
import { randomUuid } from "../lib/uuid.ts";
import type { ForumTag } from "./types.ts";

export type TagDraft = {
  /** Holds the row's place while it has no id yet. */
  key: string;
  id: string | null;
  name: string;
  emoji: string;
};

/** In the order they are sent. */
export type TagChanges = {
  remove: string[];
  update: { id: string; patch: { name?: string; emoji?: string } }[];
  create: { name: string; emoji: string | null }[];
};

export const draftsOf = (
  tags: readonly ForumTag[],
  copied: boolean,
): TagDraft[] =>
  tags.map(({ id, name, emoji }) => ({
    key: id,
    id: copied ? null : id,
    name,
    emoji: emoji ?? "",
  }));

/** The rows that count: a new one without a name or an emoji was never filled
 * in. */
const filledIn = (drafts: readonly TagDraft[]) =>
  drafts.filter((row) => row.id !== null || row.name.trim() || row.emoji);

const sameCase = (name: string) => name.toLowerCase();

/** The updates in an order that never gives a tag a name another still has.
 * Where names go round, as in a swap, one tag steps aside first. */
function inOrder(
  saved: readonly ForumTag[],
  updates: TagChanges["update"],
): TagChanges["update"] {
  const names = new Map(saved.map((tag) => [tag.id, sameCase(tag.name)]));
  const waiting = [...updates];
  const ordered: TagChanges["update"] = [];
  while (waiting.length > 0) {
    const next = waiting.findIndex(
      ({ id, patch: { name } }) =>
        name === undefined ||
        !waiting.some(
          (other) => other.id !== id && names.get(other.id) === sameCase(name),
        ),
    );
    if (next >= 0) {
      ordered.push(...waiting.splice(next, 1));
      continue;
    }
    const { id } = waiting[0]!;
    // 32 characters, as many as a tag's name may have.
    const aside = randomUuid().replaceAll("-", "");
    names.set(id, aside);
    ordered.push({ id, patch: { name: aside } });
  }
  return ordered;
}

export function tagChanges(
  saved: readonly ForumTag[],
  drafts: readonly TagDraft[],
): TagChanges {
  const rows = filledIn(drafts);
  const changes: TagChanges = {
    remove: saved
      .filter((tag) => !rows.some((row) => row.id === tag.id))
      .map((tag) => tag.id),
    update: [],
    create: [],
  };
  for (const row of rows) {
    const name = row.name.trim();
    const was = saved.find((tag) => tag.id === row.id);
    if (!was) {
      changes.create.push({ name, emoji: row.emoji || null });
      continue;
    }
    const patch = {
      ...(name !== was.name && { name }),
      ...(row.emoji !== (was.emoji ?? "") && { emoji: row.emoji }),
    };
    if (Object.keys(patch).length > 0)
      changes.update.push({ id: was.id, patch });
  }
  return { ...changes, update: inOrder(saved, changes.update) };
}

export const anyTagChange = ({ remove, update, create }: TagChanges) =>
  remove.length + update.length + create.length > 0;

/** What is wrong with the row, as the server would refuse it. */
export function tagIssue(
  drafts: readonly TagDraft[],
  row: TagDraft,
): "required" | "taken" | null {
  const rows = filledIn(drafts);
  if (!rows.includes(row)) return null;
  const name = row.name.trim().toLowerCase();
  if (!name) return "required";
  const first = rows.find((other) => other.name.trim().toLowerCase() === name);
  return first === row ? null : "taken";
}
