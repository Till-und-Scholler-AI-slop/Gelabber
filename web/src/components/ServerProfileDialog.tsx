// "Serverprofil bearbeiten" (GEL-91, GEL-94): what the user shows in one
// server in place of their account's values: a picture, a banner, a
// nickname, "Über mich" and pronouns. What is not set shows the account's,
// and "Kontowert verwenden" goes back to it. As in the account's profile
// (ProfileForm.tsx) a picture saves at once and the texts wait for
// "Speichern". Every member may set it; in a timeout the server refuses,
// and the form says so.

import {
  useId,
  useRef,
  useState,
  type ChangeEvent,
  type FormEvent,
  type ReactNode,
} from "react";

import { ApiError, type FieldCode } from "../api/client.ts";
import {
  AVATAR_TARGET,
  AvatarImageError,
  BANNER_TARGET,
  avatarImageMessage,
  loadImage,
  renderCrop,
  type CropRect,
} from "../auth/avatarImage.ts";
import {
  NAME_MAX,
  PRONOUNS_MAX,
  fieldMessage,
  validateBio,
  validateName,
  validatePronouns,
} from "../auth/rules.ts";
import { useSession } from "../auth/session.ts";
import type { User } from "../auth/types.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { useUserProfile } from "../profile/queries.ts";
import {
  setServerPicture,
  setServerProfileTexts,
  type ServerProfileTexts,
} from "../servers/api.ts";
import { useSaveServerProfile } from "../servers/queries.ts";
import type { ServerDetail, ServerProfile } from "../servers/types.ts";
import { Avatar } from "./Avatar.tsx";
import { BioField } from "./BioField.tsx";
import { Field } from "./Field.tsx";
import { FormError } from "./FormError.tsx";
import { ImageCropDialog } from "./ImageCropDialog.tsx";
import { LoadError } from "./LoadError.tsx";
import { Modal } from "./Modal.tsx";
import { SubmitButton } from "./SubmitButton.tsx";
import { Button } from "./ui/Button.tsx";
import { InlineStatus } from "./ui/InlineStatus.tsx";
import { SkeletonRows } from "./ui/Skeleton.tsx";
import "./serverProfileDialog.css";

const NICKNAME_ERROR = {
  too_long: "serverProfile.tooLong",
  invalid: "serverProfile.invalid",
  reserved: "serverProfile.reserved",
} as const satisfies Partial<Record<FieldCode, string>>;

const nicknameError = (code: FieldCode): keyof typeof NICKNAME_ERROR =>
  code in NICKNAME_ERROR ? (code as keyof typeof NICKNAME_ERROR) : "invalid";

type TextField = keyof ServerProfileTexts;
const TEXT_FIELDS = ["nickname", "bio", "pronouns"] as const;

/** Why the server would refuse a text; an empty one shows the account's. */
const VALIDATE: Record<TextField, (value: string) => FieldCode | null> = {
  nickname: (value) => (value.trim() === "" ? null : validateName(value)),
  bio: validateBio,
  pronouns: validatePronouns,
};

