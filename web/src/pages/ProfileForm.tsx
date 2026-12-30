// Settings › Profil (GEL-919): the card is the form. Banner, picture, name,
// pronouns, status and "Über mich" are edited where they show; below it the
// username, and how the card looks behind a fold. Everything waits for the
// one save bar, pictures included.

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useBlocker } from "@tanstack/react-router";
import {
  useEffect,
  useId,
  useRef,
  useState,
  type ChangeEvent,
  type CSSProperties,
  type FormEvent,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";

import { serverNow } from "../api/client.ts";
import { useSession } from "../auth/store.ts";
import { badgesOf } from "../profile/badges.ts";

import {
  AVATAR_TARGET,
  AvatarImageError,
  BANNER_TARGET,
  avatarImageMessage,
  loadImage,
  pickAvatar,
  renderCrop,
  type CropRect,
} from "../auth/avatarImage.ts";
import { isUploadedAvatar } from "../auth/avatarUrl.ts";
import {
  AVATAR_DECORATIONS,
  PRONOUNS_MAX,
  editedProfileFields,
  fieldMessage,
  profilePatch,
  safeColor,
  validateAvatarUrl,
  validateProfileFields,
  withProfileEdit,
  withoutProfileEdit,
  type ProfileEdits,
  type ProfileFields,
} from "../auth/rules.ts";
import { scopeGeneration } from "../auth/scope.ts";
import {
  chooseRecentAvatar,
  claimProfileWrite,
  updateProfile,
  uploadAvatar,
  uploadBanner,
  useProfileWrites,
} from "../auth/session.ts";
import type { User } from "../auth/types.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import {
  AnimatedAvatarDialog,
  type AnimatedPick,
} from "../components/AnimatedAvatarDialog.tsx";
import { Avatar } from "../components/Avatar.tsx";
import { AvatarFrame } from "../components/AvatarFrame.tsx";
import { BioField } from "../components/BioField.tsx";
import { confirmAction } from "../components/confirm.ts";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import {
  CloseIcon,
  ImageIcon,
  PencilIcon,
  TrashIcon,
} from "../components/Icons.tsx";
import { ImageCropDialog } from "../components/ImageCropDialog.tsx";
import { Modal } from "../components/Modal.tsx";
import { PaletteSwatches } from "../components/PaletteSwatches.tsx";
import { ProfileCardView } from "../components/ProfileCard.tsx";
import { DECORATION_LABEL, isDecoration } from "../components/profileStyle.ts";
import { RowMenu } from "../components/RowMenu.tsx";
import type { MenuEntry } from "../components/rowMenuEntries.ts";
import { SaveBar } from "../components/SaveBar.tsx";
import {
  SelectRow,
  SettingRow,
  SettingsFold,
  SwitchRow,
} from "../components/SettingsRows.tsx";
import { StatusEditor } from "../components/StatusEditor.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { Input } from "../components/ui/Input.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { useChooseServerTag } from "../discover/serverTag.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { auth } from "../i18n/catalogs/auth.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { NAME_FONTS } from "../people/nameStyle.ts";
import {
  CARD_FRAMES,
  cardFrame,
  PROFILE_EFFECTS,
  profileEffect,
} from "../profile/cardStyle.ts";
import {
  recentAvatarsKey,
  removeRecentAvatar,
  useRecentAvatars,
  useUserProfile,
  type RecentAvatar,
} from "../profile/queries.ts";
import { PALETTE_COLORS } from "../servers/roles.ts";
import { useImageDrop } from "./imageDrop.ts";
import { ServerTagSetting } from "./ServerTagSetting.tsx";

/** "Farbe des Namens": none, then the palette (GEL-82). */
const NAME_COLORS = ["none", ...PALETTE_COLORS] as const;
/** The API's names for the status's parts, which share one editor. */
const STATUS_FIELDS = ["status_text", "status_emoji", "status_until"] as const;

