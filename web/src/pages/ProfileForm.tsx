import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useBlocker } from "@tanstack/react-router";
import {
  useId,
  useRef,
  useState,
  type ChangeEvent,
  type CSSProperties,
  type FormEvent,
} from "react";

import { serverNow } from "../api/client.ts";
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
import {
  AVATAR_DECORATIONS,
  BIO_MAX,
  PRONOUNS_MAX,
  avatarFieldAfterRemoval,
  fieldMessage,
  editedProfileFields,
  profilePatch,
  profileTextLength,
  safeColor,
  validateAvatarUrl,
  validateProfileFields,
  withoutProfileEdit,
  withProfileEdit,
  type ProfileEdits,
  type ProfileFields,
} from "../auth/rules.ts";
import { isUploadedAvatar } from "../auth/avatarUrl.ts";
import { scopeGeneration } from "../auth/scope.ts";
import {
  chooseRecentAvatar,
  claimProfileWrite,
  updateProfile,
  uploadAvatar,
  uploadBanner,
  useProfileWrites,
} from "../auth/session.ts";
import { useSession } from "../auth/store.ts";
import type { AvatarDecoration, ProfilePatch, User } from "../auth/types.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { normaliseUsername } from "../auth/username.ts";
import {
  AnimatedAvatarDialog,
  type AnimatedPick,
} from "../components/AnimatedAvatarDialog.tsx";
import { Avatar } from "../components/Avatar.tsx";
import { AvatarFrame } from "../components/AvatarFrame.tsx";
import { confirmAction } from "../components/confirm.ts";
import { Field } from "../components/Field.tsx";
import { FormError } from "../components/FormError.tsx";
import { ChevronIcon, CloseIcon, SmileIcon } from "../components/Icons.tsx";
import { ImageCropDialog } from "../components/ImageCropDialog.tsx";
import { Modal } from "../components/Modal.tsx";
import { ProfileCardView } from "../components/ProfileCard.tsx";
import { PaletteSwatches } from "../components/PaletteSwatches.tsx";
import { StatusEditor } from "../components/StatusEditor.tsx";
import { DECORATION_LABEL, isDecoration } from "../components/profileStyle.ts";
import { EmojiPickerLoader } from "../components/ReactionBar.tsx";
import {
  NO_SERVER_EMOJI,
  ServerEmojiContext,
} from "../components/serverEmojiContext.ts";
import { StyledName } from "../components/StyledName.tsx";
import { SubmitButton } from "../components/SubmitButton.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { Textarea } from "../components/ui/Textarea.tsx";
import { useDebouncedValue } from "../components/useDebouncedValue.ts";
import { UsernameField } from "../components/UsernameField.tsx";
import { translate, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { settings } from "../i18n/catalogs/settings.ts";
import { recordEmojiUse } from "../messages/emojiUsage.ts";
import { NAME_FONTS, nameStyle, PLAIN_NAME } from "../people/nameStyle.ts";
import { PALETTE_COLORS } from "../servers/roles.ts";
import { badgesOf } from "../profile/badges.ts";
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
import { useImageDrop } from "./imageDrop.ts";

/** "Farbe des Namens": none, then the palette (GEL-82). */
const NAME_COLORS = ["none", ...PALETTE_COLORS] as const;
/** The API's names for the status's parts, which share one editor. */
const STATUS_FIELDS = ["status_text", "status_emoji", "status_until"] as const;

/** What a color picker shows while no color is set. */
const PICKER_DEFAULT = "#7c6cf2";

/** A picked picture, cropped in the dialog; `image` is closed once sent. */
type Upload = { image: ImageBitmap; crop: CropRect; release: () => void };
/** An animated avatar goes up as it was picked (GEL-330). */
type AvatarUpload = Upload | { original: Blob; release: () => void };

/**
 * The profile editor: names, picture, banner, colors, avatar decoration,
 * pronouns, status text and "Über mich", next to a live preview of the card
 * others see. One rule for the images: uploading or removing the picture
 * (uploaded or a link) or the banner saves at once. Every text field,
 * the avatar link included, waits for the save bar. Pictures replaced
 * earlier (GEL-332) are listed under the picture: one click makes one
 * current again.
 */
export function ProfileForm({ user }: { user: User }) {
  const t = useT(settings);
  const tc = useT(common);
  const tChat = useT(chat);
  const tRoles = useT(serverSettings);
  const nameColorId = useId();
  const [edits, setEdits] = useState<ProfileEdits>({});
  const form = editedProfileFields(user, edits);
  const [saved, setSaved] = useState(false);
  const [avatarSaved, setAvatarSaved] = useState(false);
  const [bannerSaved, setBannerSaved] = useState(false);
  const [previewOpen, setPreviewOpen] = useState(false);
  const { errors, clear, clearField, setFields, fromError } = useFormErrors();
  // One profile write at a time, across remounts of this form: a late or
  // failed answer of one would otherwise put an older user back into the
  // session store.
  const busy = useProfileWrites((state) => state.pending > 0);
  const dirty = Object.keys(profilePatch(form, user)).length > 0;
  const bioCountId = useId();
  const recentId = useId();
  const pictureId = useId();
  const bannerId = useId();
  const queryClient = useQueryClient();
  const recentKey = recentAvatarsKey(user.id, scopeGeneration());
  const recent = useRecentAvatars(user.id);
  // Replacing the picture moves the old upload into the list.
  const refreshRecent = () =>
    void queryClient.invalidateQueries({ queryKey: recentKey });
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
    setSaved(false);
    clearField(field);
  };

  // Every write below holds the tab-wide profile write slot (claimed by the
  // handler, released when the write settles, even after an unmount).
  const mutation = useMutation({
    mutationFn: async ({
      patch,
      release,
    }: {
      patch: ProfilePatch;
      release: () => void;
    }) => {
      try {
        return await updateProfile(patch);
      } finally {
        release();
      }
    },
    onSuccess: (_updated, { patch }) => {
      setEdits({});
      setSaved(true);
      if (patch.avatar_url !== undefined) refreshRecent();
    },
    onError: fromError,
  });

  // The picture: uploads and removals apply at once, for an uploaded
  // picture and a link alike.
  const avatarPicker = useRef<HTMLInputElement>(null);
  // A picked picture waits in the crop dialog; only "Anwenden" uploads it.
  const [avatarImage, setAvatarImage] = useState<ImageBitmap | null>(null);
  // An animated one waits in its own dialog, uncropped.
  const [animated, setAnimated] = useState<AnimatedPick | null>(null);
  const avatarApplied = () => {
    setEdits((current) => withoutProfileEdit(current, "avatar_url"));
    clearField("avatar_url");
    setAvatarSaved(true);
    refreshRecent();
  };
  const avatarUpload = useMutation({
    mutationFn: async (upload: AvatarUpload) => {
      try {
        return await uploadAvatar(
          "original" in upload
            ? upload.original
            : await renderCrop(upload.image, upload.crop, AVATAR_TARGET),
        );
      } finally {
        if ("image" in upload) upload.image.close();
        upload.release();
      }
    },
    onSuccess: avatarApplied,
    onError: (error) => {
      if (error instanceof AvatarImageError) {
        setFields({ avatar_url: avatarImageMessage(error) });
      } else {
        fromError(error);
      }
    },
  });
  const avatarRemoval = useMutation({
    mutationFn: async ({
      release,
    }: {
      release: () => void;
      removed: string;
    }) => {
      try {
        return await updateProfile({ avatar_url: "" });
      } finally {
        release();
      }
    },
    onSuccess: (_updated, { removed }) => {
      setEdits((current) =>
        avatarFieldAfterRemoval(current.avatar_url ?? "", removed)
          ? current
          : withoutProfileEdit(current, "avatar_url"),
      );
      clearField("avatar_url");
      setAvatarSaved(true);
    },
    onError: fromError,
  });
  const recentChoice = useMutation({
    mutationFn: async ({
      file,
      release,
    }: {
      file: string;
      release: () => void;
    }) => {
      try {
        return await chooseRecentAvatar(file);
      } finally {
        release();
      }
    },
    onSuccess: avatarApplied,
    onError: (error) => {
      fromError(error);
      refreshRecent();
    },
  });
  const recentRemoval = useMutation({
    mutationFn: (file: string) => removeRecentAvatar(file),
    onSuccess: (_done, file) => {
      queryClient.setQueryData<RecentAvatar[]>(recentKey, (list) =>
        list?.filter((item) => item.file !== file),
      );
    },
    onError: (error) => {
      fromError(error);
      refreshRecent();
    },
  });
  const onChooseRecent = (file: string) => {
    const release = claimProfileWrite();
    if (!release) return;
    setAvatarSaved(false);
    recentChoice.mutate({ file, release });
  };
  // From the file chooser or dropped on the picture's block.
  const takeAvatarFile = async (file: File) => {
    setAvatarSaved(false);
    try {
      const picked = await pickAvatar(file);
      if (picked.kind === "still") setAvatarImage(picked.image);
      else
        setAnimated({
          file,
          fits: picked.fits,
          preview: URL.createObjectURL(file),
        });
    } catch (error) {
      if (!(error instanceof AvatarImageError)) throw error;
      setFields({ avatar_url: avatarImageMessage(error) });
    }
  };
  const closeAnimated = () => {
    if (animated) URL.revokeObjectURL(animated.preview);
    setAnimated(null);
  };
  const onUploadAnimated = () => {
    if (!animated) return;
    const release = claimProfileWrite();
    if (!release) return;
    closeAnimated();
    avatarUpload.mutate({ original: animated.file, release });
  };
  // Outside the limits: its first frame, cropped as any still picture.
  const onFirstFrame = async () => {
    if (!animated) return;
    closeAnimated();
    try {
      setAvatarImage(await loadImage(animated.file));
    } catch (error) {
      if (!(error instanceof AvatarImageError)) throw error;
      setFields({ avatar_url: avatarImageMessage(error) });
    }
  };
  const onPickAvatar = (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (file) void takeAvatarFile(file);
  };
  const onApplyAvatar = (crop: CropRect) => {
    if (!avatarImage) return;
    const release = claimProfileWrite();
    if (!release) return;
    setAvatarImage(null);
    avatarUpload.mutate({ image: avatarImage, crop, release });
  };
  const onCancelAvatar = () => {
    avatarImage?.close();
    setAvatarImage(null);
  };
  const onRemoveAvatar = () => {
    if (!user.avatar_url) return;
    const release = claimProfileWrite();
    if (!release) return;
    setAvatarSaved(false);
    clearField("avatar_url");
    avatarRemoval.mutate({ release, removed: user.avatar_url });
  };

  // The banner, by the same rule.
  const bannerPicker = useRef<HTMLInputElement>(null);
  const [bannerImage, setBannerImage] = useState<ImageBitmap | null>(null);
  const bannerUpload = useMutation({
    mutationFn: async ({ image, crop, release }: Upload) => {
      try {
        return await uploadBanner(await renderCrop(image, crop, BANNER_TARGET));
      } finally {
        image.close();
        release();
      }
    },
    onSuccess: () => {
      clearField("banner_url");
      setBannerSaved(true);
    },
    onError: (error) => {
      if (error instanceof AvatarImageError) {
        setFields({ banner_url: avatarImageMessage(error) });
      } else {
        fromError(error);
      }
    },
  });
  const bannerRemoval = useMutation({
    mutationFn: async (release: () => void) => {
      try {
        return await updateProfile({ banner_url: "" });
      } finally {
        release();
      }
    },
    onSuccess: () => {
      clearField("banner_url");
      setBannerSaved(true);
    },
    onError: fromError,
  });
  const takeBannerFile = async (file: File) => {
    setBannerSaved(false);
    try {
      setBannerImage(await loadImage(file));
    } catch (error) {
      if (!(error instanceof AvatarImageError)) throw error;
      setFields({ banner_url: avatarImageMessage(error) });
    }
  };
  const onPickBanner = (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (file) void takeBannerFile(file);
  };
  const onApplyBanner = (crop: CropRect) => {
    if (!bannerImage) return;
    const release = claimProfileWrite();
    if (!release) return;
    setBannerImage(null);
    bannerUpload.mutate({ image: bannerImage, crop, release });
  };
  const onCancelBanner = () => {
    bannerImage?.close();
    setBannerImage(null);
  };
  const onRemoveBanner = () => {
    const release = claimProfileWrite();
    if (!release) return;
    setBannerSaved(false);
    bannerRemoval.mutate(release);
  };

  // Not while a write runs, as the upload buttons, nor while a picture
  // waits in the crop dialog.
  const canDrop = !busy && avatarImage === null && bannerImage === null;
  const avatarDrop = useImageDrop((file) => void takeAvatarFile(file), canDrop);
  const bannerDrop = useImageDrop((file) => void takeBannerFile(file), canDrop);

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy) return;
    setSaved(false);
    // As of now: the saved status may have ended since the last render.
    const current = editedProfileFields(user, edits);
    const codes = validateProfileFields(current);
    const fields: Record<string, string> = {};
    for (const [field, code] of Object.entries(codes)) {
      if (code) fields[field] = fieldMessage(field, code);
    }
    if (Object.keys(fields).length > 0) {
      setFields(fields);
      return;
    }
    const release = claimProfileWrite();
    if (release)
      mutation.mutate({ patch: profilePatch(current, user), release });
  };

  // The preview trails typing so the browser does not fetch every
  // half-typed link; an invalid one shows the initials.
  const settledAvatarUrl = useDebouncedValue(form.avatar_url.trim(), 400);
  const previewAvatar =
    validateAvatarUrl(settledAvatarUrl) === null && settledAvatarUrl
      ? settledAvatarUrl
      : null;
  const previewName = form.name.trim() || user.name;
  // A value of a newer server shows as none, and stays until another is
  // picked.
  const shownDecoration = isDecoration(form.avatar_decoration)
    ? form.avatar_decoration
    : "";
  // Only an operator can have the one badge the session does not know.
  const operator = useSession((state) => state.operator);
  const shown = useUserProfile(user.id, operator).data;
  const badges = badgesOf(
    { created_at: user.created_at, operator: shown?.operator },
    serverNow(),
  );
  const uploaded = isUploadedAvatar(form.avatar_url);

  const bioLength = profileTextLength(form.bio);
  // No `maxLength` on the textarea: pasting a longer text and trimming it
  // must work, and the browser would count UTF-16 units before the API's
  // trim. Over the limit the field is marked invalid right away instead.
  const bioInvalid = Boolean(errors.fields.bio) || bioLength > BIO_MAX;
  const bioDescription = [errors.fields.bio ? "bio-error" : null, bioCountId]
    .filter(Boolean)
    .join(" ");
  const bioInput = useRef<HTMLTextAreaElement>(null);
  const [bioEmoji, setBioEmoji] = useState(false);
  // At the caret, as in the composer; with Shift the picker stays open.
  const insertBioEmoji = (emoji: string, keepOpen: boolean) => {
    if (!keepOpen) setBioEmoji(false);
    recordEmojiUse(emoji, "insert");
    const input = bioInput.current;
    const start = input?.selectionStart ?? form.bio.length;
    const end = input?.selectionEnd ?? form.bio.length;
    edit("bio", form.bio.slice(0, start) + emoji + form.bio.slice(end));
    requestAnimationFrame(() => {
      if (!keepOpen) input?.focus();
      input?.setSelectionRange(start + emoji.length, start + emoji.length);
    });
  };

  return (
    <div className="profile-card-editor">
      <div
        className={`profile-card-preview${previewOpen ? " is-open" : ""}`}
        role="group"
        aria-label={t("card.previewLabel")}
      >
        <ProfileCardView
          id={user.id}
          preview
          person={{
            ...form,
            status_text: form.status.text,
            status_emoji: form.status.emoji || null,
            avatar_decoration: form.avatar_decoration || null,
            profile_effect: form.profile_effect || null,
            card_frame: form.card_frame || null,
            name_font: form.name_font || null,
            name_color: form.name_color || null,
            name: previewName,
            username: normaliseUsername(form.username) || user.username,
            avatar_url: previewAvatar,
            banner_url: user.banner_url ?? null,
          }}
          badges={badges}
        />
        {/* Phones show a strip of the card while editing; this opens all of it. */}
        <button
          type="button"
          className="profile-card-preview__toggle"
          aria-expanded={previewOpen}
          onClick={() => setPreviewOpen((open) => !open)}
        >
          {t("card.wholeCard")}
          <ChevronIcon size={14} />
        </button>
      </div>

      <form
        onSubmit={onSubmit}
        noValidate
        className="settings-form"
        aria-label={t("profile.formLabel")}
      >
        <Field
          id="name"
          label={t("profile.name")}
          type="text"
          autoComplete="nickname"
          maxLength={64}
          value={form.name}
          onChange={(event) => edit("name", event.target.value)}
          error={errors.fields.name}
        />
        <UsernameField
          value={form.username}
          onChange={(value) => edit("username", value)}
          error={errors.fields.username}
          hint={t("profile.usernameHint")}
        />

        <div
          className={`ui-form-field settings-drop-zone${avatarDrop.over ? " is-drop-target" : ""}`}
          role="group"
          aria-labelledby={pictureId}
          {...avatarDrop.handlers}
        >
          <span id={pictureId} className="ui-label">
            {t("profile.picture")}
          </span>
          <div className="settings-avatar-row">
            <Avatar
              id={user.id}
              name={previewName}
              url={previewAvatar}
              size="lg"
            />
            <div className="settings-actions">
              <Button
                size="sm"
                onClick={() => avatarPicker.current?.click()}
                disabled={busy}
                pending={avatarUpload.isPending}
                pendingLabel={t("profile.uploading")}
              >
                {t("profile.upload")}
              </Button>
              {user.avatar_url ? (
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={onRemoveAvatar}
                  disabled={busy}
                  pending={avatarRemoval.isPending}
                  pendingLabel={t("profile.removing")}
                >
                  {tc("remove")}
                </Button>
              ) : null}
              <span className="settings-drop-hint">
                {t("profile.dropHint")}
              </span>
              <InlineStatus
                status={
                  avatarSaved
                    ? { tone: "success", message: t("profile.picture.saved") }
                    : null
                }
              />
            </div>
          </div>
          <input
            ref={avatarPicker}
            type="file"
            accept="image/png,image/jpeg,image/webp,image/gif"
            hidden
            aria-label={t("profile.pickLabel")}
            onChange={onPickAvatar}
          />
        </div>
        {recent.data && recent.data.length > 0 ? (
          <div
            className="ui-form-field"
            role="group"
            aria-labelledby={recentId}
          >
            <span id={recentId} className="ui-label">
              {t("profile.recent")}
            </span>
            <ul className="settings-recent-avatars">
              {recent.data.map((item) => (
                <li key={item.file} className="settings-recent-avatar">
                  <button
                    type="button"
                    className="settings-recent-avatar__use"
                    aria-label={t("profile.recent.use")}
                    disabled={busy || recentRemoval.isPending}
                    onClick={() => onChooseRecent(item.file)}
                  >
                    <Avatar
                      id={user.id}
                      name={previewName}
                      url={item.url}
                      size="lg"
                      decorative
                    />
                  </button>
                  <Button
                    size="sm"
                    variant="ghost"
                    aria-label={t("profile.recent.remove")}
                    disabled={busy || recentRemoval.isPending}
                    pending={
                      recentRemoval.isPending &&
                      recentRemoval.variables === item.file
                    }
                    pendingLabel={t("profile.removing")}
                    onClick={() => recentRemoval.mutate(item.file)}
                  >
                    {tc("remove")}
                  </Button>
                </li>
              ))}
            </ul>
            <p className="ui-hint">{t("profile.recent.private")}</p>
          </div>
        ) : null}
        <Field
          id="avatar_url"
          label={t("profile.avatarUrl")}
          type="url"
          inputMode="url"
          placeholder={
            uploaded ? t("profile.avatarUrl.uploaded") : "https://…" // i18n-ok
          }
          value={uploaded ? "" : form.avatar_url}
          onChange={(event) => edit("avatar_url", event.target.value)}
          error={errors.fields.avatar_url}
          hint={
            uploaded
              ? t("profile.avatarUrl.replacesUpload")
              : t("profile.avatarUrl.hint")
          }
        />

        <div
          className={`ui-form-field settings-drop-zone${bannerDrop.over ? " is-drop-target" : ""}`}
          role="group"
          aria-labelledby={bannerId}
          {...bannerDrop.handlers}
        >
          <span id={bannerId} className="ui-label">
            {t("card.banner")}
          </span>
          <div className="settings-actions">
            <Button
              size="sm"
              onClick={() => bannerPicker.current?.click()}
              disabled={busy}
              pending={bannerUpload.isPending}
              pendingLabel={t("profile.uploading")}
            >
              {t("card.banner.upload")}
            </Button>
            {user.banner_url ? (
              <Button
                size="sm"
                variant="ghost"
                onClick={onRemoveBanner}
                disabled={busy}
                pending={bannerRemoval.isPending}
                pendingLabel={t("profile.removing")}
              >
                {t("card.banner.remove")}
              </Button>
            ) : null}
            <span className="settings-drop-hint">{t("profile.dropHint")}</span>
            <InlineStatus
              status={
                bannerSaved
                  ? { tone: "success", message: t("card.banner.saved") }
                  : null
              }
            />
          </div>
          <input
            ref={bannerPicker}
            type="file"
            accept="image/png,image/jpeg,image/webp,image/gif"
            hidden
            aria-label={t("card.banner.pickLabel")}
            onChange={onPickBanner}
          />
          {errors.fields.banner_url ? (
            <p role="alert" className="ui-field-error">
              {errors.fields.banner_url}
            </p>
          ) : (
            <p className="ui-hint">{t("card.banner.hint")}</p>
          )}
        </div>

        <div className="settings-field-pair">
          <ColorField
            id="banner_color"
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
            error={errors.fields.banner_color}
          />
          <ColorField
            id="accent_color"
            label={t("card.accentColor")}
            resetLabel={t("card.accentColor.resetLabel")}
            value={form.accent_color}
            unsetSwatch="var(--lr-accent)"
            onChange={(value) => edit("accent_color", value)}
            error={errors.fields.accent_color}
          />
        </div>

        <fieldset className="settings-fieldset">
          <legend className="ui-label">{t("card.decoration")}</legend>
          <div className="deco-picker">
            {(["", ...AVATAR_DECORATIONS] as const).map((decoration) => (
              <label key={decoration || "none"} className="deco-option">
                <input
                  type="radio"
                  name="avatar_decoration"
                  value={decoration}
                  checked={shownDecoration === decoration}
                  onChange={() =>
                    edit(
                      "avatar_decoration",
                      decoration as AvatarDecoration | "",
                    )
                  }
                />
                <AvatarFrame
                  decoration={decoration || null}
                  accent={form.accent_color || null}
                >
                  <Avatar
                    id={user.id}
                    name={previewName}
                    url={previewAvatar}
                    size="md"
                    decorative
                  />
                </AvatarFrame>
                <span>
                  {decoration
                    ? DECORATION_LABEL[decoration]
                    : t("card.decoration.none")}
                </span>
              </label>
            ))}
          </div>
          {errors.fields.avatar_decoration ? (
            <p className="ui-field-error">{errors.fields.avatar_decoration}</p>
          ) : null}
        </fieldset>

        <CardChoice
          field="profile_effect"
          legend={t("card.effect")}
          options={PROFILE_EFFECTS}
          picked={profileEffect(form.profile_effect)}
          label={(effect) => t(`card.effect.${effect}`)}
          onPick={(effect) => edit("profile_effect", effect)}
          hint={t("card.effect.hint")}
          error={errors.fields.profile_effect}
        />
        <CardChoice
          field="card_frame"
          legend={t("card.frame")}
          options={CARD_FRAMES}
          picked={cardFrame(form.card_frame)}
          label={(frame) => t(`card.frame.${frame}`)}
          onPick={(frame) => edit("card_frame", frame)}
          error={errors.fields.card_frame}
        />
        <Switch
          label={t("card.tint")}
          description={
            safeColor(form.accent_color)
              ? t("card.tint.hint")
              : t("card.tint.noAccent")
          }
          checked={form.card_tinted}
          onChange={(event) => edit("card_tinted", event.target.checked)}
        />

        <fieldset className="settings-fieldset">
          <legend className="ui-label">{t("card.nameFont")}</legend>
          <div className="deco-picker">
            {(["", ...NAME_FONTS] as const).map((font) => (
              <label key={font || "standard"} className="deco-option">
                <input
                  type="radio"
                  name="name_font"
                  value={font}
                  checked={form.name_font === font}
                  onChange={() => edit("name_font", font)}
                />
                <StyledName style={{ ...PLAIN_NAME, font: font || null }}>
                  {t(`card.nameFont.${font || "standard"}`)}
                </StyledName>
              </label>
            ))}
          </div>
          {errors.fields.name_font ? (
            <p className="ui-field-error">{errors.fields.name_font}</p>
          ) : null}
        </fieldset>

        <div className="settings-fieldset">
          <h3 id={nameColorId} className="ui-label">
            {t("card.nameColor")}
          </h3>
          <PaletteSwatches
            name="name_color"
            labelledBy={nameColorId}
            colors={NAME_COLORS}
            checked={form.name_color || "none"}
            label={(color) =>
              color === "none"
                ? t("card.nameColor.none")
                : tRoles(`roles.colorName.${color}`)
            }
            onPick={(color) =>
              edit("name_color", color === "none" ? "" : color)
            }
          />
          <p className="profile-name-preview" aria-hidden="true">
            <StyledName
              style={nameStyle({
                name_font: form.name_font || null,
                name_color: form.name_color || null,
              })}
            >
              {previewName}
            </StyledName>
          </p>
          {errors.fields.name_color ? (
            <p className="ui-field-error">{errors.fields.name_color}</p>
          ) : (
            <p className="ui-hint">{t("card.nameColor.hint")}</p>
          )}
        </div>

        <Field
          id="pronouns"
          label={t("card.pronouns")}
          type="text"
          maxLength={PRONOUNS_MAX}
          placeholder={t("card.pronouns.placeholder")}
          value={form.pronouns}
          onChange={(event) => edit("pronouns", event.target.value)}
          error={errors.fields.pronouns}
        />
        <StatusEditor
          id="status_text"
          label={t("card.status")}
          hint={t("card.status.hint")}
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
        <div className="ui-form-field">
          <label htmlFor="bio" className="ui-label">
            {t("card.bio")}
          </label>
          <Textarea
            ref={bioInput}
            id="bio"
            rows={4}
            value={form.bio}
            onChange={(event) => edit("bio", event.target.value)}
            invalid={bioInvalid}
            aria-describedby={bioDescription}
            className="resize-y"
          />
          {errors.fields.bio ? (
            <p id="bio-error" className="ui-field-error">
              {errors.fields.bio}
            </p>
          ) : null}
          <div className="settings-bio-meta">
            <p
              id={bioCountId}
              className={bioLength > BIO_MAX ? "ui-field-error" : "ui-hint"}
            >
              {t("card.bio.count", {
                // Strings: counts stay unformatted, as before.
                length: String(bioLength),
                max: String(BIO_MAX),
              })}
            </p>
            <IconButton
              size="sm"
              label={tChat("composer.insertEmoji")}
              icon={<SmileIcon size={18} />}
              onClick={() => setBioEmoji(true)}
            />
          </div>
        </div>

        <FormError message={errors.form} reference={errors.reference} />
        {/* Sticks to the bottom while there is something to save. */}
        <div
          className={`settings-save-bar${dirty || mutation.isPending ? " is-dirty" : ""}`}
        >
          {dirty || mutation.isPending ? (
            <>
              <span className="settings-save-bar__text">
                {t("card.unsaved")}
              </span>
              <Button
                variant="ghost"
                disabled={mutation.isPending}
                onClick={() => {
                  setEdits({});
                  clear();
                }}
              >
                {t("card.discard")}
              </Button>
              <SubmitButton
                pending={mutation.isPending}
                pendingLabel={t("profile.saving")}
                disabled={busy && !mutation.isPending}
              >
                {tc("save")}
              </SubmitButton>
            </>
          ) : null}
          <InlineStatus
            status={
              saved && !dirty ? { tone: "success", message: tc("saved") } : null
            }
          />
        </div>
      </form>
      <AnimatedAvatarDialog
        pick={animated}
        id={user.id}
        name={previewName}
        onUpload={onUploadAnimated}
        onFirstFrame={() => void onFirstFrame()}
        onCancel={closeAnimated}
      />
      <ImageCropDialog
        image={avatarImage}
        target={AVATAR_TARGET}
        onApply={onApplyAvatar}
        onCancel={onCancelAvatar}
      />
      <ImageCropDialog
        image={bannerImage}
        target={BANNER_TARGET}
        onApply={onApplyBanner}
        onCancel={onCancelBanner}
      />
      {/* Outside the form: Enter in the picker's search would submit it.
          Only the standard emoji: the card is seen outside any server. */}
      <Modal
        open={bioEmoji}
        onClose={() => setBioEmoji(false)}
        title={tChat("composer.insertEmoji")}
        wide
      >
        {bioEmoji ? (
          <ServerEmojiContext.Provider value={NO_SERVER_EMOJI}>
            <EmojiPickerLoader onSelect={insertBioEmoji} />
          </ServerEmojiContext.Provider>
        ) : null}
      </Modal>
    </div>
  );
}

