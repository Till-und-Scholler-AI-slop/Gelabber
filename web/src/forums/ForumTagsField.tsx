import { useRef } from "react";

import { TrashIcon, PlusIcon } from "../components/Icons.tsx";
import { StandardEmojiButton } from "../components/StandardEmojiButton.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Input } from "../components/ui/Input.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useT } from "../i18n/catalog.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import { randomUuid } from "../lib/uuid.ts";
import { tagIssue, type TagDraft } from "./tagDrafts.ts";
import { FORUM_TAGS_MAX, TAG_NAME_MAX } from "./types.ts";
import type { ForumFields } from "./useForumFields.ts";
import "./forums.css";

const ISSUE = {
  required: "tags.nameRequired",
  taken: "tags.nameTaken",
} as const;

/** The part "Tags" of a forum's dialog. `checked` once it was submitted: the
 * rows then say what is wrong. */
export function ForumTagsField({
  fields,
  checked,
}: {
  fields: ForumFields;
  checked: boolean;
}) {
  const t = useT(forums);
  const { tags, setTags, requireTag, setRequireTag } = fields;
  const add = useRef<HTMLButtonElement>(null);
  const change = (key: string, patch: Partial<TagDraft>) =>
    setTags(tags.map((row) => (row.key === key ? { ...row, ...patch } : row)));
  return (
    <fieldset className="forum-tags-field">
      <legend className="ui-label">{t("tags.label")}</legend>
      <p className="ui-hint">{t("tags.hint", { max: FORUM_TAGS_MAX })}</p>
      {tags.length > 0 ? (
        <ul className="forum-tags-field__rows">
          {tags.map((row) => {
            const issue = checked ? tagIssue(tags, row) : null;
            const name = row.name.trim();
            const error = `forum-tag-error-${row.key}`;
            return (
              <li key={row.key}>
                <StandardEmojiButton
                  title={t("tags.emoji")}
                  value={row.emoji}
                  onChange={(emoji) => change(row.key, { emoji })}
                />
                <Input
                  aria-label={t("tags.name")}
                  aria-invalid={issue ? true : undefined}
                  aria-describedby={issue ? error : undefined}
                  autoFocus={row.id === null && name === ""}
                  maxLength={TAG_NAME_MAX}
                  value={row.name}
                  onChange={(event) =>
                    change(row.key, { name: event.target.value })
                  }
                />
                <IconButton
                  size="sm"
                  label={
                    name ? t("tags.remove", { name }) : t("tags.removeEmpty")
                  }
                  icon={<TrashIcon size={16} />}
                  onClick={() => {
                    setTags(tags.filter((other) => other.key !== row.key));
                    add.current?.focus();
                  }}
                />
                {issue ? (
                  <p
                    id={error}
                    role="alert"
                    className="ui-field-error forum-tags-field__error"
                  >
                    {t(ISSUE[issue])}
                  </p>
                ) : null}
              </li>
            );
          })}
        </ul>
      ) : null}
      <Button
        ref={add}
        size="sm"
        className="forum-tags-field__add"
        aria-disabled={tags.length >= FORUM_TAGS_MAX}
        icon={<PlusIcon size={14} />}
        onClick={() => {
          if (tags.length < FORUM_TAGS_MAX)
            setTags([
              ...tags,
              { key: randomUuid(), id: null, name: "", emoji: "" },
            ]);
        }}
      >
        {t("tags.add")}
      </Button>
      <Switch
        label={t("tags.require")}
        checked={requireTag}
        onChange={(event) => setRequireTag(event.target.checked)}
      />
    </fieldset>
  );
}