/** What a color picker shows while no color is set. */
const PICKER_DEFAULT = "#7c6cf2";

/** A picture that waits for "Speichern": a file, cropped or animated, or one
 * of the earlier ones (GEL-332). */
type Picture =
  | { kind: "file"; blob: Blob; url: string }
  | { kind: "recent"; file: string; url: string };

/** One waiting picture; its object URL goes with it. */
function useWaitingPicture() {
  const [picture, setPicture] = useState<Picture | null>(null);
  useEffect(() => {
    if (picture?.kind !== "file") return;
    return () => URL.revokeObjectURL(picture.url);
  }, [picture]);
  return [picture, setPicture] as const;
}

const fileOf = (blob: Blob): Picture => ({
  kind: "file",
  blob,
  url: URL.createObjectURL(blob),
});

export function ProfileForm({ user }: { user: User }) {
  const t = useT(settings);
  const ta = useT(auth);
  const [edits, setEdits] = useState<ProfileEdits>({});
  const [avatar, setAvatar] = useWaitingPicture();
  const [banner, setBanner] = useWaitingPicture();
  const [bannerGone, setBannerGone] = useState(false);
  // undefined keeps the one that is saved.
  const [tag, setTag] = useState<string | null | undefined>(undefined);
  const form = editedProfileFields(user, edits);
  const saved = useInlineStatus();
  const { errors, clear, clearField, setFields, fromError } = useFormErrors();
  // One profile write at a time, across remounts of this form: a late or
  // failed answer of one would otherwise put an older user back into the
  // session store.
  const busy = useProfileWrites((state) => state.pending > 0);
  const chooseTag = useChooseServerTag();
  const patch = profilePatch(form, user);
  const dirty =
    Object.keys(patch).length > 0 ||
    avatar !== null ||
    banner !== null ||
    bannerGone ||
    tag !== undefined;
  const queryClient = useQueryClient();
  // Every settings area is its own page: leaving this one with unsaved
  // changes asks first, like the theme editor.
  useBlocker({
    shouldBlockFn: async () =>
      dirty &&
      !(await confirmAction({
        title: translate(settings, "card.discardTitle"),
        message: translate(settings, "card.discardMessage"),
        confirmLabel: translate(settings, "card.discard"),
      })),
    enableBeforeUnload: dirty,
  });

  const edit = <K extends keyof ProfileFields>(
    field: K,
    value: ProfileFields[K],
  ) => {
    setEdits((current) => withProfileEdit(current, field, value, user));
    saved.show(null);
    clearField(field);
  };

  // One after the other; what is through leaves the draft, so that another
  // try after a failure sends only the rest. Holds the tab-wide profile
  // write slot, released even after an unmount.
  const save = useMutation({
    mutationFn: async (release: () => void) => {
      let field = "avatar_url";
      try {
        if (avatar) {
          if (avatar.kind === "file") await uploadAvatar(avatar.blob);
          else await chooseRecentAvatar(avatar.file);
          setAvatar(null);
        }
        field = "banner_url";
        if (banner?.kind === "file") {
          await uploadBanner(banner.blob);
          setBanner(null);
        }
        // As of now: the saved status may have ended since the last render.
        const changed = {
          ...profilePatch(editedProfileFields(user, edits), user),
          ...(bannerGone ? { banner_url: "" } : {}),
        };
        if (Object.keys(changed).length > 0) await updateProfile(changed);
        setEdits({});
        setBannerGone(false);
        if (tag !== undefined) await chooseTag.mutateAsync(tag);
        setTag(undefined);
      } catch (error) {
        if (error instanceof AvatarImageError)
          setFields({ [field]: avatarImageMessage(error) });
        else fromError(error);
        throw error;
      } finally {
        release();
      }
    },
    onSuccess: () =>
      saved.show({ tone: "success", message: translate(common, "saved") }),
    // Replacing the picture moves the old upload into the list.
    onSettled: () =>
      void queryClient.invalidateQueries({
        queryKey: recentAvatarsKey(user.id, scopeGeneration()),
      }),
  });

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy || !dirty) return;
    clear();
    saved.show(null);
    const codes = validateProfileFields(editedProfileFields(user, edits));
    const fields: Record<string, string> = {};
    for (const [field, code] of Object.entries(codes)) {
      if (code) fields[field] = fieldMessage(field, code);
    }
    if (Object.keys(fields).length > 0) {
      setFields(fields);
      return;
    }
    const release = claimProfileWrite();
    if (release) save.mutate(release);
  };

  // A link that is not one shows the initials.
  const link = form.avatar_url.trim();
  const shownAvatar =
    avatar?.url ?? (link && validateAvatarUrl(link) === null ? link : null);
  const shownBanner =
    banner?.url ?? (bannerGone ? null : (user.banner_url ?? null));
  const shownName = form.name.trim() || user.name;
  // Only an operator can have the one badge the session does not know.
  const operator = useSession((state) => state.operator);
  const shown = useUserProfile(user.id, operator).data;
  const badges = badgesOf(
    { created_at: user.created_at, operator: shown?.operator },
    serverNow(),
  );

  return (
    <form
      onSubmit={onSubmit}
      noValidate
      className="profile-editor"
      aria-label={t("profile.formLabel")}
    >
      <ProfileCardView
        id={user.id}
        preview
        badges={badges}
        person={{
          ...form,
          status_text: form.status.text,
          status_emoji: form.status.emoji || null,
          avatar_decoration: form.avatar_decoration || null,
          profile_effect: form.profile_effect || null,
          card_frame: form.card_frame || null,
          name_font: form.name_font || null,
          name_color: form.name_color || null,
          name: shownName,
          avatar_url: shownAvatar,
          banner_url: shownBanner,
        }}
        editor={{
          banner: (
            <BannerPicker
              has={shownBanner !== null}
              disabled={busy}
              onPick={(blob) => {
                setBanner(fileOf(blob));
                setBannerGone(false);
                saved.show(null);
                clearField("banner_url");
              }}
              onFailed={(message) => setFields({ banner_url: message })}
              onRemove={() => {
                setBanner(null);
                setBannerGone(Boolean(user.banner_url));
                clearField("banner_url");
              }}
            />
          ),
          avatar: (shown) => (
            <AvatarPicker
              user={user}
              name={shownName}
              link={isUploadedAvatar(form.avatar_url) ? "" : form.avatar_url}
              has={shownAvatar !== null}
              disabled={busy}
              onPick={(picture) => {
                setAvatar(picture);
                saved.show(null);
                setEdits((edits) => withoutProfileEdit(edits, "avatar_url"));
                clearField("avatar_url");
              }}
              onLink={(url) => {
                setAvatar(null);
                edit("avatar_url", url);
              }}
              onFailed={(message) => setFields({ avatar_url: message })}
            >
              {shown}
            </AvatarPicker>
          ),
          name: (
            <Placed
              id="name"
              setting="name"
              label={t("profile.name")}
              className="profile-editor__name"
              autoComplete="nickname"
              maxLength={64}
              value={form.name}
              onChange={(name) => edit("name", name)}
              error={errors.fields.name}
            />
          ),
          pronouns: (
            <Placed
              id="pronouns"
              setting="pronouns"
              label={t("card.pronouns")}
              placeholder={t("card.pronouns.add")}
              maxLength={PRONOUNS_MAX}
              value={form.pronouns}
              onChange={(pronouns) => edit("pronouns", pronouns)}
              error={errors.fields.pronouns}
            />
          ),
          status: (
            <div data-setting="status">
              <StatusEditor
                id="status_text"
                label={t("card.status")}
                hideLabel
                placeholder={t("card.status.add")}
                value={form.status}
                onChange={(status) => {
                  edit("status", status);
                  for (const field of STATUS_FIELDS) clearField(field);
                }}
                savedUntil={user.status_until}
                errors={{
                  status_text: errors.fields.status_text,
                  status_emoji: errors.fields.status_emoji,
                  status_until: errors.fields.status_until,
                }}
              />
            </div>
          ),
          about: (
            <div data-setting="bio">
              <BioField
                id="bio"
                placed
                placeholder={t("card.bio.add")}
                value={form.bio}
                onChange={(value) => edit("bio", value)}
                error={errors.fields.bio}
              />
            </div>
          ),
        }}
      />
      {[errors.fields.avatar_url, errors.fields.banner_url].map((message) =>
        message ? (
          <p key={message} role="alert" className="ui-field-error">
            {message}
          </p>
        ) : null,
      )}
      <SettingRow
        setting="username"
        label={ta("fieldLabel.username")}
        hint={t("profile.usernameHint")}
        htmlFor="username"
        status={
          errors.fields.username
            ? { tone: "error", message: errors.fields.username }
            : undefined
        }
      >
        <Input
          id="username"
          // Not "username": a password manager signs in with the address.
          autoComplete="off"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          value={form.username}
          invalid={Boolean(errors.fields.username)}
          aria-describedby="username-hint username-status"
          onChange={(event) => edit("username", event.target.value)}
        />
      </SettingRow>
      <SettingsFold setting="look" title={t("card.look")}>
        <CardLook
          user={user}
          name={shownName}
          picture={shownAvatar}
          form={form}
          edit={edit}
        />
        <ServerTagSetting
          picked={tag}
          onPick={(next) => {
            setTag(next);
            saved.show(null);
          }}
        />
      </SettingsFold>
      <FormError message={errors.form} reference={errors.reference} />
      <SaveBar
        dirty={dirty}
        pending={save.isPending}
        disabled={busy}
        status={saved.status}
        onDiscard={() => {
          setEdits({});
          setAvatar(null);
          setBanner(null);
          setBannerGone(false);
          setTag(undefined);
          clear();
        }}
      />
    </form>
  );
}

