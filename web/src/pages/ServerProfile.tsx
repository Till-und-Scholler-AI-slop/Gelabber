// Server settings › Auftritt: the server's card is the form, as others see
// it. Pictures and the colour apply at once; name, description and tag wait
// for the save bar.

import {
  useId,
  useRef,
  useState,
  type CSSProperties,
  type FormEvent,
} from "react";

import { ApiError } from "../api/client.ts";
import { BANNER_TARGET, SERVER_ICON_TARGET } from "../auth/avatarImage.ts";
import { fieldMessage } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { FormError } from "../components/FormError.tsx";
import { ImageIcon, PencilIcon, PlusIcon } from "../components/Icons.tsx";
import { tileInitials, tileTint } from "../components/initials.ts";
import { PlacedField } from "../components/PlacedField.tsx";
import { RowMenu } from "../components/RowMenu.tsx";
import { SaveBar } from "../components/SaveBar.tsx";
import {
  ServerBannerImage,
  ServerIconFace,
} from "../components/ServerIcon.tsx";
import { SettingRow } from "../components/SettingsRows.tsx";
import { StandardEmojiButton } from "../components/StandardEmojiButton.tsx";
import { Button } from "../components/ui/Button.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { Input } from "../components/ui/Input.tsx";
import { Popover } from "../components/ui/Popover.tsx";
import { Textarea } from "../components/ui/Textarea.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import { usePictureEdit } from "../components/usePictureEdit.tsx";
import {
  useDirectoryStatus,
  useListingSettings,
  useSaveListingSettings,
} from "../discover/queries.ts";
import {
  DESCRIPTION_MAX,
  validateDescription,
  validateTag,
} from "../discover/rules.ts";
import type { ListingSettings } from "../discover/types.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { discovery } from "../i18n/catalogs/discovery.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { useServerPicture, useUpdateServer } from "../servers/queries.ts";
import { PALETTE_COLORS, peopleCount } from "../servers/roles.ts";
import { validateName } from "../servers/rules.ts";
import type { PaletteColor, ServerDetail } from "../servers/types.ts";
import { ColorField } from "../theme/ColorField.tsx";
import { useShownTheme } from "../theme/theme.ts";
import { descriptionMessage } from "./descriptionMessage.ts";
import { useImageDrop } from "./imageDrop.ts";
import { useUnsavedForm } from "./unsavedForms.ts";
import "./serverCard.css";

export function ServerProfile({ server }: { server: ServerDetail }) {
  const { data: directory } = useDirectoryStatus();
  // Only the owner of a listed server gives it a tag (GEL-98).
  const mayList = server.role === "owner" && directory?.enabled === true;
  const { data: listing } = useListingSettings(server.id, mayList);
  return (
    <ProfileForm
      server={server}
      listing={mayList && listing?.listed ? listing : undefined}
    />
  );
}

type Form = { name: string; description: string; tag: string; emoji: string };

/** The description is one line: pasted line breaks become spaces. */
const oneLine = (value: string) => value.replace(/[\r\n]+/g, " ");

