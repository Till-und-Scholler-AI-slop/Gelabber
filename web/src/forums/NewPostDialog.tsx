import { useNavigate } from "@tanstack/react-router";
import { createPortal } from "react-dom";
import {
  useEffect,
  useId,
  useRef,
  useState,
  type DragEvent,
  type FormEvent,
} from "react";

import { ApiError } from "../api/client.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { fieldMessage } from "../auth/rules.ts";
import { useUserId } from "../auth/scope.ts";
import { AttachedFiles } from "../components/AttachedFiles.tsx";
import { AttachmentDialog } from "../components/AttachmentDialog.tsx";
import { ChannelTopicDetails } from "../components/ChannelTopic.tsx";
import { FormError } from "../components/FormError.tsx";
import { MassMentionBar } from "../components/MassMentionBar.tsx";
import { PaperclipIcon, SmileIcon } from "../components/Icons.tsx";
import {
  MessageTextField,
  useMessageText,
  useWhenTextReady,
} from "../components/MessageTextField.tsx";
import { Modal } from "../components/Modal.tsx";
import { PictureEditor } from "../components/PictureEditor.tsx";
import { EmojiTray } from "../components/Tray.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { GhostButton } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Input } from "../components/ui/Input.tsx";
import { useMassMentionReach } from "../components/useMassMentionReach.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { forums } from "../i18n/catalogs/forums.ts";
import { useAttachmentLimits } from "../messages/attachmentLimits.ts";
import {
  carriesFiles,
  droppedFiles,
  pastedFiles,
} from "../messages/clipboard.ts";
import type { Reach } from "../messages/massMention.ts";
import { emojiForDraft } from "../messages/emojiCodes.ts";
import { recordEmojiUse } from "../messages/emojiUsage.ts";
import { CONTENT_MAX, type AttachmentLimits } from "../messages/rules.ts";
import { can } from "../servers/permissions.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import { TagToggles } from "./TagChips.tsx";
import { POST_TITLE_MAX } from "./types.ts";
import { usePostFiles } from "./usePostFiles.ts";
import { isTagGone } from "./queries.ts";
import { usePublishPost } from "./usePublishPost.ts";
import "./forums.css";

type Props = { server: ServerDetail; forum: Channel; onClose: () => void };

export function NewPostDialog({ open, ...props }: Props & { open: boolean }) {
  const t = useT(forums);
  const [dirty, setDirty] = useState(false);
  // The form's buttons, in the dialog's foot.
  const [foot, setFoot] = useState<HTMLElement | null>(null);
  return (
    <Modal
      open={open}
      onClose={props.onClose}
      title={t("list.new")}
      wide
      dirty={dirty}
      footer={<div ref={setFoot} className="contents" />}
    >
      {open ? <NewPostForm {...props} foot={foot} onDirty={setDirty} /> : null}
    </Modal>
  );
}

/** What the server has against the files, which have no field that could say
 * it; `null` for any other error. */
function refusedFiles(error: unknown, limits: AttachmentLimits): string | null {
  if (!(error instanceof ApiError)) return null;
  const { title, content, tag_ids, ...files } = error.fields;
  if (title || content || tag_ids) return null;
  const said = Object.entries(files).flatMap(([field, code]) =>
    code ? [fieldMessage(field, code, limits)] : [],
  );
  return said.join(" ") || null;
}

