// The webhooks of a server's text channels (GEL-337): the server settings
// section "Integrationen" lists all of them, "Kanal bearbeiten" those of its
// channel. An address shows once, in the dialog of the call that made it.

import { useState } from "react";

import { ApiError } from "../api/client.ts";
import { AVATAR_TARGET } from "../auth/avatarImage.ts";
import { errorMessage } from "../auth/rules.ts";
import { Avatar } from "../components/Avatar.tsx";
import { BotLabel } from "../components/BotLabel.tsx";
import { confirmAction } from "../components/confirm.ts";
import { KeyIcon, PencilIcon, TrashIcon } from "../components/Icons.tsx";
import { LoadError } from "../components/LoadError.tsx";
import { Modal } from "../components/Modal.tsx";
import { NameForm } from "../components/NameForm.tsx";
import { PictureActions } from "../components/PictureActions.tsx";
import { SecretDialog } from "../components/SecretDialog.tsx";
import { notify, notifyError } from "../components/toasts.ts";
import { Button } from "../components/ui/Button.tsx";
import { FormField } from "../components/ui/FormField.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Select } from "../components/ui/Select.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { formatDate } from "../i18n/format.ts";
import {
  createWebhook,
  deleteWebhook,
  newWebhookToken,
  setWebhookPicture,
  updateWebhook,
  webhookUrl,
} from "../servers/api.ts";
import { isPendingId } from "../servers/pendingId.ts";
import { useWebhookChange, useWebhooks } from "../servers/queries.ts";
import { WEBHOOKS_PER_CHANNEL, WEBHOOKS_PER_SERVER } from "../servers/rules.ts";
import type {
  Channel,
  NewWebhook,
  ServerDetail,
  Webhook,
} from "../servers/types.ts";
import { REPOSITORY_URL } from "./about.ts";
import "./settings.css";
import "./serverWebhooks.css";

const DOCS_URL = `${REPOSITORY_URL}/blob/main/docs/native/webhook-api.md`;

/** Refused with `permission_not_held`: the caller may not mention everyone,
 * so no webhook of theirs does. */
const mentionsRefused = (error: unknown) =>
  error instanceof ApiError && error.code === "permission_not_held";

export function WebhookList({
  server,
  channel,
}: {
  server: ServerDetail;
  /** Only this channel's. */
  channel?: Channel;
}) {
  const t = useT(serverSettings);
  const { data, error, isFetching, refetch } = useWebhooks(server.id);
  const [creating, setCreating] = useState(false);
  const [editing, setEditing] = useState<string | null>(null);
  const [made, setMade] = useState<NewWebhook | null>(null);

  if (!data)
    return error ? (
      <LoadError
        message={t("webhooks.loadFailed")}
        pending={isFetching}
        onRetry={() => void refetch()}
      />
    ) : (
      <p className="settings-hint">{t("webhooks.loading")}</p>
    );

  const webhooks = channel
    ? data.filter((webhook) => webhook.channel_id === channel.id)
    : data;
  const max = channel ? WEBHOOKS_PER_CHANNEL : WEBHOOKS_PER_SERVER;
  const channels = channel
    ? [channel]
    : server.channels.filter((c) => c.kind === "text" && !isPendingId(c.id));
  const full = webhooks.length >= max;
  const edited = webhooks.find((webhook) => webhook.id === editing);
  return (
    <>
      <div className="settings-actions">
        <Button
          size="sm"
          onClick={() => setCreating(true)}
          disabled={full || channels.length === 0}
        >
          {t("webhooks.create")}
        </Button>
        <span className="settings-hint">
          {full
            ? errorMessage("webhooks_full")
            : t("webhooks.count", { count: webhooks.length, max })}
        </span>
        <span className="settings-hint">
          <a
            href={DOCS_URL}
            target="_blank"
            rel="noopener noreferrer"
            className="settings-link"
          >
            {t("webhooks.docs")}
          </a>
        </span>
      </div>
      {webhooks.length === 0 ? (
        <p className="settings-hint">
          {t(channel ? "webhooks.emptyChannel" : "webhooks.empty")}
        </p>
      ) : (
        <ul className="server-settings-list">
          {webhooks.map((webhook) => (
            <WebhookRow
              key={webhook.id}
              server={server}
              webhook={webhook}
              showChannel={!channel}
              onEdit={() => setEditing(webhook.id)}
              onMade={setMade}
            />
          ))}
        </ul>
      )}
      <Modal
        open={creating}
        onClose={() => setCreating(false)}
        title={t("webhooks.create")}
      >
        <CreateForm
          serverId={server.id}
          channels={channels}
          onClose={() => setCreating(false)}
          onCreated={(webhook) => {
            setCreating(false);
            setMade(webhook);
          }}
        />
      </Modal>
      <Modal
        open={edited !== undefined}
        onClose={() => setEditing(null)}
        title={t("webhooks.edit")}
      >
        {edited ? (
          <EditForm
            serverId={server.id}
            webhook={edited}
            onClose={() => setEditing(null)}
          />
        ) : null}
      </Modal>
      <SecretDialog
        value={made && webhookUrl(made)}
        title={made ? t("webhooks.secretTitle", { name: made.name }) : ""}
        lead={t("webhooks.secretLead")}
        field={t("webhooks.secretField")}
        copy={t("webhooks.secretCopy")}
        copyFailed={t("webhooks.secretCopyFailed")}
        onClose={() => setMade(null)}
      />
    </>
  );
}