function ProfileForm({
  server,
  listing,
}: {
  server: ServerDetail;
  /** The entry in the directory, where the server has a tag. */
  listing: ListingSettings | undefined;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const td = useT(discovery);
  const ids = useId();
  const form = useRef<HTMLFormElement>(null);
  const saved: Form = {
    name: server.name,
    description: server.description,
    tag: listing?.tag ?? "",
    emoji: listing?.tag_emoji ?? "",
  };
  // What was typed; a field left alone follows the server's.
  const [draft, setDraft] = useState<Partial<Form>>({});
  const { name, description, tag, emoji } = { ...saved, ...draft };
  const { errors, clear, clearField, setFields, fromError } =
    useFormErrors(form);
  const update = useUpdateServer(server.id);
  const saveListing = useSaveListingSettings(server.id);
  const status = useInlineStatus();
  const changed = {
    ...(name.trim() !== saved.name ? { name } : {}),
    ...(description.trim() !== saved.description ? { description } : {}),
  };
  const tagChanged =
    listing !== undefined &&
    (tag.trim() !== saved.tag || emoji !== saved.emoji);
  const dirty = Object.keys(changed).length > 0 || tagChanged;
  const pending = update.isPending || saveListing.isPending;
  useUnsavedForm(dirty);
  const edit = (field: keyof Form, value: string) => {
    setDraft((current) => ({ ...current, [field]: value }));
    status.clear();
    clearField(field);
  };

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (pending || !dirty) return;
    const fields: Record<string, string> = {};
    const nameCode = validateName(name);
    if (nameCode) fields.name = fieldMessage("name", nameCode);
    // Only a listed server needs one.
    const code = validateDescription(description, listing !== undefined);
    if (code) fields.description = descriptionMessage(code);
    if (tagChanged && validateTag(tag, emoji))
      fields.tag = t("directory.tagInvalid");
    if (Object.keys(fields).length > 0) {
      setFields(fields);
      return;
    }
    status.clear();
    try {
      if (Object.keys(changed).length > 0) await update.mutateAsync(changed);
      if (listing && tagChanged)
        await saveListing.mutateAsync({
          listed: listing.listed,
          description: description.trim(),
          language: listing.language ?? "",
          topic: listing.topic ?? "",
          join_mode: listing.join_mode,
          tag: tag.trim(),
          tag_emoji: emoji,
        });
      // What was typed since stays, unsaved.
      setDraft((current) => (current === draft ? {} : current));
      status.show({ tone: "success", message: tc("saved") });
    } catch (error) {
      fromError(error);
      const code =
        error instanceof ApiError ? error.fields?.description : undefined;
      if (code) setFields({ description: descriptionMessage(code) });
    }
  };

  const length = Array.from(description.trim()).length;
  const tooLong = length > DESCRIPTION_MAX;
  const note =
    errors.fields.description ??
    (tooLong
      ? t("directory.descriptionCount", {
          // Strings: counts stay unformatted, as on the profile.
          length: String(length),
          max: String(DESCRIPTION_MAX),
        })
      : null);
  const descriptionId = `${ids}-description`;
  const tagId = `${ids}-tag`;
  const tagError = errors.fields.tag ?? errors.fields.tag_emoji;
  return (
    <form
      ref={form}
      onSubmit={(event) => void onSubmit(event)}
      noValidate
      className="server-form"
      aria-label={t("page.auftritt")}
    >
      <div className="server-card">
        <Banner server={server} />
        <div className="server-card__body">
          <Icon server={server} />
          <PlacedField
            id="server-name"
            setting="name"
            label={t("general.nameLabel")}
            className="server-card__name"
            maxLength={100}
            value={name}
            onChange={(value) => edit("name", value)}
            error={errors.fields.name}
          />
          <p className="server-card__count">
            {td("row.members", { count: peopleCount(server) })}
          </p>
          <div data-setting="description">
            <Textarea
              id={descriptionId}
              className="placed-field server-card__description"
              rows={1}
              aria-label={t("directory.description")}
              placeholder={t("description.add")}
              value={description}
              invalid={Boolean(errors.fields.description) || tooLong}
              aria-describedby={note ? `${descriptionId}-note` : undefined}
              onChange={(event) =>
                edit("description", oneLine(event.target.value))
              }
            />
            {note ? (
              <p id={`${descriptionId}-note`} className="ui-field-error">
                {note}
              </p>
            ) : null}
          </div>
        </div>
      </div>
      <ServerAccent server={server} />
      {listing ? (
        <SettingRow
          setting="tag"
          label={t("directory.tag")}
          hint={t("directory.tagHint")}
          htmlFor={tagId}
          status={tagError ? { tone: "error", message: tagError } : undefined}
        >
          <StandardEmojiButton
            title={t("directory.tagEmoji")}
            value={emoji}
            onChange={(value) => {
              edit("emoji", value);
              clearField("tag");
            }}
          />
          <Input
            id={tagId}
            className="server-tag-field"
            value={tag}
            autoComplete="off"
            invalid={Boolean(tagError)}
            aria-describedby={`${tagId}-hint ${tagId}-status`}
            onChange={(event) => edit("tag", event.target.value)}
          />
        </SettingRow>
      ) : null}
      <FormError message={errors.form} reference={errors.reference} />
      <SaveBar
        dirty={dirty}
        pending={pending}
        status={status.status}
        onDiscard={() => {
          setDraft({});
          clear();
        }}
      />
    </form>
  );
}

