// Dialogs for adding a server (create or join), creating/editing a
// category, and creating/editing a channel. Channel and category mutations
// are optimistic (see `servers/queries.ts`), so those dialogs close the
// moment the form is valid.

import { useNavigate } from "@tanstack/react-router";
import { useEffect, useId, useState, type FormEvent } from "react";

import { isMalformedAnswer } from "../api/wire.ts";
import { currentUserId, useUserId } from "../auth/scope.ts";
import { fieldMessage } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { inviteInputMessage, parseInvite } from "../servers/inviteCode.ts";
import { promptInvite } from "../servers/invitePrompt.ts";
import { useLastChannel } from "../servers/lastChannel.ts";
import {
  isPendingId,
  useCreateCategory,
  useCreateChannel,
  useCreateServer,
  useUpdateCategory,
  useUpdateChannel,
} from "../servers/queries.ts";
import {
  parseUserLimit,
  slugifyChannelName,
  validateChannelName,
  validateName,
} from "../servers/rules.ts";
import {
  categoryRequest,
  channelRequest,
  channelsToAlign,
} from "../servers/channelRequest.ts";
import {
  accessOf,
  sameAccess,
  sendAccessOf,
  type AccessSelection,
} from "../servers/roles.ts";
import type {
  Category,
  Channel,
  ChannelAudioQuality,
  ChannelKind,
  ServerDetail,
} from "../servers/types.ts";
import { serverSettingsSections } from "../pages/serverSettingsSections.ts";
import {
  ChannelAccessField,
  ChannelAccessMembers,
  ChannelSeenBy,
} from "./ChannelAccessField.tsx";
import { Field } from "./Field.tsx";
import { notifyError } from "./toasts.ts";
import { FormError } from "./FormError.tsx";
import { HashIcon, LinkIcon, PlusIcon, SpeakerIcon } from "./Icons.tsx";
import { GhostButton, Modal } from "./Modal.tsx";
import { requestClose } from "./modalClose.ts";
import { SubmitButton } from "./SubmitButton.tsx";
import { Button } from "./ui/Button.tsx";
import { Checkbox } from "./ui/Checkbox.tsx";
import { FormField } from "./ui/FormField.tsx";
import { RadioCard } from "./ui/RadioCard.tsx";
import { Select } from "./ui/Select.tsx";
import "./invite.css";

// ---------------------------------------------------------------------------

/** The rail's "+": make a server of your own, or join one by invite. */
export function AddServerDialog({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(servers);
  const [step, setStep] = useState<"choose" | "create" | "join">("choose");
  // After "Zurück", focus returns to the choice that was taken.
  const [from, setFrom] = useState<"create" | "join" | null>(null);
  const [dirty, setDirty] = useState(false);
  const close = () => {
    onClose();
    setStep("choose");
    setFrom(null);
  };
  const back = () => {
    setFrom(step === "choose" ? null : step);
    setStep("choose");
  };
  const title =
    step === "create"
      ? t("create.title")
      : step === "join"
        ? t("join.title")
        : t("add.title");
  return (
    <Modal open={open} onClose={close} title={title} dirty={dirty}>
      {!open ? null : step === "create" ? (
        <CreateServerForm onClose={close} onBack={back} onDirty={setDirty} />
      ) : step === "join" ? (
        <JoinServerForm
          autoFocus
          onJoin={close}
          onBack={back}
          onDirty={setDirty}
        />
      ) : (
        <div className="add-server-choices">
          <button
            type="button"
            className="add-server-choice"
            autoFocus={from === "create"}
            onClick={() => setStep("create")}
          >
            <PlusIcon size={20} />
            <span>
              <strong>{t("create.title")}</strong>
              <small>{t("create.hint")}</small>
            </span>
          </button>
          <button
            type="button"
            className="add-server-choice"
            autoFocus={from === "join"}
            onClick={() => setStep("join")}
          >
            <LinkIcon size={20} />
            <span>
              <strong>{t("join.title")}</strong>
              <small>{t("join.hint")}</small>
            </span>
          </button>
        </div>
      )}
    </Modal>
  );
}

export function CreateServerDialog({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(servers);
  const [dirty, setDirty] = useState(false);
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("create.title")}
      dirty={dirty}
    >
      {open ? <CreateServerForm onClose={onClose} onDirty={setDirty} /> : null}
    </Modal>
  );
}