/** A field in its place on the card: text until it is pointed at. */
function Placed({
  id,
  setting,
  label,
  className,
  value,
  onChange,
  error,
  ...input
}: {
  id: string;
  setting: string;
  label: string;
  className?: string;
  value: string;
  onChange: (value: string) => void;
  error: string | undefined;
  placeholder?: string;
  maxLength: number;
  autoComplete?: string;
}) {
  return (
    <div data-setting={setting}>
      <Input
        bare
        id={id}
        type="text"
        aria-label={label}
        className={["profile-editor__field", className]
          .filter(Boolean)
          .join(" ")}
        value={value}
        invalid={Boolean(error)}
        aria-describedby={error ? `${id}-error` : undefined}
        onChange={(event) => onChange(event.target.value)}
        {...input}
      />
      {error ? (
        <p id={`${id}-error`} className="ui-field-error">
          {error}
        </p>
      ) : null}
    </div>
  );
}

const IMAGE_TYPES = "image/png,image/jpeg,image/webp,image/gif";

/** The hidden file chooser, and the way to open it. */
function useFileChooser(label: string, onFile: (file: File) => void) {
  const input = useRef<HTMLInputElement>(null);
  return {
    open: () => input.current?.click(),
    chooser: (
      <input
        ref={input}
        type="file"
        accept={IMAGE_TYPES}
        hidden
        aria-label={label}
        onChange={(event: ChangeEvent<HTMLInputElement>) => {
          const file = event.target.files?.[0];
          event.target.value = "";
          if (file) onFile(file);
        }}
      />
    ),
  };
}