function Banner({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const button = useRef<HTMLButtonElement>(null);
  const [menu, setMenu] = useState(false);
  const picture = usePictureEdit({
    picture: useServerPicture(server.id, "banner"),
    target: BANNER_TARGET,
    pickLabel: t("banner.pickLabel"),
  });
  const drop = useImageDrop(picture.take, !picture.pending);
  return (
    <>
      <div
        className={`server-card__banner${drop.over ? " is-drop-target" : ""}`}
        style={{ "--server-tile": tileTint(server.id) } as CSSProperties}
        data-setting="banner"
        aria-busy={picture.pending || undefined}
        {...drop.handlers}
      >
        <ServerBannerImage
          url={server.banner_url}
          className="server-card__banner-image"
        />
        {server.banner_url ? (
          <IconButton
            ref={button}
            size="sm"
            className="picture-menu"
            label={t("banner.change")}
            icon={<PencilIcon size={16} />}
            disabled={picture.pending}
            aria-haspopup="menu"
            aria-expanded={menu}
            onClick={() => setMenu(true)}
          />
        ) : (
          <button
            type="button"
            className="picture-add"
            disabled={picture.pending}
            onClick={picture.open}
          >
            <span>
              <ImageIcon size={18} />
              {t("banner.add")}
            </span>
          </button>
        )}
        <RowMenu
          open={menu}
          onClose={() => setMenu(false)}
          anchor={button}
          label={t("banner.label")}
          entries={[
            {
              kind: "item",
              label: t("banner.change"),
              icon: "image",
              onSelect: picture.open,
            },
            {
              kind: "item",
              label: t("banner.remove"),
              icon: "trash",
              onSelect: picture.remove,
            },
          ]}
        />
        {picture.parts}
      </div>
      <PictureStatus status={picture.status} />
    </>
  );
}

/** Only a failure: the new picture itself says that it went through. */
function PictureStatus({
  status,
}: {
  status: ReturnType<typeof usePictureEdit>["status"];
}) {
  return (
    <InlineStatus
      className="server-card__status"
      status={status?.tone === "error" ? status : null}
    />
  );
}

function Icon({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const button = useRef<HTMLButtonElement>(null);
  const [menu, setMenu] = useState(false);
  const picture = usePictureEdit({
    picture: useServerPicture(server.id, "icon"),
    target: SERVER_ICON_TARGET,
    pickLabel: t("icon.pickLabel"),
  });
  const drop = useImageDrop(picture.take, !picture.pending);
  const has = Boolean(server.icon_url);
  return (
    <div data-setting="icon" {...drop.handlers}>
      <button
        ref={button}
        type="button"
        className={`picture-button server-card__icon${drop.over ? " is-drop-target" : ""}`}
        style={{ "--server-tile": tileTint(server.id) } as CSSProperties}
        aria-label={t(has ? "icon.change" : "icon.add")}
        aria-haspopup={has ? "menu" : undefined}
        aria-expanded={has ? menu : undefined}
        aria-busy={picture.pending || undefined}
        disabled={picture.pending}
        onClick={() => (has ? setMenu(true) : picture.open())}
      >
        <ServerIconFace
          url={server.icon_url}
          fallback={tileInitials(server.name)}
        />
        <span className="picture-mark" aria-hidden="true">
          <PencilIcon size={18} />
        </span>
      </button>
      <RowMenu
        open={menu}
        onClose={() => setMenu(false)}
        anchor={button}
        label={t("icon.change")}
        entries={[
          {
            kind: "item",
            label: t("icon.change"),
            icon: "image",
            onSelect: picture.open,
          },
          {
            kind: "item",
            label: t("icon.remove"),
            icon: "trash",
            onSelect: picture.remove,
          },
        ]}
      />
      {picture.parts}
      <PictureStatus status={picture.status} />
    </div>
  );
}

/** `--lr-role-*` (index.css) as values: the server keeps a hex colour. */
const PALETTE_HEX: Readonly<Record<PaletteColor, string>> = {
  amber: "#e0a04a",
  blue: "#6fb3d9",
  green: "#85d69b",
  pink: "#d98fb8",
  violet: "#b29ae6",
  coral: "#e08f6f",
  red: "#ef8a8a",
  yellow: "#d9c95a",
  lime: "#a8d65e",
  teal: "#5ccdb8",
  indigo: "#8f9cf2",
  fuchsia: "#d77fe0",
};

/** The accent colour members see in the server (GEL-232); applies at
 * once. */
function ServerAccent({ server }: { server: ServerDetail }) {
  const saved = server.accent;
  const t = useT(serverSettings);
  const id = useId();
  const own = useRef<HTMLButtonElement>(null);
  // The own colour being chosen; a new one starts at the viewer's accent.
  const [draft, setDraft] = useState<string | null>(null);
  const viewers = useShownTheme((s) => s.theme?.colors.accent);
  const update = useUpdateServer(server.id);
  const save = (accent: string) => {
    if (accent !== (saved ?? "")) update.mutate({ accent });
  };
  const custom =
    saved !== null &&
    !PALETTE_COLORS.some((color) => PALETTE_HEX[color] === saved);
  const swatch = (value: string, label: string) => (
    <input
      key={value || "none"}
      type="radio"
      name={`${id}-accent`}
      className={value ? "role-swatch" : "role-swatch role-swatch--none"}
      style={value ? { background: value } : undefined}
      aria-label={label}
      title={label}
      checked={(saved ?? "") === value}
      onChange={() => save(value)}
    />
  );
  return (
    <SettingRow
      setting="accent"
      label={<span id={`${id}-label`}>{t("accent.label")}</span>}
      wide
    >
      <div
        className="palette-swatches"
        role="radiogroup"
        aria-labelledby={`${id}-label`}
      >
        {swatch("", t("accent.none"))}
        {PALETTE_COLORS.map((color) =>
          swatch(PALETTE_HEX[color], t(`roles.colorName.${color}`)),
        )}
        <button
          ref={own}
          type="button"
          className={`role-swatch accent-own${custom ? " is-chosen" : ""}`}
          style={custom ? { background: saved } : undefined}
          aria-label={t("accent.own")}
          title={t("accent.own")}
          aria-haspopup="dialog"
          aria-expanded={draft !== null}
          onClick={() => setDraft(saved ?? viewers ?? "#000000")}
        >
          {custom ? null : <PlusIcon size={14} />}
        </button>
      </div>
      <Popover
        open={draft !== null}
        onClose={() => setDraft(null)}
        anchor={own}
        label={t("accent.label")}
      >
        {draft === null ? null : (
          <div className="accent-own__panel">
            <ColorField
              name={t("accent.label")}
              value={draft}
              onChange={(color) => setDraft(color.toLowerCase())}
            />
            <Button
              size="sm"
              variant="primary"
              onClick={() => {
                save(draft);
                setDraft(null);
              }}
            >
              {t("accent.apply")}
            </Button>
          </div>
        )}
      </Popover>
    </SettingRow>
  );
}