/** Tells the dialog around a form whether closing it would lose typed
 *  text: the backdrop then leaves it open, and Esc asks first. */
function useReportDirty(
  onDirty: ((dirty: boolean) => void) | undefined,
  dirty: boolean,
) {
  useEffect(() => onDirty?.(dirty), [onDirty, dirty]);
  useEffect(() => () => onDirty?.(false), [onDirty]);
}

/**
 * Creates the server, opens its overview and offers an invite link right
 * away: a server is only useful once people are in it.
 */
function CreateServerForm({
  onClose,
  onBack,
  onDirty,
}: {
  onClose: () => void;
  onBack?: () => void;
  onDirty?: (dirty: boolean) => void;
}) {
  const t = useT(servers);
  const tc = useT(common);
  const navigate = useNavigate();
  const userId = useUserId();
  const remember = useLastChannel((s) => s.remember);
  const [name, setName] = useState("");
  useReportDirty(onDirty, name !== "");
  const { errors, clearField, setFields, fromError } = useFormErrors();
  const mutation = useCreateServer();

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const code = validateName(name);
    if (code) {
      setFields({ name: fieldMessage("name", code) });
      return;
    }
    mutation.mutate(name, {
      onSuccess: (detail) => {
        if (!userId || currentUserId() !== userId) return;
        const first = detail.channels.find((c) => c.kind === "text");
        if (first) remember(userId, detail.id, first.id);
        onClose();
        void navigate({ to: "/s/$serverId", params: { serverId: detail.id } });
        promptInvite({ userId, id: detail.id, name: detail.name });
      },
      // It may have been created: close, say so, and let the list show it.
      onError: (error) => {
        if (!isMalformedAnswer(error)) return fromError(error);
        onClose();
        notifyError(error);
      },
    });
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
          setName(event.target.value);
          clearField("name");
        }}
        error={errors.fields.name}
        hint={t("create.hint")}
      />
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

/**
 * "Einladungslink oder Code": takes whatever was pasted and opens the
 * invite page, which shows the server before anyone joins. The desktop app
 * and an installed PWA have no address bar, so this is their way in.
 */
export function JoinServerForm({
  autoFocus,
  onJoin,
  onBack,
  onDirty,
  inline = false,
}: {
  autoFocus?: boolean;
  onJoin?: () => void;
  onBack?: () => void;
  onDirty?: (dirty: boolean) => void;
  /** Field and button side by side, without a dialog's button row. */
  inline?: boolean;
}) {
  const t = useT(servers);
  const tc = useT(common);
  const navigate = useNavigate();
  const [value, setValue] = useState("");
  useReportDirty(onDirty, value !== "");
  const [error, setError] = useState<string | undefined>();

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const parsed = parseInvite(value, window.location.origin);
    if ("error" in parsed) {
      setError(inviteInputMessage(parsed.error));
      event.currentTarget.querySelector<HTMLInputElement>("input")?.focus();
      return;
    }
    onJoin?.();
    void navigate({ to: "/invite/$code", params: { code: parsed.code } });
  };

  const field = (
    <Field
      id={inline ? "join-invite-inline" : "join-invite"}
      label={t("join.inputLabel")}
      type="text"
      autoComplete="off"
      autoCapitalize="off"
      spellCheck={false}
      autoFocus={autoFocus}
      placeholder={t("join.inputPlaceholder")}
      value={value}
      onChange={(event) => {
        setValue(event.target.value);
        setError(undefined);
      }}
      error={error}
    />
  );

  if (inline) {
    return (
      <form onSubmit={onSubmit} noValidate className="join-server-inline">
        {field}
        <Button type="submit">{t("join.submit")}</Button>
      </form>
    );
  }
  return (
    <form onSubmit={onSubmit} noValidate className="flex flex-col gap-5">
      {field}
      <div className="flex justify-end gap-2">
        {onBack ? (
          <GhostButton onClick={onBack}>{tc("back")}</GhostButton>
        ) : null}
        <Button type="submit" variant="primary">
          {tc("next")}
        </Button>
      </div>
    </form>
  );
}

// ---------------------------------------------------------------------------

export type CategoryDialogState =
  { mode: "create" } | { mode: "edit"; category: Category };