function NewPostForm({
  server,
  forum,
  onClose,
  foot,
  onDirty,
}: Props & {
  foot: HTMLElement | null;
  onDirty: (dirty: boolean) => void;
}) {
  const t = useT(forums);
  const tChat = useT(chat);
  const tc = useT(common);
  const id = useId();
  const form = useRef<HTMLFormElement>(null);
  const navigate = useNavigate();
  const { errors, clearField, setFields, setForm, fromError, cooldown } =
    useFormErrors(form);
  const [title, setTitle] = useState("");
  const [chosen, setChosen] = useState<string[]>([]);
  const clearContent = () => clearField("content");
  const text = useMessageText("", CONTENT_MAX, clearContent);
  const limits = useAttachmentLimits(useUserId());
  const files = usePostFiles(limits);
  const mayAttach = can(server, "send_files");
  const [editing, setEditing] = useState<File | null>(null);
  const [cropping, setCropping] = useState<File | null>(null);
  const [picking, setPicking] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  const { publish, percent } = usePublishPost(server.id, forum.id);
  const pending = percent !== null;
  const reachOf = useMassMentionReach(server.id);
  // The question whether the text should notify so many people; the next edit
  // drops it. `n` counts the times it was asked.
  const [asked, setAsked] = useState<{
    draft: string;
    reach: Reach;
    n: number;
  } | null>(null);
  if (asked && asked.draft !== text.draft) setAsked(null);
  const tags = forum.tags ?? [];
  // One can be deleted while the dialog is open.
  const tagIds = chosen.filter((id) => tags.some((tag) => tag.id === id));
  const gallery = forum.kind === "media";
  const needsTag = forum.require_tag === true && tags.length > 0;

  const missing =
    (!gallery && !title.trim()) ||
    (files.files.length === 0 && (gallery || text.draft.trim() === "")) ||
    (needsTag && tagIds.length === 0);

  const dirty =
    title.trim() !== "" ||
    text.dirty ||
    tagIds.length > 0 ||
    files.files.length > 0;
  useEffect(() => {
    onDirty(dirty);
    return () => onDirty(false);
  }, [dirty, onDirty]);

  const attach = (next: File[], folders = 0) => {
    if (next.length > 0 || folders > 0) clearContent();
    files.add(next, folders);
  };
  const insert = (emoji: string, keepOpen: boolean) => {
    if (!keepOpen) setPicking(false);
    recordEmojiUse(emoji, "insert");
    const { draft, input } = text;
    const start = input.current?.selectionStart ?? draft.length;
    const end = input.current?.selectionEnd ?? start;
    const before = draft.slice(0, start);
    text.setTyped(before + emojiForDraft(emoji, before) + draft.slice(end));
    clearContent();
  };

  const send = (confirmed: boolean) => {
    if (pending) return;
    const wrong = {
      ...(!title.trim() &&
        !gallery && { title: fieldMessage("title", "required") }),
      ...(text.code
        ? { content: fieldMessage("content", text.code) }
        : files.files.length === 0 &&
          (gallery || !text.wire) && {
            content: t(gallery ? "new.fileRequired" : "new.textRequired"),
          }),
      ...(needsTag &&
        tagIds.length === 0 && { tag_ids: t("new.tagsRequired") }),
    };
    if (Object.keys(wrong).length > 0) {
      setAsked(null);
      setFields(wrong);
      return;
    }
    const reach = confirmed ? null : reachOf(text.wire);
    if (reach) {
      setAsked((was) => ({ draft: text.draft, reach, n: (was?.n ?? 0) + 1 }));
      return;
    }
    setAsked(null);
    const post = { title: title.trim(), content: text.wire, tag_ids: tagIds };
    publish(post, files.files).then(
      (done) => {
        if (done.state === "stopped") return;
        if (done.state === "refused") {
          setForm(done.reasons.join(" "));
          return;
        }
        onClose();
        void navigate({
          to: "/s/$serverId/c/$channelId",
          params: { serverId: server.id, channelId: done.post.id },
        });
      },
      (error: unknown) => {
        const refused = refusedFiles(error, limits);
        if (refused) setForm(refused);
        else if (isTagGone(error)) setFields({ tag_ids: t("tags.gone") });
        else fromError(error);
      },
    );
  };
  const submit = useWhenTextReady(text, () => send(false));
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    submit();
  };
  const onDrag = (event: DragEvent<HTMLFormElement>) => {
    if (!mayAttach || !carriesFiles(event.dataTransfer)) return;
    event.preventDefault();
    if (event.type !== "drop") return;
    const dropped = droppedFiles(event.dataTransfer);
    attach(dropped.files, dropped.folders);
  };
  const titleLabel = t(gallery ? "new.titleOptional" : "new.titleLabel");
  const tagsId = `${id}-tags`;
  const tagsError = errors.fields.tag_ids;
  return (
    <>
      <form
        ref={form}
        id={id}
        onSubmit={onSubmit}
        onDragOver={onDrag}
        onDrop={onDrag}
        noValidate
        className="new-post"
      >
        {forum.topic ? (
          <ChannelTopicDetails topic={forum.topic} guideline />
        ) : null}
        <Input
          bare
          className="new-post__title"
          aria-label={titleLabel}
          placeholder={titleLabel}
          invalid={Boolean(errors.fields.title)}
          aria-describedby={errors.fields.title ? `${id}-title` : undefined}
          type="text"
          autoFocus
          autoComplete="off"
          maxLength={POST_TITLE_MAX}
          value={title}
          onChange={(event) => {
            setTitle(event.target.value);
            clearField("title");
          }}
        />
        {errors.fields.title ? (
          <p id={`${id}-title`} className="ui-field-error">
            {errors.fields.title}
          </p>
        ) : null}
        <div
          className="channel-topic-field"
          onPaste={(event) => {
            const pasted = mayAttach ? pastedFiles(event.clipboardData) : [];
            if (pasted.length === 0) return;
            event.preventDefault();
            attach(pasted);
          }}
        >
          <MessageTextField
            text={text}
            label={t(gallery ? "new.textOptional" : "new.textLabel")}
            bare
            hint={gallery ? t("new.fileHint") : undefined}
            error={
              text.code
                ? fieldMessage("content", text.code)
                : errors.fields.content
            }
            rows={6}
            onChange={clearContent}
          />
        </div>
        <div className="new-post__tools">
          <IconButton
            size="xs"
            label={tChat("composer.insertEmoji")}
            icon={<SmileIcon size={18} />}
            aria-expanded={picking}
            onClick={() => setPicking(!picking)}
          />
          {mayAttach ? (
            <IconButton
              size="xs"
              label={tChat("composer.attachFile")}
              icon={<PaperclipIcon size={18} />}
              onClick={() => picker.current?.click()}
            />
          ) : null}
          <input
            ref={picker}
            type="file"
            multiple
            hidden
            aria-label={tChat("composer.attachFile")}
            onChange={(event) => {
              attach([...(event.target.files ?? [])]);
              event.target.value = "";
            }}
          />
        </div>
        {picking ? (
          <EmojiTray
            label={tChat("composer.insertEmoji")}
            onClose={() => {
              setPicking(false);
              text.input.current?.focus();
            }}
            onSelect={insert}
          />
        ) : null}
        {files.files.length > 0 ? (
          <AttachedFiles
            files={files.files}
            previews={files.previews}
            onEdit={setEditing}
            onCrop={setCropping}
            onRemove={files.remove}
          />
        ) : null}
        {files.note ? (
          <p role="status" className="ui-field-error">
            {files.note}
          </p>
        ) : null}
        {tags.length > 0 ? (
          <div className="ui-form-field">
            <TagToggles
              tags={tags}
              ids={tagIds}
              onChange={(next) => {
                setChosen(next);
                clearField("tag_ids");
              }}
              label={t("tags.label")}
              describedBy={needsTag || tagsError ? tagsId : undefined}
            />
            {tagsError || needsTag ? (
              <p
                id={tagsId}
                className={tagsError ? "ui-field-error" : "ui-hint"}
              >
                {tagsError ?? t("new.tagsRequired")}
              </p>
            ) : null}
          </div>
        ) : null}
        <FormError message={errors.form} reference={errors.reference} />
        {asked ? (
          <MassMentionBar
            // Asked again, it takes the keyboard again.
            key={asked.n}
            reach={asked.reach}
            onSend={() => send(true)}
            onEdit={() => {
              setAsked(null);
              text.input.current?.focus();
            }}
          />
        ) : null}
      </form>
      {foot
        ? createPortal(
            <>
              <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
              <SubmitButton
                form={id}
                pending={pending}
                pendingLabel={
                  percent !== null && files.files.length > 0 && percent < 100
                    ? t("new.uploading", { percent })
                    : t("new.submitting")
                }
                cooldown={cooldown}
                // Not `disabled`: Enter still says what is missing.
                aria-disabled={missing || undefined}
              >
                {t("new.submit")}
              </SubmitButton>
            </>,
            foot,
          )
        : null}
      {text.suggestions.dialog}
      {editing ? (
        <AttachmentDialog
          file={editing}
          preview={files.previews.get(editing)}
          onReplace={(edited) => {
            const refused = files.replace(editing, edited);
            if (refused === null) setEditing(edited);
            return refused;
          }}
          onClose={() => setEditing(null)}
        />
      ) : null}
      {cropping ? (
        <PictureEditor
          file={cropping}
          onApply={(edited) => files.replace(cropping, edited)}
          // The picture that opened this is gone.
          onApplied={() => text.input.current?.focus()}
          onClose={() => setCropping(null)}
        />
      ) : null}
    </>
  );
}