/** "Integrationen" at the end of "Kanal bearbeiten". */
export function ChannelWebhooks({
  server,
  channel,
}: {
  server: ServerDetail;
  channel: Channel;
}) {
  const t = useT(serverSettings);
  return (
    <section
      className="channel-webhooks"
      aria-labelledby="channel-webhooks-title"
    >
      <h3 id="channel-webhooks-title" className="ui-label">
        {t("section.integrations")}
      </h3>
      <p className="ui-hint">{t("webhooks.channelHint")}</p>
      <WebhookList server={server} channel={channel} />
    </section>
  );
}

function WebhookRow({
  server,
  webhook,
  showChannel,
  onEdit,
  onMade,
}: {
  server: ServerDetail;
  webhook: Webhook;
  showChannel: boolean;
  onEdit: () => void;
  onMade: (made: NewWebhook) => void;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const { name, created_by: creator } = webhook;
  const token = useWebhookChange(server.id, () => newWebhookToken(webhook));
  const remove = useWebhookChange(server.id, () => deleteWebhook(webhook));
  const busy = token.isPending || remove.isPending;
  const date = formatDate(webhook.created_at, { dateStyle: "medium" });
  const channel = server.channels.find((c) => c.id === webhook.channel_id);

  const askToken = async () => {
    const confirmed = await confirmAction({
      title: t("webhooks.tokenTitle", { name }),
      message: t("webhooks.tokenMessage"),
      confirmLabel: t("webhooks.tokenConfirm"),
    });
    if (!confirmed) return;
    token.mutate(undefined, {
      onSuccess: onMade,
      onError: (error) => {
        if (mentionsRefused(error)) notify(t("webhooks.tokenRefused"));
        else notifyError(error, tc("notSaved"));
      },
    });
  };
  const askDelete = async () => {
    const confirmed = await confirmAction({
      title: t("webhooks.deleteTitle", { name }),
      message: t("webhooks.deleteMessage"),
      confirmLabel: tc("delete"),
    });
    if (confirmed)
      remove.mutate(undefined, {
        onError: (error) => notifyError(error, tc("notSaved")),
      });
  };

  return (
    <li className="server-settings-row">
      <Avatar id={webhook.id} name={name} url={webhook.avatar_url} />
      <div className="server-settings-row__main">
        <span className="server-settings-row__name">
          {name}
          <BotLabel of={{ webhook: true }} />
        </span>
        <span className="settings-hint">
          {[
            showChannel && channel ? `#${channel.name}` : null,
            t("webhooks.addressEnd", { end: webhook.token_end }),
            creator
              ? t("bots.createdBy", { name: creator.name, date })
              : t("bots.created", { date }),
          ]
            .filter(Boolean)
            .join(" · ")}
        </span>
      </div>
      <div className="server-settings-row__actions">
        <IconButton
          size="sm"
          label={t("webhooks.editLabel", { name })}
          icon={<PencilIcon size={16} />}
          disabled={busy}
          onClick={onEdit}
        />
        <IconButton
          size="sm"
          label={t("webhooks.tokenLabel", { name })}
          icon={<KeyIcon size={16} />}
          disabled={busy}
          onClick={() => void askToken()}
        />
        <IconButton
          size="sm"
          label={t("webhooks.deleteLabel", { name })}
          icon={<TrashIcon size={16} />}
          disabled={busy}
          onClick={() => void askDelete()}
        />
      </div>
    </li>
  );
}

function CreateForm({
  serverId,
  channels,
  onClose,
  onCreated,
}: {
  serverId: string;
  channels: Channel[];
  onClose: () => void;
  onCreated: (made: NewWebhook) => void;
}) {
  const t = useT(serverSettings);
  const [picked, setPicked] = useState(channels[0]?.id ?? "");
  const create = useWebhookChange(serverId, (name: string) =>
    createWebhook(picked, name),
  );
  return (
    <NameForm
      id="server-webhook-name"
      initial=""
      submit={t("webhooks.create")}
      pendingLabel={t("bots.creating")}
      pending={create.isPending}
      onClose={onClose}
      onSubmit={(name, onError) =>
        // Not with the callbacks of `mutate`, which end with this form: the
        // address shows only once, also when the dialog was closed meanwhile.
        void create.mutateAsync(name).then(onCreated, onError)
      }
    >
      {channels.length > 1 ? (
        <FormField
          id="server-webhook-channel"
          label={t("webhooks.channelLabel")}
        >
          <Select
            id="server-webhook-channel"
            value={picked}
            onChange={(event) => setPicked(event.target.value)}
          >
            {channels.map((channel) => (
              <option key={channel.id} value={channel.id}>
                #{channel.name}
              </option>
            ))}
          </Select>
        </FormField>
      ) : null}
    </NameForm>
  );
}

function EditForm({
  serverId,
  webhook,
  onClose,
}: {
  serverId: string;
  webhook: Webhook;
  onClose: () => void;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const rename = useWebhookChange(serverId, (name: string) =>
    updateWebhook(webhook, { name }),
  );
  const mentions = useWebhookChange(serverId, (allow_mentions: boolean) =>
    updateWebhook(webhook, { allow_mentions }),
  );
  const picture = useWebhookChange(serverId, (image: Blob | null) =>
    setWebhookPicture(webhook, image),
  );
  return (
    <div className="flex flex-col gap-5">
      <div className="settings-avatar-row">
        <Avatar
          id={webhook.id}
          name={webhook.name}
          url={webhook.avatar_url}
          size="lg"
        />
        <div className="settings-avatar-actions">
          <PictureActions
            picture={picture}
            shown={webhook.avatar_url !== null}
            target={AVATAR_TARGET}
            upload={t("bots.pictureUpload")}
            pickLabel={t("webhooks.picturePick")}
          />
        </div>
      </div>
      <Switch
        label={t("webhooks.mentions")}
        description={t("webhooks.mentionsHint")}
        checked={
          mentions.isPending ? mentions.variables : webhook.allow_mentions
        }
        disabled={mentions.isPending}
        onChange={(event) =>
          mentions.mutate(event.target.checked, {
            onError: (error) => {
              if (mentionsRefused(error)) notify(t("webhooks.mentionsRefused"));
              else notifyError(error, tc("notSaved"));
            },
          })
        }
      />
      <NameForm
        id="server-webhook-name"
        initial={webhook.name}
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