/** The banner: "Banner hinzufügen" over all of it, or its menu in the
 * corner; a dropped file goes the way of a picked one (GEL-326). */
function BannerPicker({
  has,
  disabled,
  onPick,
  onFailed,
  onRemove,
}: {
  has: boolean;
  disabled: boolean;
  onPick: (blob: Blob) => void;
  onFailed: (message: string) => void;
  onRemove: () => void;
}) {
  const t = useT(settings);
  const [image, setImage] = useState<ImageBitmap | null>(null);
  const [menu, setMenu] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const failed = (error: unknown) => {
    if (!(error instanceof AvatarImageError)) throw error;
    onFailed(avatarImageMessage(error));
  };
  const take = (file: File) => void loadImage(file).then(setImage, failed);
  const { open, chooser } = useFileChooser(t("card.banner.pickLabel"), take);
  const drop = useImageDrop(take, !disabled && image === null);
  const close = () => {
    image?.close();
    setImage(null);
  };
  return (
    <div
      className={`profile-editor__banner${drop.over ? " is-drop-target" : ""}`}
      data-setting="banner"
      {...drop.handlers}
    >
      {has ? (
        <IconButton
          ref={button}
          size="sm"
          className="profile-editor__banner-menu"
          label={t("card.banner.menu")}
          icon={<PencilIcon size={16} />}
          disabled={disabled}
          aria-haspopup="menu"
          aria-expanded={menu}
          onClick={() => setMenu(true)}
        />
      ) : (
        <button
          type="button"
          className="profile-editor__banner-add"
          disabled={disabled}
          onClick={open}
        >
          <span>
            <ImageIcon size={18} />
            {t("card.banner.add")}
          </span>
        </button>
      )}
      <RowMenu
        open={menu}
        onClose={() => setMenu(false)}
        anchor={button}
        label={t("card.banner")}
        entries={[
          {
            kind: "item",
            label: t("card.banner.other"),
            icon: "image",
            onSelect: open,
          },
          {
            kind: "item",
            label: t("card.banner.remove"),
            icon: "trash",
            onSelect: onRemove,
          },
        ]}
      />
      {chooser}
      <ImageCropDialog
        image={image}
        target={BANNER_TARGET}
        onApply={(crop: CropRect) => {
          if (!image) return;
          setImage(null);
          void renderCrop(image, crop, BANNER_TARGET)
            .then(onPick, failed)
            .finally(() => image.close());
        }}
        onCancel={close}
      />
    </div>
  );
}