/** One of the card's fixed lists, "Keiner" first. */
function CardChoice<T extends string>({
  field,
  legend,
  options,
  picked,
  label,
  onPick,
  hint,
  error,
}: {
  field: string;
  legend: string;
  options: readonly T[];
  picked: T | null;
  label: (option: T | "none") => string;
  onPick: (option: T | "") => void;
  hint?: string;
  error: string | undefined;
}) {
  return (
    <fieldset className="settings-fieldset">
      <legend className="ui-label">{legend}</legend>
      <div className="deco-picker">
        {[null, ...options].map((option) => (
          <label key={option ?? "none"} className="deco-option">
            <input
              type="radio"
              name={field}
              value={option ?? ""}
              checked={picked === option}
              onChange={() => onPick(option ?? "")}
            />
            <span>{label(option ?? "none")}</span>
          </label>
        ))}
      </div>
      {error ? (
        <p className="ui-field-error">{error}</p>
      ) : hint ? (
        <p className="ui-hint">{hint}</p>
      ) : null}
    </fieldset>
  );
}

function ColorField({
  id,
  label,
  resetLabel,
  value,
  fallback,
  unsetSwatch,
  onChange,
  error,
}: {
  id: string;
  label: string;
  resetLabel: string;
  value: string;
  /** Where the picker starts while this color is unset. */
  fallback?: string | undefined;
  /** The CSS color the card shows while this color is unset. The swatch
   *  shows it too, not the picker's start value (#375). */
  unsetSwatch: string;
  onChange: (value: string) => void;
  error?: string | undefined;
}) {
  const t = useT(settings);
  return (
    <div className="ui-form-field">
      <label htmlFor={id} className="ui-label">
        {label}
      </label>
      <div className="settings-color-field">
        <input
          id={id}
          type="color"
          value={value || fallback || PICKER_DEFAULT}
          onChange={(event) => onChange(event.target.value)}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? `${id}-error` : `${id}-value`}
          className={`ui-color settings-color-swatch${value ? "" : " is-unset"}`}
          style={
            value
              ? undefined
              : ({ "--settings-swatch": unsetSwatch } as CSSProperties)
          }
        />
        <span id={`${id}-value`} className="settings-hint">
          {value ? value.toLowerCase() : t("card.color.unset")}
        </span>
        {value ? (
          <IconButton
            size="sm"
            label={resetLabel}
            icon={<CloseIcon size={16} />}
            onClick={() => onChange("")}
          />
        ) : null}
      </div>
      {error ? (
        <p id={`${id}-error`} className="ui-field-error">
          {error}
        </p>
      ) : null}
    </div>
  );
}
