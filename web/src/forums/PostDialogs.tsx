import { useId, useState, type FormEvent, type ReactNode } from "react";

import { useFormErrors } from "../auth/useFormErrors.ts";
import { fieldMessage } from "../auth/rules.ts";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import { Modal } from "../components/Modal.tsx";
import { GhostButton } from "../components/ui/Button.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import type { Channel } from "../servers/types.ts";
import { isTagGone, usePostActions } from "./queries.ts";
import { TagToggles } from "./TagChips.tsx";
import { POST_TITLE_MAX, type PostCard, type PostPatch } from "./types.ts";

type DialogProps = { post: PostCard; open: boolean; onClose: () => void };

/** Sends one change of the post and closes, or says why it was refused. */
function useSavePost(post: PostCard, onClose: () => void) {
  const t = useT(forums);
  const { change } = usePostActions(post);
  const form = useFormErrors();
  const [pending, setPending] = useState(false);
  const save = (patch: PostPatch) => {
    if (pending) return;
    setPending(true);
    change(patch)
      .then(onClose, (error: unknown) => {
        if (isTagGone(error)) form.setFields({ tag_ids: t("tags.gone") });
        else form.fromError(error);
      })
      .finally(() => setPending(false));
  };
  return { ...form, pending, save };
}

function PostForm({
  error,
  pending,
  missing,
  onSubmit,
  onClose,
  children,
}: {
  error: string | null;
  pending: boolean;
  /** A required field is empty: Enter still says which. */
  missing: boolean;
  onSubmit: () => void;
  onClose: () => void;
  children: ReactNode;
}) {
  const t = useT(forums);
  const tc = useT(common);
  return (
    <form
      noValidate
      className="new-post"
      onSubmit={(event: FormEvent) => {
        event.preventDefault();
        onSubmit();
      }}
    >
      {children}
      <FormError message={error} />
      <div className="dialog-foot">
        <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
        <SubmitButton
          pending={pending}
          pendingLabel={t("post.saving")}
          aria-disabled={missing || undefined}
        >
          {tc("save")}
        </SubmitButton>
      </div>
    </form>
  );
}

export function PostTitleDialog({
  post,
  forum,
  open,
  onClose,
}: DialogProps & { forum: Channel }) {
  const t = useT(forums);
  const [title, setTitle] = useState<string | null>(null);
  const close = () => {
    setTitle(null);
    onClose();
  };
  return (
    <Modal
      open={open}
      onClose={close}
      title={t("post.editTitle")}
      dirty={title !== null && title !== post.title}
    >
      {open ? (
        <TitleForm
          post={post}
          optional={forum.kind === "media"}
          title={title ?? post.title}
          onTitle={setTitle}
          onClose={close}
        />
      ) : null}
    </Modal>
  );
}

function TitleForm({
  post,
  optional,
  title,
  onTitle,
  onClose,
}: {
  post: PostCard;
  /** A media channel's post may go without. */
  optional: boolean;
  title: string;
  onTitle: (title: string) => void;
  onClose: () => void;
}) {
  const t = useT(forums);
  const id = useId();
  const { errors, clearField, setFields, pending, save } = useSavePost(
    post,
    onClose,
  );
  return (
    <PostForm
      error={errors.form}
      pending={pending}
      missing={!optional && !title.trim()}
      onClose={onClose}
      onSubmit={() => {
        const next = title.trim();
        if (!next && !optional)
          setFields({ title: fieldMessage("title", "required") });
        else if (next === post.title) onClose();
        else save({ title: next });
      }}
    >
      <Field
        id={id}
        label={t(optional ? "new.titleOptional" : "new.titleLabel")}
        autoFocus
        autoComplete="off"
        maxLength={POST_TITLE_MAX}
        value={title}
        onChange={(event) => {
          onTitle(event.target.value);
          clearField("title");
        }}
        error={errors.fields.title}
      />
    </PostForm>
  );
}

export function PostTagsDialog({
  post,
  forum,
  open,
  onClose,
}: DialogProps & { forum: Channel }) {
  const t = useT(forums);
  return (
    <Modal open={open} onClose={onClose} title={t("post.editTags")}>
      {open ? <TagsForm post={post} forum={forum} onClose={onClose} /> : null}
    </Modal>
  );
}

function TagsForm({
  post,
  forum,
  onClose,
}: {
  post: PostCard;
  forum: Channel;
  onClose: () => void;
}) {
  const t = useT(forums);
  const id = useId();
  const tags = forum.tags ?? [];
  const [chosen, setChosen] = useState(post.tag_ids);
  // One can be deleted while the dialog is open.
  const ids = chosen.filter((id) => tags.some((tag) => tag.id === id));
  const { errors, clearField, setFields, pending, save } = useSavePost(
    post,
    onClose,
  );
  const error = errors.fields.tag_ids;
  return (
    <PostForm
      error={errors.form}
      pending={pending}
      missing={forum.require_tag === true && ids.length === 0}
      onClose={onClose}
      onSubmit={() => {
        if (forum.require_tag && ids.length === 0)
          setFields({ tag_ids: t("new.tagsRequired") });
        else save({ tag_ids: ids });
      }}
    >
      <div className="ui-form-field">
        <TagToggles
          tags={tags}
          ids={ids}
          onChange={(next) => {
            setChosen(next);
            clearField("tag_ids");
          }}
          label={t("tags.label")}
          describedBy={error ? id : undefined}
        />
        {error ? (
          <p id={id} role="alert" className="ui-field-error">
            {error}
          </p>
        ) : null}
      </div>
    </PostForm>
  );
}