/** The picture and its menu: a file, an earlier picture, a web address or
 * none. */
function AvatarPicker({
  user,
  name,
  link,
  has,
  disabled,
  onPick,
  onLink,
  onFailed,
  children,
}: {
  user: User;
  name: string;
  /** The web address in use, if it is one. */
  link: string;
  has: boolean;
  disabled: boolean;
  onPick: (picture: Picture) => void;
  /** An address, or "" for no picture. */
  onLink: (url: string) => void;
  onFailed: (message: string) => void;
  children: ReactNode;
}) {
  const t = useT(settings);
  const tc = useT(common);
  const button = useRef<HTMLButtonElement>(null);
  const [menu, setMenu] = useState(false);
  const [dialog, setDialog] = useState<"recent" | "link" | null>(null);
  // A picked picture waits in the crop dialog, an animated one in its own.
  const [image, setImage] = useState<ImageBitmap | null>(null);
  const [animated, setAnimated] = useState<AnimatedPick | null>(null);
  const recent = useRecentAvatars(user.id).data ?? [];
  const failed = (error: unknown) => {
    if (!(error instanceof AvatarImageError)) throw error;
    onFailed(avatarImageMessage(error));
  };
  const take = (file: File) =>
    void pickAvatar(file).then((picked) => {
      if (picked.kind === "still") setImage(picked.image);
      else
        setAnimated({
          file,
          fits: picked.fits,
          preview: URL.createObjectURL(file),
        });
    }, failed);
  const { open, chooser } = useFileChooser(t("profile.pickLabel"), take);
  const drop = useImageDrop(take, !disabled && image === null);
  const closeAnimated = () => {
    if (animated) URL.revokeObjectURL(animated.preview);
    setAnimated(null);
  };
  const entries: MenuEntry[] = [
    {
      kind: "item",
      label: t("profile.upload"),
      icon: "image",
      onSelect: open,
    },
    ...(recent.length > 0
      ? [
          {
            kind: "item",
            label: t("profile.recent"),
            icon: "clock",
            onSelect: () => setDialog("recent"),
          } as const,
        ]
      : []),
    {
      kind: "item",
      label: t("profile.address"),
      icon: "link",
      onSelect: () => setDialog("link"),
    },
    ...(has
      ? [
          { kind: "separator" } as const,
          {
            kind: "item",
            label: tc("remove"),
            icon: "trash",
            onSelect: () => onLink(""),
          } as const,
        ]
      : []),
  ];
  return (
    <div data-setting="picture" {...drop.handlers}>
      <button
        ref={button}
        type="button"
        className={`profile-editor__avatar${drop.over ? " is-drop-target" : ""}`}
        aria-label={t("profile.picture")}
        aria-haspopup="menu"
        aria-expanded={menu}
        disabled={disabled}
        onClick={() => setMenu(true)}
      >
        {children}
        <span className="profile-editor__avatar-mark" aria-hidden="true">
          <PencilIcon size={18} />
        </span>
      </button>
      <RowMenu
        open={menu}
        onClose={() => setMenu(false)}
        anchor={button}
        label={t("profile.picture")}
        entries={entries}
      />
      {chooser}
      <RecentAvatarsDialog
        user={user}
        name={name}
        open={dialog === "recent"}
        recent={recent}
        onClose={() => setDialog(null)}
        onUse={(item) => {
          setDialog(null);
          onPick({ kind: "recent", ...item });
        }}
      />
      {/* Outside the form around: a form in a form submits both. */}
      {dialog === "link"
        ? createPortal(
            <LinkDialog
              link={link}
              onClose={() => setDialog(null)}
              onUse={(url) => {
                setDialog(null);
                onLink(url);
              }}
            />,
            document.body,
          )
        : null}
      <AnimatedAvatarDialog
        pick={animated}
        id={user.id}
        name={name}
        onUpload={() => {
          // As it was picked (GEL-330).
          if (animated) onPick(fileOf(animated.file));
          closeAnimated();
        }}
        onFirstFrame={() => {
          // Outside the limits: cropped as any still picture.
          if (animated) void loadImage(animated.file).then(setImage, failed);
          closeAnimated();
        }}
        onCancel={closeAnimated}
      />
      <ImageCropDialog
        image={image}
        target={AVATAR_TARGET}
        onApply={(crop: CropRect) => {
          if (!image) return;
          setImage(null);
          void renderCrop(image, crop, AVATAR_TARGET)
            .then((blob) => onPick(fileOf(blob)), failed)
            .finally(() => image.close());
        }}
        onCancel={() => {
          image?.close();
          setImage(null);
        }}
      />
    </div>
  );
}

