// The server settings section "Bots" (GEL-292): creating a bot, its name,
// picture and roles, a new token, and deleting it. A token shows once, in
// the dialog of the call that made it.

import { useRef, useState, type FormEvent } from "react";

import { ApiError } from "../api/client.ts";
import { AVATAR_TARGET } from "../auth/avatarImage.ts";
import { useUserId } from "../auth/scope.ts";
import { errorMessage, fieldMessage, validateName } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { Avatar } from "../components/Avatar.tsx";
import { BotLabel } from "../components/BotLabel.tsx";
import { confirmAction } from "../components/confirm.ts";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import { KeyIcon, PencilIcon, TrashIcon } from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { MemberRolePicker, RoleChips } from "../components/MemberRoles.tsx";
import { Modal } from "../components/Modal.tsx";
import { PictureActions } from "../components/PictureActions.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { notify, notifyError } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { CopyButton } from "../components/ui/CopyButton.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Input } from "../components/ui/Input.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { formatDate } from "../i18n/format.ts";
import {
  createBot,
  deleteBot,
  newBotToken,
  renameBot,
  setBotPicture,
} from "../servers/api.ts";
import { copyText } from "../servers/clipboard.ts";
import { useBotChange, useBots } from "../servers/queries.ts";
import { mayChangeBot } from "../servers/roles.ts";
import { BOTS_MAX } from "../servers/rules.ts";
import type { Bot, ServerDetail } from "../servers/types.ts";
import { REPOSITORY_URL } from "./about.ts";
import "../components/invite.css";

const DOCS_URL = `${REPOSITORY_URL}/blob/main/docs/native/bot-api.md`;

const day = (at: string) => formatDate(at, { dateStyle: "medium" });

/** A token just made, and whose. */
type Secret = { name: string; token: string };

export function BotList({
  server,
  onManageRoles,
}: {
  server: ServerDetail;
  onManageRoles: () => void;
}) {
  const t = useT(serverSettings);
  const { data: bots, error, isFetching, refetch } = useBots(server.id);
  const [creating, setCreating] = useState(false);
  const [editing, setEditing] = useState<string | null>(null);
  const [secret, setSecret] = useState<Secret | null>(null);

  if (!bots)
    return error ? (
      <LoadError
        message={t("bots.loadFailed")}
        pending={isFetching}
        onRetry={() => void refetch()}
      />
    ) : (
      <p className="settings-hint">{t("bots.loading")}</p>
    );

  const full = bots.length >= BOTS_MAX;
  const edited = bots.find((bot) => bot.user_id === editing);
  return (
    <>
      <div className="settings-actions">
        <Button size="sm" onClick={() => setCreating(true)} disabled={full}>
          {t("bots.create")}
        </Button>
        <span className="settings-hint">
          {full
            ? errorMessage("bots_full")
            : t("bots.count", { count: bots.length, max: BOTS_MAX })}
        </span>
        <span className="settings-hint">
          <a
            href={DOCS_URL}
            target="_blank"
            rel="noopener noreferrer"
            className="settings-link"
          >
            {t("bots.docs")}
          </a>
        </span>
      </div>
      {bots.length === 0 ? (
        <p className="settings-hint">{t("bots.empty")}</p>
      ) : (
        <ul className="server-settings-list">
          {bots.map((bot) => (
            <BotRow
              key={bot.user_id}
              server={server}
              bot={bot}
              onEdit={() => setEditing(bot.user_id)}
              onToken={(token) => setSecret({ name: bot.name, token })}
              onManageRoles={onManageRoles}
            />
          ))}
        </ul>
      )}
      <Modal
        open={creating}
        onClose={() => setCreating(false)}
        title={t("bots.create")}
      >
        <CreateForm
          serverId={server.id}
          onClose={() => setCreating(false)}
          onCreated={(made) => {
            setCreating(false);
            setSecret(made);
          }}
        />
      </Modal>
      <Modal
        open={edited !== undefined}
        onClose={() => setEditing(null)}
        title={t("bots.edit")}
      >
        {edited ? (
          <EditForm
            serverId={server.id}
            bot={edited}
            onClose={() => setEditing(null)}
          />
        ) : null}
      </Modal>
      <SecretDialog secret={secret} onClose={() => setSecret(null)} />
    </>
  );
}

