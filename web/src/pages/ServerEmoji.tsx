// The server settings section "Emoji" (GEL-349): the server's own emoji for
// every member, and for `manage_server` adding, renaming and deleting them.

import {
  useEffect,
  useRef,
  useState,
  type ChangeEvent,
  type FormEvent,
} from "react";

import { ApiError } from "../api/client.ts";
import { AvatarImageError, avatarImageMessage } from "../auth/avatarImage.ts";
import { apiErrorMessage } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { confirmAction } from "../components/confirm.ts";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import { PencilIcon, TrashIcon } from "../components/Icons.tsx";
import { Modal } from "../components/Modal.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { formatDate } from "../i18n/format.ts";
import {
  EmojiImageError,
  emojiNameFrom,
  prepareEmoji,
} from "../servers/emojiImage.ts";
import { can } from "../servers/permissions.ts";
import {
  useChangeServerEmoji,
  type ServerEmojiChange,
} from "../servers/queries.ts";
import {
  EMOJI_NAME_MAX,
  SERVER_EMOJI_MAX,
  validEmojiName,
} from "../servers/rules.ts";
import type { ServerDetail, ServerEmoji } from "../servers/types.ts";

/** What the dialog asks a name for: a new picture, or an emoji there is. */
type Naming =
  { image: Blob; name: string } | { emoji: ServerEmoji; name: string };

export function ServerEmojiList({
  server,
  emoji,
}: {
  server: ServerDetail;
  emoji: readonly ServerEmoji[];
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const manage = can(server, "manage_server");
  const picker = useRef<HTMLInputElement>(null);
  const status = useInlineStatus();
  const remove = useChangeServerEmoji(server.id);
  const [naming, setNaming] = useState<Naming | null>(null);
  const full = emoji.length >= SERVER_EMOJI_MAX;
  const names = new Map(server.members.map((m) => [m.user_id, m.name]));

  const onPick = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    status.clear();
    try {
      setNaming({
        image: await prepareEmoji(file),
        name: emojiNameFrom(file.name),
      });
    } catch (error) {
      if (!(error instanceof EmojiImageError)) throw error;
      status.show({
        tone: "error",
        message:
          error.reason === "too_large"
            ? t("emoji.tooLarge")
            : error.reason === "animated"
              ? t("emoji.animated")
              : avatarImageMessage(new AvatarImageError("unreadable")),
      });
    }
  };
  const askDelete = async ({ id, name }: ServerEmoji) => {
    const shown = `:${name}:`;
    const confirmed = await confirmAction({
      title: t("emoji.deleteTitle", { name: shown }),
      message: t("emoji.deleteMessage", { name: shown }),
      confirmLabel: tc("delete"),
    });
    if (!confirmed) return;
    status.clear();
    remove.mutate(
      { kind: "delete", id },
      {
        onError: (error) =>
          status.show({
            tone: "error",
            message:
              error instanceof ApiError
                ? apiErrorMessage(error)
                : tc("notSaved"),
          }),
      },
    );
  };

  return (
    <>
      <div className="settings-actions">
        {manage ? (
          <>
            <Button
              size="sm"
              onClick={() => picker.current?.click()}
              disabled={full}
            >
              {t("emoji.add")}
            </Button>
            <input
              ref={picker}
              type="file"
              accept="image/png,image/jpeg,image/webp,image/gif"
              hidden
              aria-label={t("emoji.pickLabel")}
              onChange={(event) => void onPick(event)}
            />
          </>
        ) : null}
        <span className="settings-hint">
          {full && manage
            ? t("emoji.full", { max: SERVER_EMOJI_MAX })
            : t("emoji.count", { count: emoji.length, max: SERVER_EMOJI_MAX })}
        </span>
        <InlineStatus status={status.status} />
      </div>
      {emoji.length === 0 ? (
        <p className="settings-hint">{t("emoji.empty")}</p>
      ) : (
        <ul className="server-settings-list">
          {emoji.map((one) => {
            const name = `:${one.name}:`;
            const uploader = one.uploader_id && names.get(one.uploader_id);
            return (
              <li key={one.id} className="server-settings-row">
                <img
                  src={one.url}
                  alt=""
                  loading="lazy"
                  className="server-settings-emoji"
                />
                <div className="server-settings-row__main">
                  <span className="server-settings-row__name">{name}</span>
                  <span className="settings-hint">
                    {uploader ? `${uploader} · ` : null}
                    <time dateTime={one.created_at}>
                      {formatDate(one.created_at, { dateStyle: "medium" })}
                    </time>
                  </span>
                </div>
                {manage ? (
                  <div className="server-settings-row__actions">
                    <IconButton
                      size="sm"
                      label={t("emoji.renameLabel", { name })}
                      icon={<PencilIcon size={16} />}
                      onClick={() => setNaming({ emoji: one, name: one.name })}
                    />
                    <IconButton
                      size="sm"
                      label={t("emoji.deleteLabel", { name })}
                      icon={<TrashIcon size={16} />}
                      onClick={() => void askDelete(one)}
                    />
                  </div>
                ) : null}
              </li>
            );
          })}
        </ul>
      )}
      <Modal
        open={naming !== null}
        onClose={() => setNaming(null)}
        title={t(naming && "emoji" in naming ? "emoji.rename" : "emoji.add")}
      >
        {naming ? (
          <NameForm
            serverId={server.id}
            naming={naming}
            onClose={() => setNaming(null)}
          />
        ) : null}
      </Modal>
    </>
  );
}