/** The uploads of before (GEL-332), newest first. Taking one out of the list
 * applies at once. */
function RecentAvatarsDialog({
  user,
  name,
  open,
  recent,
  onClose,
  onUse,
}: {
  user: User;
  name: string;
  open: boolean;
  recent: readonly RecentAvatar[];
  onClose: () => void;
  onUse: (item: RecentAvatar) => void;
}) {
  const t = useT(settings);
  const tc = useT(common);
  const queryClient = useQueryClient();
  const recentKey = recentAvatarsKey(user.id, scopeGeneration());
  const removal = useMutation({
    mutationFn: (file: string) => removeRecentAvatar(file),
    onSuccess: (_done, file) => {
      queryClient.setQueryData<RecentAvatar[]>(recentKey, (list) =>
        list?.filter((item) => item.file !== file),
      );
      if (recent.length === 1) onClose();
    },
    onError: () => void queryClient.invalidateQueries({ queryKey: recentKey }),
  });
  return (
    <Modal open={open} onClose={onClose} title={t("profile.recent")}>
      <p className="setting-hint">{t("profile.recent.private")}</p>
      <ul className="recent-avatars">
        {recent.map((item) => (
          <li key={item.file}>
            <button
              type="button"
              aria-label={t("profile.recent.use")}
              disabled={removal.isPending}
              onClick={() => onUse(item)}
            >
              <Avatar
                id={user.id}
                name={name}
                url={item.url}
                size="lg"
                decorative
              />
            </button>
            <IconButton
              size="xs"
              label={t("profile.recent.remove")}
              icon={<TrashIcon size={14} />}
              disabled={removal.isPending}
              onClick={() => removal.mutate(item.file)}
            />
          </li>
        ))}
      </ul>
      {removal.isError ? (
        <p role="alert" className="ui-field-error">
          {tc("notSaved")}
        </p>
      ) : null}
    </Modal>
  );
}