function BotRow({
  server,
  bot,
  onEdit,
  onToken,
  onManageRoles,
}: {
  server: ServerDetail;
  bot: Bot;
  onEdit: () => void;
  onToken: (token: string) => void;
  onManageRoles: () => void;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const me = useUserId();
  const { name, created_by: creator } = bot;
  // Absent for a moment after creating it: the server's event brings it.
  const member = server.members.find((m) => m.user_id === bot.user_id);
  const token = useBotChange(server.id, () =>
    newBotToken(server.id, bot.user_id),
  );
  const remove = useBotChange(server.id, () =>
    deleteBot(server.id, bot.user_id),
  );
  const busy = token.isPending || remove.isPending;

  const askToken = async () => {
    const confirmed = await confirmAction({
      title: t("bots.tokenTitle", { name }),
      message: t("bots.tokenMessage"),
      confirmLabel: t("bots.tokenConfirm"),
    });
    if (!confirmed) return;
    token.mutate(undefined, {
      onSuccess: (made) => onToken(made.token),
      onError: (error) => {
        if (error instanceof ApiError && error.code === "permission_not_held")
          notify(t("bots.tokenRefused"));
        else notifyError(error, tc("notSaved"));
      },
    });
  };
  const askDelete = async () => {
    const confirmed = await confirmAction({
      title: t("bots.deleteTitle", { name }),
      message: t("bots.deleteMessage"),
      confirmLabel: tc("delete"),
    });
    if (confirmed)
      remove.mutate(undefined, {
        onError: (error) => notifyError(error, tc("notSaved")),
      });
  };

  return (
    <li className="server-settings-row">
      <Avatar id={bot.user_id} name={name} url={bot.avatar_url} />
      <div className="server-settings-row__main">
        <span className="server-settings-row__name">
          {name}
          <BotLabel of={{ bot: true }} />
        </span>
        <span className="settings-hint">
          {creator
            ? t("bots.createdBy", {
                name: creator.name,
                date: day(bot.created_at),
              })
            : t("bots.created", { date: day(bot.created_at) })}
          {" · "}
          {bot.last_used_at
            ? t("bots.used", {
                date: formatDate(bot.last_used_at, {
                  dateStyle: "medium",
                  timeStyle: "short",
                }),
              })
            : t("bots.unused")}
        </span>
      </div>
      {member ? (
        <>
          <RoleChips server={server} roleIds={member.role_ids} />
          <MemberRolePicker
            server={server}
            member={member}
            onManage={onManageRoles}
          />
        </>
      ) : null}
      {member && !mayChangeBot(server, me, member) ? null : (
        <div className="server-settings-row__actions">
          <IconButton
            size="sm"
            label={t("bots.editLabel", { name })}
            icon={<PencilIcon size={16} />}
            disabled={busy}
            onClick={onEdit}
          />
          <IconButton
            size="sm"
            label={t("bots.tokenLabel", { name })}
            icon={<KeyIcon size={16} />}
            disabled={busy}
            onClick={() => void askToken()}
          />
          <IconButton
            size="sm"
            label={t("bots.deleteLabel", { name })}
            icon={<TrashIcon size={16} />}
            disabled={busy}
            onClick={() => void askDelete()}
          />
        </div>
      )}
    </li>
  );
}

function CreateForm({
  serverId,
  onClose,
  onCreated,
}: {
  serverId: string;
  onClose: () => void;
  onCreated: (made: Secret) => void;
}) {
  const t = useT(serverSettings);
  const create = useBotChange(serverId, (name: string) =>
    createBot(serverId, name),
  );
  return (
    <NameForm
      initial=""
      submit={t("bots.create")}
      pendingLabel={t("bots.creating")}
      pending={create.isPending}
      onClose={onClose}
      onSubmit={(name, onError) =>
        create.mutate(name, { onSuccess: onCreated, onError })
      }
    />
  );
}

function EditForm({
  serverId,
  bot,
  onClose,
}: {
  serverId: string;
  bot: Bot;
  onClose: () => void;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const rename = useBotChange(serverId, (name: string) =>
    renameBot(serverId, bot.user_id, name),
  );
  const picture = useBotChange(serverId, (image: Blob | null) =>
    setBotPicture(serverId, bot.user_id, image),
  );
  return (
    <div className="flex flex-col gap-5">
      <div className="settings-avatar-row">
        <Avatar
          id={bot.user_id}
          name={bot.name}
          url={bot.avatar_url}
          size="lg"
        />
        <div className="settings-avatar-actions">
          <PictureActions
            picture={picture}
            shown={bot.avatar_url !== null}
            target={AVATAR_TARGET}
            upload={t("bots.pictureUpload")}
            pickLabel={t("bots.picturePick")}
          />
        </div>
      </div>
      <NameForm
        initial={bot.name}
        submit={tc("save")}
        pendingLabel={t("general.saving")}
        pending={rename.isPending}
        onClose={onClose}
        onSubmit={(name, onError) =>
          rename.mutate(name, { onSuccess: onClose, onError })
        }
      />
    </div>
  );
}

function NameForm({
  initial,
  submit,
  pendingLabel,
  pending,
  onClose,
  onSubmit,
}: {
  initial: string;
  submit: string;
  pendingLabel: string;
  pending: boolean;
  onClose: () => void;
  onSubmit: (name: string, onError: (error: unknown) => void) => void;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const form = useRef<HTMLFormElement>(null);
  const [name, setName] = useState(initial);
  const { errors, clearField, setFields, fromError } = useFormErrors(form);
  const send = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (pending) return;
    const code = validateName(name);
    if (code) setFields({ name: fieldMessage("name", code) });
    else onSubmit(name.trim(), fromError);
  };
  return (
    <form ref={form} onSubmit={send} noValidate className="flex flex-col gap-5">
      <Field
        id="server-bot-name"
        label={t("bots.nameLabel")}
        type="text"
        autoFocus
        autoComplete="off"
        value={name}
        onChange={(event) => {
          setName(event.target.value);
          clearField("name");
        }}
        error={errors.fields.name}
      />
      <FormError message={errors.form} reference={errors.reference} />
      <div className="settings-actions">
        <SubmitButton pending={pending} pendingLabel={pendingLabel}>
          {submit}
        </SubmitButton>
        <Button variant="ghost" onClick={onClose}>
          {tc("cancel")}
        </Button>
      </div>
    </form>
  );
}

/** The one time a token shows. Closing it uncopied asks first. */
function SecretDialog({
  secret,
  onClose,
}: {
  secret: Secret | null;
  onClose: () => void;
}) {
  const t = useT(serverSettings);
  const [copied, setCopied] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const close = () => {
    setFailed(false);
    onClose();
  };
  return (
    <Modal
      open={secret !== null}
      onClose={close}
      title={secret ? t("bots.secretTitle", { name: secret.name }) : ""}
      dirty={secret !== null && copied !== secret.token}
    >
      {secret ? (
        <div className="flex flex-col gap-5">
          <p>{t("bots.secretLead")}</p>
          <div className="invite-panel__link">
            <Input
              readOnly
              value={secret.token}
              aria-label={t("bots.secretField")}
              onFocus={(event) => event.currentTarget.select()}
              onCopy={() => setCopied(secret.token)}
              className="invite-panel__url"
            />
            <CopyButton
              onCopy={async () => {
                const done = await copyText(secret.token);
                setFailed(!done);
                if (done) setCopied(secret.token);
                return done;
              }}
            >
              {t("bots.secretCopy")}
            </CopyButton>
          </div>
          <FormError message={failed ? t("bots.secretCopyFailed") : null} />
          <div className="settings-actions">
            <Button variant="primary" onClick={close}>
              {t("bots.secretDone")}
            </Button>
          </div>
        </div>
      ) : null}
    </Modal>
  );
}
