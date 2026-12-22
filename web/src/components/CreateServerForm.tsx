// "Server erstellen": a name and, if the user likes, a picture (GEL-115).
// What was entered belongs to the dialog around the form (`useNewServer`),
// so "Zurück" to its choices and forward again keeps it.

import { useNavigate } from "@tanstack/react-router";
import {
  useId,
  useRef,
  useState,
  type ChangeEvent,
  type FormEvent,
} from "react";

import { isMalformedAnswer } from "../api/wire.ts";
import {
  AvatarImageError,
  SERVER_ICON_TARGET,
  avatarImageMessage,
  loadImage,
  renderCrop,
  type CropRect,
} from "../auth/avatarImage.ts";
import { fieldMessage } from "../auth/rules.ts";
import { currentUserId, useUserId } from "../auth/scope.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { promptInvite } from "../servers/invitePrompt.ts";
import { useLastChannel } from "../servers/lastChannel.ts";
import type { NewServer } from "../servers/newServer.ts";
import { useCreateServer } from "../servers/queries.ts";
import { validateName } from "../servers/rules.ts";
import { Field } from "./Field.tsx";
import { FormError } from "./FormError.tsx";
import { ImageCropDialog } from "./ImageCropDialog.tsx";
import { tileInitials } from "./initials.ts";
import { GhostButton } from "./Modal.tsx";
import { ServerIconFace } from "./ServerIcon.tsx";
import { SubmitButton } from "./SubmitButton.tsx";
import { notifyError } from "./toasts.ts";
import { Button } from "./ui/Button.tsx";

/**
 * Creates the server, opens its overview and offers an invite link right
 * away: a server is only useful once people are in it.
 */
export function CreateServerForm({
  draft,
  onClose,
  onBack,
}: {
  draft: NewServer;
  onClose: () => void;
  onBack?: () => void;
}) {
  const t = useT(servers);
  const tc = useT(common);
  const navigate = useNavigate();
  const userId = useUserId();
  const remember = useLastChannel((s) => s.remember);
  const { name, picture } = draft;
  const { errors, clearField, setFields, fromError } = useFormErrors();
  const mutation = useCreateServer();

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const code = validateName(name);
    if (code) {
      setFields({ name: fieldMessage("name", code) });
      return;
    }
    mutation.mutate(
      { name, picture: picture?.image ?? null },
      {
        onSuccess: (detail) => {
          if (!userId || currentUserId() !== userId) return;
          const first = detail.channels.find((c) => c.kind === "text");
          if (first) remember(userId, detail.id, first.id);
          onClose();
          void navigate({
            to: "/s/$serverId",
            params: { serverId: detail.id },
          });
          promptInvite({ userId, id: detail.id, name: detail.name });
        },
        // It may have been created: close, say so, and let the list show it.
        onError: (error) => {
          if (!isMalformedAnswer(error)) return fromError(error);
          onClose();
          notifyError(error);
        },
      },
    );
  };

  return (
    <form onSubmit={onSubmit} noValidate className="flex flex-col gap-5">
      <Field
        id="server-name"
        label={t("form.nameLabel")}
        type="text"
        autoFocus
        maxLength={100}
        value={name}
        onChange={(event) => {
          draft.setName(event.target.value);
          clearField("name");
        }}
        error={errors.fields.name}
        hint={t("create.hint")}
      />
      <PictureField draft={draft} disabled={mutation.isPending} />
      <FormError message={errors.form} reference={errors.reference} />
      <div className="flex justify-end gap-2">
        <GhostButton onClick={onBack ?? onClose}>
          {onBack ? tc("back") : tc("cancel")}
        </GhostButton>
        <SubmitButton
          pending={mutation.isPending}
          pendingLabel={t("form.creating")}
        >
          {t("form.create")}
        </SubmitButton>
      </div>
    </form>
  );
}

function PictureField({
  draft,
  disabled,
}: {
  draft: NewServer;
  disabled: boolean;
}) {
  const t = useT(servers);
  const ts = useT(serverSettings);
  const tc = useT(common);
  const labelId = useId();
  const picker = useRef<HTMLInputElement>(null);
  // A picked picture waits in the crop dialog until "Anwenden".
  const [picked, setPicked] = useState<ImageBitmap | null>(null);
  const [error, setError] = useState<string | null>(null);
  const failed = (reason: unknown) => {
    if (!(reason instanceof AvatarImageError)) throw reason;
    setError(avatarImageMessage(reason));
  };
  const onPick = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    setError(null);
    try {
      setPicked(await loadImage(file));
    } catch (reason) {
      failed(reason);
    }
  };
  const onApply = async (crop: CropRect) => {
    if (!picked) return;
    setPicked(null);
    try {
      draft.setPicture(await renderCrop(picked, crop, SERVER_ICON_TARGET));
    } catch (reason) {
      failed(reason);
    } finally {
      picked.close();
    }
  };
  return (
    <div className="ui-form-field" role="group" aria-labelledby={labelId}>
      <span id={labelId} className="ui-label">
        {t("create.picture")}
      </span>
      <div className="create-server-picture">
        <span className="server-tile" aria-hidden="true">
          <ServerIconFace
            url={draft.picture?.url}
            fallback={draft.name.trim() ? tileInitials(draft.name) : null}
          />
        </span>
        <Button
          size="sm"
          disabled={disabled}
          onClick={() => picker.current?.click()}
        >
          {t("create.pickPicture")}
        </Button>
        {draft.picture ? (
          <Button
            size="sm"
            variant="ghost"
            disabled={disabled}
            onClick={() => draft.setPicture(null)}
          >
            {tc("remove")}
          </Button>
        ) : null}
      </div>
      <input
        ref={picker}
        type="file"
        accept="image/png,image/jpeg,image/webp,image/gif"
        hidden
        aria-label={ts("icon.pickLabel")}
        onChange={(event) => void onPick(event)}
      />
      <FormError message={error} />
      <ImageCropDialog
        image={picked}
        target={SERVER_ICON_TARGET}
        onApply={(crop) => void onApply(crop)}
        onCancel={() => {
          picked?.close();
          setPicked(null);
        }}
      />
    </div>
  );
}