function LinkDialog({
  link,
  onClose,
  onUse,
}: {
  link: string;
  onClose: () => void;
  onUse: (url: string) => void;
}) {
  const t = useT(settings);
  const tc = useT(common);
  const formId = useId();
  const [value, setValue] = useState(link);
  const [error, setError] = useState<string>();
  return (
    <Modal
      open
      onClose={onClose}
      title={t("profile.address")}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {tc("cancel")}
          </Button>
          <Button type="submit" form={formId} variant="primary">
            {t("profile.address.use")}
          </Button>
        </>
      }
    >
      <form
        id={formId}
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          // React passes it on to the profile's form.
          event.stopPropagation();
          const url = value.trim();
          const code = url ? validateAvatarUrl(url) : "required";
          if (code) setError(fieldMessage("avatar_url", code));
          else onUse(url);
        }}
      >
        <Field
          id="avatar_url"
          label={t("profile.address.label")}
          type="url"
          inputMode="url"
          placeholder="https://…" // i18n-ok
          value={value}
          onChange={(event) => {
            setValue(event.target.value);
            setError(undefined);
          }}
          error={error}
          hint={t("profile.address.hint")}
        />
      </form>
    </Modal>
  );
}

/** "Aussehen der Karte": frames, effect, colours and how the name is
 * drawn. */