function NameForm({
  serverId,
  naming,
  onClose,
}: {
  serverId: string;
  naming: Naming;
  onClose: () => void;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const form = useRef<HTMLFormElement>(null);
  const [name, setName] = useState(naming.name);
  const { errors, clearField, setFields, setForm, fromError } =
    useFormErrors(form);
  const change = useChangeServerEmoji(serverId);
  const renames = "emoji" in naming;

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (change.isPending) return;
    if (!validEmojiName(name)) {
      setFields({ name: t("emoji.nameInvalid") });
      return;
    }
    const request: ServerEmojiChange = renames
      ? { kind: "rename", id: naming.emoji.id, name }
      : { kind: "add", image: naming.image, name };
    change.mutate(request, {
      onSuccess: onClose,
      onError: (error) => {
        const fields = error instanceof ApiError ? error.fields : undefined;
        if (fields?.name)
          setFields({
            name: t(
              fields.name === "taken" ? "emoji.nameTaken" : "emoji.nameInvalid",
            ),
          });
        else if (fields?.emoji)
          setForm(t("emoji.full", { max: SERVER_EMOJI_MAX }));
        else fromError(error);
      },
    });
  };

  return (
    <form
      ref={form}
      onSubmit={onSubmit}
      noValidate
      className="flex flex-col gap-5"
    >
      {renames ? (
        <img
          src={naming.emoji.url}
          alt=""
          className="server-settings-emoji is-large"
        />
      ) : (
        <BlobPicture blob={naming.image} />
      )}
      <Field
        id="server-emoji-name"
        label={t("emoji.nameLabel")}
        hint={t("emoji.nameHint")}
        type="text"
        autoFocus
        autoComplete="off"
        maxLength={EMOJI_NAME_MAX}
        value={name}
        onChange={(event) => {
          setName(event.target.value);
          clearField("name");
        }}
        error={errors.fields.name}
      />
      <FormError message={errors.form} reference={errors.reference} />
      <div className="settings-actions">
        <SubmitButton
          pending={change.isPending}
          pendingLabel={t(renames ? "general.saving" : "emoji.adding")}
        >
          {renames ? tc("save") : t("emoji.submit")}
        </SubmitButton>
        <Button variant="ghost" onClick={onClose}>
          {tc("cancel")}
        </Button>
      </div>
    </form>
  );
}

function BlobPicture({ blob }: { blob: Blob }) {
  const picture = useRef<HTMLImageElement>(null);
  useEffect(() => {
    const url = URL.createObjectURL(blob);
    if (picture.current) picture.current.src = url;
    return () => URL.revokeObjectURL(url);
  }, [blob]);
  return (
    <img ref={picture} alt="" className="server-settings-emoji is-large" />
  );
}