export function CategoryDialog({
  server,
  state,
  onClose,
}: {
  server: ServerDetail;
  state: CategoryDialogState | null;
  onClose: () => void;
}) {
  const t = useT(servers);
  const title =
    state?.mode === "edit"
      ? t("category.editTitle")
      : t("category.createTitle");
  const [dirty, setDirty] = useState(false);
  return (
    <Modal open={state !== null} onClose={onClose} title={title} dirty={dirty}>
      {state ? (
        <CategoryForm
          server={server}
          state={state}
          onClose={onClose}
          onDirty={setDirty}
        />
      ) : null}
    </Modal>
  );
}

function CategoryForm({
  server,
  state,
  onClose,
  onDirty,
}: {
  server: ServerDetail;
  state: CategoryDialogState;
  onClose: () => void;
  onDirty: (dirty: boolean) => void;
}) {
  const t = useT(servers);
  const tc = useT(common);
  const editing = state.mode === "edit" ? state.category : null;
  const [initialName] = useState(editing?.name ?? "");
  const [name, setName] = useState(initialName);
  // The lists new channels start with (GEL-95), open unless limited.
  const [initialAccess] = useState(editing ? accessOf(editing) : null);
  const [access, setAccess] = useState(initialAccess);
  const [initialSend] = useState(editing ? sendAccessOf(editing) : null);
  const [send, setSend] = useState(initialSend);
  // "Auch auf … übertragen": the channels it would change, as chosen now.
  const [apply, setApply] = useState(false);
  const differing = editing
    ? channelsToAlign(
        server.channels.filter((ch) => !isPendingId(ch.id)),
        editing.id,
        { access, send, roles: server.roles },
      )
    : [];
  const applying = apply && differing.length > 0;
  useReportDirty(
    onDirty,
    name !== initialName ||
      !sameAccess(access, initialAccess) ||
      !sameAccess(send, initialSend) ||
      applying,
  );
  const { errors, clearField, setFields } = useFormErrors();
  const create = useCreateCategory(server.id);
  const update = useUpdateCategory(server.id);
  const listId = useId();

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const code = validateName(name);
    if (code) {
      setFields({ name: fieldMessage("name", code) });
      return;
    }
    const request = categoryRequest(editing, {
      name,
      initialAccess,
      access,
      initialSend,
      send,
      roles: server.roles,
      channelIds: applying ? differing.map((ch) => ch.id) : [],
    });
    // Optimistic: the row is already in the sidebar; errors roll it back.
    if (request?.mode === "edit") {
      update.mutate({
        id: request.id,
        patch: request.patch,
        channelIds: request.channelIds,
      });
    } else if (request) {
      create.mutate(request.input);
    }
    onClose();
  };

  return (
    <form onSubmit={onSubmit} noValidate className="flex flex-col gap-5">
      <Field
        id="category-name"
        label={t("form.nameLabel")}
        type="text"
        autoFocus
        maxLength={100}
        value={name}
        onChange={(event) => {
          setName(event.target.value);
          clearField("name");
        }}
        error={errors.fields.name}
      />
      <ChannelAccessField
        server={server}
        of="category"
        list="see"
        value={access}
        onChange={setAccess}
      />
      <ChannelAccessField
        server={server}
        of="category"
        list="write"
        value={send}
        onChange={setSend}
      />
      {differing.length > 0 ? (
        <div>
          <Checkbox
            label={t("category.applyToChannels", { count: differing.length })}
            checked={apply}
            onChange={(event) => setApply(event.target.checked)}
            aria-describedby={listId}
          />
          <ul id={listId} className="category-apply__channels">
            {differing.map((ch) => (
              <li key={ch.id}>
                {ch.kind === "voice" ? (
                  <SpeakerIcon size={12} />
                ) : (
                  <HashIcon size={12} />
                )}
                {ch.name}
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      <FormError message={errors.form} reference={errors.reference} />
      <div className="flex justify-end gap-2">
        <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
        <SubmitButton pending={false} pendingLabel="">
          {editing ? tc("save") : t("form.create")}
        </SubmitButton>
      </div>
    </form>
  );
}

// ---------------------------------------------------------------------------

/** A channel's two role lists as its dialog edits them. */
type Lists = { access: AccessSelection; send: AccessSelection };

export type ChannelDialogState =
  | { mode: "create"; categoryId: string | null; kind?: ChannelKind }
  | { mode: "edit"; channel: Channel };

export function ChannelDialog({
  server,
  state,
  onClose,
}: {
  server: ServerDetail;
  state: ChannelDialogState | null;
  onClose: () => void;
}) {
  const t = useT(servers);
  const title =
    state?.mode === "edit" ? t("channel.editTitle") : t("channel.createTitle");
  const [dirty, setDirty] = useState(false);
  return (
    <Modal open={state !== null} onClose={onClose} title={title} dirty={dirty}>
      {state ? (
        <ChannelForm
          server={server}
          state={state}
          onClose={onClose}
          onDirty={setDirty}
        />
      ) : null}
    </Modal>
  );
}

function ChannelForm({
  server,
  state,
  onClose,
  onDirty,
}: {
  server: ServerDetail;
  state: ChannelDialogState;
  onClose: () => void;
  onDirty: (dirty: boolean) => void;
}) {
  const t = useT(servers);
  const tc = useT(common);
  const navigate = useNavigate();
  const editing = state.mode === "edit" ? state.channel : null;
  const [initialName] = useState(editing?.name ?? "");
  const [name, setName] = useState(initialName);
  const [kind, setKind] = useState<ChannelKind>(
    state.mode === "edit" ? state.channel.kind : (state.kind ?? "text"),
  );
  const [categoryId, setCategoryId] = useState<string>(
    (state.mode === "edit" ? state.channel.category_id : state.categoryId) ??
      "",
  );
  const { errors, clearField, setFields } = useFormErrors();
  const create = useCreateChannel(server.id);
  const update = useUpdateChannel(server.id);

  // Only categories the API knows about can be a parent: a `tmp:` row from an
  // optimistic create has no real id yet, and a category deleted while this
  // dialog was open is gone. Anything else falls back to "Ohne Kategorie".
  const categories = server.categories.filter((c) => !isPendingId(c.id));
  const parent = categories.find((c) => c.id === categoryId);
  const parentId = parent?.id ?? "";

  // Who sees it ("Alle Mitglieder", `null`, unless limited) and who writes
  // or speaks (GEL-92). A new channel starts with its category's lists
  // (GEL-95) until either field is edited; an edit starts with the channel's.
  const [initial] = useState<Lists | null>(
    editing ? { access: accessOf(editing), send: sendAccessOf(editing) } : null,
  );
  const [own, setOwn] = useState(initial);
  const fromCategory: Lists = {
    access: parent ? accessOf(parent) : null,
    send: parent ? sendAccessOf(parent) : null,
  };
  const { access, send } = own ?? fromCategory;
  const baseline = initial ?? fromCategory;
  const setAccess = (next: AccessSelection) => setOwn({ access: next, send });
  const setSend = (next: AccessSelection) => setOwn({ access, send: next });
  // What a voice channel allows (GEL-158); a v0.24 server knows neither
  // setting (remove in v0.26).
  const [voice] = useState(() =>
    editing?.kind === "voice" && editing.audio_quality
      ? {
          limit: editing.user_limit ? String(editing.user_limit) : "",
          quality: editing.audio_quality,
        }
      : null,
  );
  const [limit, setLimit] = useState(voice?.limit ?? "");
  const [quality, setQuality] = useState<ChannelAudioQuality>(
    voice?.quality ?? "standard",
  );
  const dirty =
    name !== initialName ||
    !sameAccess(access, baseline.access) ||
    !sameAccess(send, baseline.send) ||
    (voice !== null && (limit !== voice.limit || quality !== voice.quality));
  useReportDirty(onDirty, dirty);
  // The roles are made in Server settings > Rollen (GEL-99): one click
  // there for whoever sees that section, asking first about unsaved input.
  const manageRoles = serverSettingsSections(server, undefined).includes(
    "rollen",
  )
    ? () =>
        void requestClose({ dirty, onClose }).then((closed) => {
          if (closed)
            void navigate({
              to: "/s/$serverId/settings",
              params: { serverId: server.id },
              hash: "server-settings-rollen",
            });
        })
    : undefined;

  const preview = kind === "text" ? slugifyChannelName(name) : name.trim();

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const code = validateChannelName(name, kind);
    const userLimit = parseUserLimit(limit);
    if (code || userLimit === undefined) {
      setFields({
        ...(code && { name: fieldMessage("name", code) }),
        ...(userLimit === undefined && {
          user_limit: t("channel.userLimitInvalid"),
        }),
      });
      return;
    }
    const request = channelRequest(editing, {
      name,
      kind,
      categoryId: parentId,
      initialAccess: baseline.access,
      access,
      initialSend: baseline.send,
      send,
      roles: server.roles,
      members: server.members,
      voice: voice && {
        ...(limit !== voice.limit && { user_limit: userLimit }),
        ...(quality !== voice.quality && { audio_quality: quality }),
      },
    });
    if (request.mode === "edit") {
      update.mutate({ id: request.id, patch: request.patch });
    } else {
      create.mutate(request.input);
    }
    onClose();
  };

  return (
    <form onSubmit={onSubmit} noValidate className="flex flex-col gap-5">
      {!editing ? (
        <fieldset className="flex flex-col gap-2">
          <legend className="ui-label mb-2">{t("channel.kindLegend")}</legend>
          <div className="grid grid-cols-2 gap-2">
            {(
              [
                ["text", t("channel.kindText"), t("channel.kindTextHint")],
                ["voice", t("channel.kindVoice"), t("channel.kindVoiceHint")],
              ] as const
            ).map(([value, label, hint]) => (
              <RadioCard
                key={value}
                name="kind"
                value={value}
                checked={kind === value}
                onChange={() => setKind(value)}
                label={
                  <span className="flex items-center gap-1.5">
                    {value === "text" ? (
                      <HashIcon size={14} />
                    ) : (
                      <SpeakerIcon size={14} />
                    )}
                    {label}
                  </span>
                }
                description={hint}
              />
            ))}
          </div>
        </fieldset>
      ) : null}
      <Field
        id="channel-name"
        label={t("form.nameLabel")}
        type="text"
        autoFocus
        maxLength={100}
        value={name}
        onChange={(event) => {
          setName(event.target.value);
          clearField("name");
        }}
        error={errors.fields.name}
        hint={
          kind === "text" && preview && preview !== name.trim()
            ? t("channel.savedAs", { name: preview })
            : undefined
        }
      />
      <FormField id="channel-category" label={t("channel.categoryLabel")}>
        <Select
          id="channel-category"
          value={parentId}
          onChange={(event) => setCategoryId(event.target.value)}
        >
          <option value="">{t("channel.noCategory")}</option>
          {categories.map((category) => (
            <option key={category.id} value={category.id}>
              {category.name}
            </option>
          ))}
        </Select>
      </FormField>
      {voice ? (
        <>
          <Field
            id="channel-user-limit"
            label={t("channel.userLimitLabel")}
            hint={t("channel.userLimitHint")}
            type="text"
            inputMode="numeric"
            placeholder={t("channel.userLimitNone")}
            value={limit}
            onChange={(event) => {
              setLimit(event.target.value);
              clearField("user_limit");
            }}
            error={errors.fields.user_limit}
          />
          <FormField
            id="channel-quality"
            label={t("channel.qualityLabel")}
            hint={t(`channel.qualityHint.${quality}`)}
          >
            <Select
              id="channel-quality"
              aria-describedby="channel-quality-hint"
              value={quality}
              onChange={(event) =>
                setQuality(event.target.value as ChannelAudioQuality)
              }
            >
              {(["standard", "high", "music"] as const).map((value) => (
                <option key={value} value={value}>
                  {t(`channel.quality.${value}`)}
                </option>
              ))}
            </Select>
          </FormField>
        </>
      ) : null}
      <ChannelAccessField
        server={server}
        list="see"
        value={access}
        onChange={setAccess}
        onManageRoles={manageRoles}
      />
      {access !== null ? (
        <ChannelAccessMembers
          server={server}
          value={access}
          onChange={setAccess}
        />
      ) : null}
      <ChannelSeenBy server={server} value={access} />
      <ChannelAccessField
        server={server}
        list={kind === "voice" ? "speak" : "write"}
        value={send}
        onChange={setSend}
        onManageRoles={manageRoles}
      />
      <FormError message={errors.form} reference={errors.reference} />
      <div className="flex justify-end gap-2">
        <GhostButton onClick={onClose}>{tc("cancel")}</GhostButton>
        <SubmitButton pending={false} pendingLabel="">
          {editing ? tc("save") : t("form.create")}
        </SubmitButton>
      </div>
    </form>
  );
}