function CardLook({
  user,
  name,
  picture,
  form,
  edit,
}: {
  user: User;
  name: string;
  picture: string | null;
  form: ProfileFields;
  edit: <K extends keyof ProfileFields>(
    field: K,
    value: ProfileFields[K],
  ) => void;
}) {
  const t = useT(settings);
  const tRoles = useT(serverSettings);
  const colors = useId();
  // A value of a newer server shows as none, and stays until another is
  // picked.
  const decoration = isDecoration(form.avatar_decoration)
    ? form.avatar_decoration
    : "";
  return (
    <>
      <SettingRow setting="decoration" label={t("card.decoration")} wide>
        <div className="deco-picker">
          {(["", ...AVATAR_DECORATIONS] as const).map((option) => (
            <label key={option || "none"} className="deco-option">
              <input
                type="radio"
                name="avatar_decoration"
                value={option}
                checked={decoration === option}
                onChange={() => edit("avatar_decoration", option)}
              />
              <AvatarFrame
                decoration={option || null}
                accent={form.accent_color || null}
              >
                <Avatar
                  id={user.id}
                  name={name}
                  url={picture}
                  size="md"
                  decorative
                />
              </AvatarFrame>
              <span>
                {option ? DECORATION_LABEL[option] : t("card.decoration.none")}
              </span>
            </label>
          ))}
        </div>
      </SettingRow>
      <SelectRow
        setting="frame"
        label={t("card.frame")}
        options={(["", ...CARD_FRAMES] as const).map((value) => ({
          value,
          label: t(`card.frame.${value || "none"}`),
        }))}
        value={cardFrame(form.card_frame) ?? ""}
        onChange={(value) => edit("card_frame", value)}
      />
      <SelectRow
        setting="effect"
        label={t("card.effect")}
        hint={t("card.effect.hint")}
        options={(["", ...PROFILE_EFFECTS] as const).map((value) => ({
          value,
          label: t(`card.effect.${value || "none"}`),
        }))}
        value={profileEffect(form.profile_effect) ?? ""}
        onChange={(value) => edit("profile_effect", value)}
      />
      <ColorRow
        id="banner_color"
        setting="banner-color"
        label={t("card.bannerColor")}
        resetLabel={t("card.bannerColor.resetLabel")}
        value={form.banner_color}
        fallback={form.accent_color}
        // As ProfileCard draws a banner without its own color.
        unsetSwatch={
          form.accent_color ||
          "color-mix(in srgb, var(--lr-accent) 65%, var(--lr-panel))"
        }
        onChange={(value) => edit("banner_color", value)}
      />
      <ColorRow
        id="accent_color"
        setting="accent"
        label={t("card.accentColor")}
        resetLabel={t("card.accentColor.resetLabel")}
        value={form.accent_color}
        unsetSwatch="var(--lr-accent)"
        onChange={(value) => edit("accent_color", value)}
      />
      <SwitchRow
        setting="tint"
        label={t("card.tint")}
        hint={safeColor(form.accent_color) ? null : t("card.tint.noAccent")}
        checked={form.card_tinted}
        disabled={!safeColor(form.accent_color) && !form.card_tinted}
        onChange={(value) => edit("card_tinted", value)}
      />
      <SelectRow
        setting="font"
        label={t("card.nameFont")}
        options={(["", ...NAME_FONTS] as const).map((value) => ({
          value,
          label: t(`card.nameFont.${value || "standard"}`),
        }))}
        value={form.name_font}
        onChange={(value) => edit("name_font", value)}
      />
      <SettingRow
        setting="name-color"
        label={<span id={colors}>{t("card.nameColor")}</span>}
        hint={t("card.nameColor.hint")}
        wide
      >
        <PaletteSwatches
          name="name_color"
          labelledBy={colors}
          colors={NAME_COLORS}
          checked={form.name_color || "none"}
          label={(color) =>
            color === "none"
              ? t("card.nameColor.none")
              : tRoles(`roles.colorName.${color}`)
          }
          onPick={(color) => edit("name_color", color === "none" ? "" : color)}
        />
      </SettingRow>
    </>
  );
}

function ColorRow({
  id,
  setting,
  label,
  resetLabel,
  value,
  fallback,
  unsetSwatch,
  onChange,
}: {
  id: string;
  setting: string;
  label: string;
  resetLabel: string;
  value: string;
  /** Where the picker starts while this color is unset. */
  fallback?: string | undefined;
  /** The CSS color the card shows while this color is unset. The swatch
   *  shows it too, not the picker's start value (#375). */
  unsetSwatch: string;
  onChange: (value: string) => void;
}) {
  const t = useT(settings);
  return (
    <SettingRow setting={setting} label={label} htmlFor={id}>
      {value ? (
        <IconButton
          size="sm"
          label={resetLabel}
          icon={<CloseIcon size={16} />}
          onClick={() => onChange("")}
        />
      ) : null}
      <span id={`${id}-value`} className="setting-hint">
        {value ? value.toLowerCase() : t("card.color.unset")}
      </span>
      <input
        id={id}
        type="color"
        value={value || fallback || PICKER_DEFAULT}
        onChange={(event) => onChange(event.target.value)}
        aria-describedby={`${id}-value`}
        className={`ui-color settings-color-swatch${value ? "" : " is-unset"}`}
        style={
          value
            ? undefined
            : ({ "--settings-swatch": unsetSwatch } as CSSProperties)
        }
      />
    </SettingRow>
  );
}