export function ServerProfileDialog({
  server,
  open,
  onClose,
}: {
  server: Pick<ServerDetail, "id">;
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(servers);
  return (
    <Modal open={open} onClose={onClose} title={t("serverProfile.title")}>
      {/* Each time it opens: the profile saved. */}
      {open ? (
        <ServerProfileLoader serverId={server.id} onDone={onClose} />
      ) : null}
    </Modal>
  );
}

function ServerProfileLoader({
  serverId,
  onDone,
}: {
  serverId: string;
  onDone: () => void;
}) {
  const t = useT(servers);
  const user = useSession((state) => state.user);
  const card = useUserProfile(user?.id ?? null, true, serverId);
  const profile = card.data?.server_profile;
  if (user && profile)
    return (
      <ServerProfileForm
        serverId={serverId}
        user={user}
        profile={profile}
        onDone={onDone}
      />
    );
  if (card.isPending) return <SkeletonRows count={4} />;
  return (
    <LoadError
      message={t("serverProfile.loadFailed")}
      pending={card.isFetching}
      onRetry={() => void card.refetch()}
    />
  );
}

function ServerProfileForm({
  serverId,
  user,
  profile,
  onDone,
}: {
  serverId: string;
  user: User;
  profile: ServerProfile;
  onDone: () => void;
}) {
  const t = useT(servers);
  const ts = useT(settings);
  const tc = useT(common);
  const formId = useId();
  const [edits, setEdits] = useState<ServerProfileTexts>({});
  const form = useRef<HTMLFormElement>(null);
  const { errors, clearField, setFields, fromError } = useFormErrors(form);
  const save = useSaveServerProfile(serverId);
  const value = (field: TextField) => edits[field] ?? profile[field] ?? "";
  const edit = (field: TextField, text: string) => {
    setEdits((current) => ({ ...current, [field]: text }));
    clearField(field);
  };
  const message = (field: TextField, code: FieldCode) =>
    field === "nickname"
      ? t(NICKNAME_ERROR[nicknameError(code)])
      : fieldMessage(field, code);
  const show = (codes: Partial<Record<TextField, FieldCode>>) => {
    const shown = Object.fromEntries(
      TEXT_FIELDS.flatMap((field) => {
        const code = codes[field];
        return code ? [[field, message(field, code)]] : [];
      }),
    );
    if (Object.keys(shown).length === 0) return false;
    setFields(shown);
    return true;
  };
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (save.isPending) return;
    const texts = Object.fromEntries(
      TEXT_FIELDS.filter(
        (field) => value(field).trim() !== (profile[field] ?? ""),
      ).map((field) => [field, value(field)]),
    );
    const codes: Partial<Record<TextField, FieldCode>> = {};
    for (const field of TEXT_FIELDS) {
      const code = VALIDATE[field](texts[field] ?? "");
      if (code) codes[field] = code;
    }
    if (show(codes)) return;
    if (Object.keys(texts).length === 0) {
      onDone();
      return;
    }
    save.mutate(() => setServerProfileTexts(serverId, texts), {
      onSuccess: onDone,
      onError: (failure) => {
        if (!(failure instanceof ApiError && show(failure.fields)))
          fromError(failure);
      },
    });
  };
  /** Back to the account's value, saved with the other texts. */
  const reset = (field: TextField) => (
    <AccountValue
      field={
        field === "nickname"
          ? t("serverProfile.label")
          : ts(field === "bio" ? "card.bio" : "card.pronouns")
      }
      used={value(field).trim() === ""}
      disabled={save.isPending}
      onUse={() => edit(field, "")}
    />
  );
  return (
    <div className="server-profile">
      <p className="ui-hint">{t("serverProfile.hint")}</p>
      <PictureField
        part="avatar"
        label={ts("profile.picture")}
        uploadLabel={ts("profile.upload")}
        pickLabel={ts("profile.pickLabel")}
        serverId={serverId}
        url={profile.avatar_url}
        save={save}
      >
        <Avatar
          id={user.id}
          name={user.name}
          url={profile.avatar_url ?? user.avatar_url}
          size="lg"
          decorative
        />
      </PictureField>
      <PictureField
        part="banner"
        label={ts("card.banner")}
        uploadLabel={ts("card.banner.upload")}
        pickLabel={ts("card.banner.pickLabel")}
        serverId={serverId}
        url={profile.banner_url}
        save={save}
      >
        {(profile.banner_url ?? user.banner_url) ? (
          <img
            className="server-profile__banner"
            src={profile.banner_url ?? user.banner_url ?? undefined}
            alt=""
          />
        ) : null}
      </PictureField>
      <form
        ref={form}
        onSubmit={onSubmit}
        noValidate
        className="server-profile__texts"
      >
        <div>
          <Field
            id={`${formId}-nickname`}
            label={t("serverProfile.label")}
            autoComplete="off"
            maxLength={NAME_MAX}
            placeholder={user.name}
            value={value("nickname")}
            error={errors.fields.nickname}
            onChange={(event) => edit("nickname", event.target.value)}
          />
          {reset("nickname")}
        </div>
        <div>
          <BioField
            id={`${formId}-bio`}
            placeholder={user.bio ?? undefined}
            value={value("bio")}
            error={errors.fields.bio}
            onChange={(text) => edit("bio", text)}
          />
          {reset("bio")}
        </div>
        <div>
          <Field
            id={`${formId}-pronouns`}
            label={ts("card.pronouns")}
            maxLength={PRONOUNS_MAX}
            placeholder={user.pronouns ?? ts("card.pronouns.placeholder")}
            value={value("pronouns")}
            error={errors.fields.pronouns}
            onChange={(event) => edit("pronouns", event.target.value)}
          />
          {reset("pronouns")}
        </div>
        <FormError message={errors.form} reference={errors.reference} />
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onDone}>
            {tc("cancel")}
          </Button>
          <SubmitButton
            pending={save.isPending}
            pendingLabel={t("serverProfile.saving")}
          >
            {tc("save")}
          </SubmitButton>
        </div>
      </form>
    </div>
  );
}

