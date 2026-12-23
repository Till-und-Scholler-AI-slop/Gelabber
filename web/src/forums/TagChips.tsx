import { useT } from "../i18n/catalog.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import type { ForumTag } from "./types.ts";
import "./forums.css";

function TagLabel({ tag }: { tag: ForumTag }) {
  return (
    <>
      {tag.emoji ? <span aria-hidden="true">{tag.emoji}</span> : null}
      {tag.name}
    </>
  );
}

/** The tags of a post, in the forum's order. */
export function TagChips({
  tags,
  ids,
  className,
}: {
  tags: readonly ForumTag[];
  ids: readonly string[];
  className?: string;
}) {
  const t = useT(forums);
  const shown = tags.filter((tag) => ids.includes(tag.id));
  if (shown.length === 0) return null;
  return (
    <ul
      className={["forum-tags", className].filter(Boolean).join(" ")}
      aria-label={t("tags.label")}
    >
      {shown.map((tag) => (
        <li key={tag.id} className="forum-tag">
          <TagLabel tag={tag} />
        </li>
      ))}
    </ul>
  );
}

/** Tags to switch on and off: a filter, or those a post gets. */
export function TagToggles({
  tags,
  ids,
  onChange,
  label,
  describedBy,
}: {
  tags: readonly ForumTag[];
  ids: readonly string[];
  onChange: (ids: string[]) => void;
  label: string;
  describedBy?: string;
}) {
  return (
    <div
      role="group"
      aria-label={label}
      aria-describedby={describedBy}
      className="ui-chip-group"
    >
      {tags.map((tag) => {
        const on = ids.includes(tag.id);
        return (
          <button
            key={tag.id}
            type="button"
            aria-pressed={on}
            className="ui-chip forum-tag-toggle"
            onClick={() =>
              onChange(
                on ? ids.filter((id) => id !== tag.id) : [...ids, tag.id],
              )
            }
          >
            <TagLabel tag={tag} />
          </button>
        );
      })}
    </div>
  );
}