/** "Kontowert verwenden", off while the account's value shows already. */
function AccountValue({
  field,
  used,
  disabled,
  onUse,
}: {
  /** The field's name, for screen readers: every field has the button. */
  field: string;
  used: boolean;
  disabled: boolean;
  onUse: () => void;
}) {
  const t = useT(servers);
  return (
    <Button
      size="sm"
      variant="ghost"
      disabled={used || disabled}
      aria-label={t("serverProfile.useAccountFor", { field })}
      onClick={onUse}
    >
      {t("serverProfile.useAccount")}
    </Button>
  );
}

const TARGET = { avatar: AVATAR_TARGET, banner: BANNER_TARGET } as const;

/** One picture: what shows now, the upload with its crop dialog, and the
 * way back to the account's. A still: an animated file gives its first
 * frame. */
function PictureField({
  part,
  label,
  uploadLabel,
  pickLabel,
  serverId,
  url,
  save,
  children,
}: {
  part: keyof typeof TARGET;
  label: string;
  uploadLabel: string;
  pickLabel: string;
  serverId: string;
  /** The server's picture, `null` while the account's shows. */
  url: string | null;
  save: ReturnType<typeof useSaveServerProfile>;
  children: ReactNode;
}) {
  const t = useT(servers);
  const ts = useT(settings);
  const labelId = useId();
  const picker = useRef<HTMLInputElement>(null);
  const [image, setImage] = useState<ImageBitmap | null>(null);
  const [uploading, setUploading] = useState(false);
  const [saved, setSaved] = useState(false);
  const { errors, clear, setForm, fromError } = useFormErrors();
  const fail = (error: unknown) =>
    error instanceof AvatarImageError
      ? setForm(avatarImageMessage(error))
      : fromError(error);
  const write = (request: () => Promise<ServerProfile>, upload: boolean) => {
    clear();
    setSaved(false);
    setUploading(upload);
    save.mutate(request, {
      onSuccess: () => setSaved(true),
      onError: fail,
      onSettled: () => setUploading(false),
    });
  };
  const onPick = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    clear();
    setSaved(false);
    try {
      setImage(await loadImage(file));
    } catch (error) {
      fail(error);
    }
  };
  const onApply = (crop: CropRect) => {
    if (!image) return;
    setImage(null);
    write(async () => {
      try {
        return await setServerPicture(
          serverId,
          part,
          await renderCrop(image, crop, TARGET[part]),
        );
      } finally {
        image.close();
      }
    }, true);
  };
  return (
    <div className="ui-form-field" role="group" aria-labelledby={labelId}>
      <span id={labelId} className="ui-label">
        {label}
      </span>
      {part === "banner" ? children : null}
      <div className="server-profile__picture">
        {part === "avatar" ? children : null}
        <Button
          size="sm"
          disabled={save.isPending}
          pending={uploading}
          pendingLabel={ts("profile.uploading")}
          onClick={() => picker.current?.click()}
        >
          {uploadLabel}
        </Button>
        <AccountValue
          field={label}
          used={url === null}
          disabled={save.isPending}
          onUse={() =>
            write(() => setServerPicture(serverId, part, null), false)
          }
        />
        <InlineStatus
          status={
            saved
              ? { tone: "success", message: t("serverProfile.saved") }
              : null
          }
        />
      </div>
      <input
        ref={picker}
        type="file"
        accept="image/png,image/jpeg,image/webp,image/gif"
        hidden
        aria-label={pickLabel}
        onChange={(event) => void onPick(event)}
      />
      <FormError message={errors.form} reference={errors.reference} />
      <ImageCropDialog
        image={image}
        target={TARGET[part]}
        onApply={onApply}
        onCancel={() => {
          image?.close();
          setImage(null);
        }}
      />
    </div>
  );
}
