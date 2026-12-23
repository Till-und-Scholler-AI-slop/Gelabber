// Dialogs for adding a server (create or join), creating/editing a
// category, and creating/editing a channel. Channel and category mutations
// are optimistic (see `servers/queries.ts`), so those dialogs close the
// moment the form is valid.

import { Link, useNavigate } from "@tanstack/react-router";
import {
  useEffect,
  useId,
  useMemo,
  useState,
  type FormEvent,
  type ReactNode,
} from "react";

import { fieldMessage } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { useDirectoryStatus, useOwnJoinRequests } from "../discover/queries.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import {
  inviteInputMessage,
  openForeignInvite,
  parseInvite,
  type InviteInputError,
} from "../servers/inviteCode.ts";
import { copyName, nameInUse, showInList } from "../servers/newChannel.ts";
import { useNewServer } from "../servers/newServer.ts";
import {
  isPendingId,
  useCreateCategory,
  useCreateChannel,
  useStarterLayouts,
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
import { knowsWarnings } from "../servers/contentWarning.ts";
import { knowsTopics, TOPIC_MAX } from "../servers/topic.ts";
import type {
  Category,
  Channel,
  ChannelAudioQuality,
  ChannelKind,
  ContentWarning,
  ServerDetail,
} from "../servers/types.ts";
import { ownOrigin } from "../messages/appLinks.ts";
import { channelOptions } from "../messages/channelLinks.ts";
import { mentionMembers, mentionRoles } from "../messages/mentions.ts";
import { OWN_REQUESTS_PATH } from "../messages/notify.ts";
import { serverSettingsSections } from "../pages/serverSettingsSections.ts";
import {
  ChannelAccessField,
  ChannelAccessMembers,
  ChannelSeenBy,
} from "./ChannelAccessField.tsx";
import { CreateServerForm } from "./CreateServerForm.tsx";
import { Field } from "./Field.tsx";
import { FormError } from "./FormError.tsx";
import { ExternalIcon, LinkIcon, PlusIcon } from "./Icons.tsx";
import { MentionContext } from "./mentionContext.ts";
import {
  MessageTextField,
  useMessageText,
  useWhenTextReady,
} from "./MessageTextField.tsx";
import { GhostButton, Modal } from "./Modal.tsx";
import { requestClose } from "./modalClose.ts";
import { ServerEmojiContext } from "./serverEmojiContext.ts";
import { SubmitButton } from "./SubmitButton.tsx";
import { Button } from "./ui/Button.tsx";
import { Checkbox } from "./ui/Checkbox.tsx";
import { FormField } from "./ui/FormField.tsx";
import { RadioCard } from "./ui/RadioCard.tsx";
import { Select } from "./ui/Select.tsx";
import "./channelTopic.css";
import "./invite.css";
import { ChannelIcon } from "./ChannelIcon.tsx";
import { lazyPart } from "./lazyPart.tsx";
import { ForumTagsField } from "../forums/ForumTagsField.tsx";
import { useForumFields } from "../forums/useForumFields.ts";
import { holdsPosts } from "../servers/holdsPosts.ts";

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
  const draft = useNewServer();
  const { data: requests } = useOwnJoinRequests(open);
  // Read ahead, so the create step opens with them.
  useStarterLayouts(open);
  const close = () => {
    onClose();
    draft.clear();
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
    <Modal
      open={open}
      onClose={close}
      title={title}
      dirty={dirty || draft.dirty}
    >
      {!open ? null : step === "create" ? (
        <CreateServerForm draft={draft} onClose={close} onBack={back} />
      ) : step === "join" ? (
        <JoinServerForm
          autoFocus
          onLeave={close}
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
          {requests?.length ? (
            <Link
              to={OWN_REQUESTS_PATH}
              onClick={close}
              className="join-server__discover"
            >
              {t("add.ownRequests")}
            </Link>
          ) : null}
        </div>
      )}
    </Modal>
  );
}

export function CreateServerDialog({
  template,
  open,
  onClose,
}: {
  /** The code of the template link the server is made from. */
  template?: string;
  open: boolean;
  onClose: () => void;
}) {
  const t = useT(servers);
  const draft = useNewServer();
  const close = () => {
    onClose();
    draft.clear();
  };
  return (
    <Modal
      open={open}
      onClose={close}
      title={t("create.title")}
      dirty={draft.dirty}
    >
      {open ? (
        <CreateServerForm template={template} draft={draft} onClose={close} />
      ) : null}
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

/** The code in the example under the join field. */
const EXAMPLE_CODE = "abcd2345efgh";

/**
 * "Einladungslink oder Code": takes whatever was pasted and opens the
 * invite page, which shows the server before anyone joins, or the page of a
 * template link (GEL-142). The desktop app and an installed PWA have no
 * address bar, so this is their way in. A link of another instance opens in
 * the browser, on a click of its own.
 */
export function JoinServerForm({
  autoFocus,
  onLeave,
  onBack,
  onDirty,
  inline = false,
}: {
  autoFocus?: boolean;
  /** The form leads to another page. */
  onLeave?: () => void;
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
  const [error, setError] = useState<InviteInputError | null>(null);
  const { data: directory } = useDirectoryStatus();
  const origin = ownOrigin() ?? "";

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const parsed = parseInvite(value, origin);
    if ("error" in parsed) {
      setError(parsed);
      event.currentTarget.querySelector<HTMLInputElement>("input")?.focus();
      return;
    }
    onLeave?.();
    void ("template" in parsed
      ? navigate({ to: "/template/$code", params: { code: parsed.template } })
      : navigate({ to: "/invite/$code", params: { code: parsed.code } }));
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
        setError(null);
      }}
      hint={t("join.example", {
        link: `${origin}/invite/${EXAMPLE_CODE}`,
        code: EXAMPLE_CODE,
      })}
      error={error ? inviteInputMessage(error) : undefined}
    />
  );
  const foreign = error?.error === "foreign" ? error.invite : null;
  const elsewhere = (
    <>
      {foreign ? (
        <Button
          className="join-server__foreign"
          onClick={() => openForeignInvite(foreign)}
        >
          {t("join.openForeign", { host: foreign.host })}
          <ExternalIcon size={14} aria-hidden="true" />
        </Button>
      ) : null}
      {directory?.enabled ? (
        <Link
          to="/discover"
          onClick={onLeave}
          className="join-server__discover"
        >
          {t("join.discover")}
        </Link>
      ) : null}
    </>
  );

  if (inline) {
    return (
      <form onSubmit={onSubmit} noValidate className="join-server">
        <div className="join-server__inline">
          {field}
          <Button type="submit">{t("join.submit")}</Button>
        </div>
        {elsewhere}
      </form>
    );
  }
  return (
    <form onSubmit={onSubmit} noValidate className="join-server">
      {field}
      {elsewhere}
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
                <ChannelIcon kind={ch.kind} size={12} />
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
  /** The create dialog with what `channel` has (GEL-178). */
  | { mode: "duplicate"; channel: Channel }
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
        <NamesInTopic server={server}>
          <ChannelForm
            server={server}
            state={state}
            onClose={onClose}
            onDirty={setDirty}
          />
        </NamesInTopic>
      ) : null}
    </Modal>
  );
}

/** Whom and what the topic can name: all of the server, as nobody is
 * notified. */
function NamesInTopic({
  server,
  children,
}: {
  server: ServerDetail;
  children: ReactNode;
}) {
  const mentions = useMemo(() => {
    const members = mentionMembers(server.members);
    return {
      members,
      mentionable: members,
      roles: mentionRoles(server).map((role) => ({
        ...role,
        mentionable: true,
      })),
      channels: channelOptions(server),
      me: undefined,
      keywords: false,
    };
  }, [server]);
  return (
    <MentionContext.Provider value={mentions}>
      <ServerEmojiContext.Provider value={server.emoji}>
        {children}
      </ServerEmojiContext.Provider>
    </MentionContext.Provider>
  );
}

/** The channel's webhooks (GEL-337) come with the server settings' code. */
const ChannelWebhooks = lazyPart(
  () =>
    import("../pages/ServerWebhooks.tsx").then(
      (module) => module.ChannelWebhooks,
    ),
  () => translate(servers, "channel.webhooksFailed"),
).Component;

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
  const copied = state.mode === "duplicate" ? state.channel : null;
  // The channel the dialog opens with; none for a new one from scratch.
  const source = editing ?? copied;
  const [initialName] = useState(() =>
    copied ? copyName(copied, server.channels) : (editing?.name ?? ""),
  );
  const [name, setName] = useState(initialName);
  const [kind, setKind] = useState<ChannelKind>(
    state.mode === "create" ? (state.kind ?? "text") : state.channel.kind,
  );
  const [categoryId, setCategoryId] = useState<string>(
    (state.mode === "create" ? state.categoryId : state.channel.category_id) ??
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
  // (GEL-95) until either field is edited; an edit or a copy starts with the
  // channel's.
  const [initial] = useState<Lists | null>(
    source ? { access: accessOf(source), send: sendAccessOf(source) } : null,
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
  // What a voice channel allows (GEL-158); a copy that is made a text
  // channel has none of it.
  const [sourceVoice] = useState(() =>
    source?.kind === "voice"
      ? {
          limit: source.user_limit ? String(source.user_limit) : "",
          quality: source.audio_quality,
        }
      : null,
  );
  const voice = kind === "voice" ? sourceVoice : null;
  const [limit, setLimit] = useState(voice?.limit ?? "");
  const [quality, setQuality] = useState<ChannelAudioQuality>(
    voice?.quality ?? "standard",
  );
  const forum = useForumFields(
    source && holdsPosts(source.kind) ? source : null,
    copied !== null,
  );
  const posts = holdsPosts(kind);
  const [checked, setChecked] = useState(false);
  const [savedTopic] = useState(source?.topic ?? "");
  const savedWarning = source?.content_warning ?? "";
  const [warning, setWarning] = useState<ContentWarning | "">(savedWarning);
  const topicChanged = () => clearField("topic");
  const topic = useMessageText(savedTopic, TOPIC_MAX, topicChanged);
  const dirty =
    name !== initialName ||
    topic.dirty ||
    warning !== savedWarning ||
    !sameAccess(access, baseline.access) ||
    !sameAccess(send, baseline.send) ||
    (posts && forum.dirty) ||
    (voice !== null && (limit !== voice.limit || quality !== voice.quality));
  useReportDirty(onDirty, dirty);
  // The roles are made in Server settings > Rollen (GEL-99): one click
  // there for whoever sees that section, asking first about unsaved input.
  const sections = serverSettingsSections(server, undefined);
  const manageRoles = sections.includes("rollen")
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

  const preview = kind === "voice" ? name.trim() : slugifyChannelName(name);
  const nameHint = [
    preview && preview !== name.trim()
      ? t(posts ? "channel.savedAsForum" : "channel.savedAs", {
          name: preview,
        })
      : null,
    nameInUse(name, kind, server.channels, editing?.id)
      ? t("channel.nameInUse")
      : null,
  ]
    .filter(Boolean)
    .join(" · ");

  /** A new text channel or forum opens, a new voice channel is shown in the channel
   * list; neither once the user has gone elsewhere. */
  const showCreated = (channel: Channel, from: string) => {
    if (window.location.pathname !== from) return;
    if (channel.kind === "voice") showInList(channel.id);
    else
      void navigate({
        to: "/s/$serverId/c/$channelId",
        params: { serverId: server.id, channelId: channel.id },
      });
  };

  const submit = useWhenTextReady(topic, () => {
    const code = validateChannelName(name, kind);
    const userLimit = voice ? parseUserLimit(limit) : null;
    const tagsWrong = posts && !forum.valid;
    setChecked(true);
    if (code || topic.code || userLimit === undefined || tagsWrong) {
      setFields({
        ...(code && { name: fieldMessage("name", code) }),
        ...(topic.code && { topic: fieldMessage("topic", topic.code) }),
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
        ...((copied || limit !== voice.limit) && { user_limit: userLimit }),
        ...((copied || quality !== voice.quality) && {
          audio_quality: quality,
        }),
      },
      ...(posts && { requireTag: forum.requireTag }),
      ...(topic.dirty
        ? { topic: topic.wire }
        : copied && savedTopic && { topic: savedTopic }),
      ...((warning !== savedWarning || (copied && warning)) && {
        contentWarning: warning,
      }),
    });
    if (request.mode === "edit") {
      update.mutate({ id: request.id, patch: request.patch });
      if (posts) void forum.save(server.id, request.id);
    } else {
      const from = window.location.pathname;
      // The form is gone by the time the server answers. A failure shows
      // its own toast.
      create.mutateAsync(request.input).then(
        (channel) => {
          showCreated(channel, from);
          if (!holdsPosts(channel.kind)) return;
          // A new forum takes neither with its other fields.
          if (forum.requireTag)
            update.mutate({ id: channel.id, patch: { require_tag: true } });
          void forum.save(server.id, channel.id);
        },
        () => undefined,
      );
    }
    onClose();
  });
  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    submit();
  };

  return (
    <>
      <form onSubmit={onSubmit} noValidate className="flex flex-col gap-5">
        {!editing ? (
          <fieldset className="flex flex-col gap-2">
            <legend className="ui-label mb-2">{t("channel.kindLegend")}</legend>
            <div className="grid grid-cols-2 gap-2 [&>:last-child:nth-child(odd)]:col-span-2">
              {(
                [
                  ["text", t("channel.kindText"), t("channel.kindTextHint")],
                  ["voice", t("channel.kindVoice"), t("channel.kindVoiceHint")],
                  // Servers older than v0.32 have none: remove in v0.33.
                  ...(server.forums
                    ? ([
                        [
                          "forum",
                          t("channel.kindForum"),
                          t("channel.kindForumHint"),
                        ],
                        [
                          "media",
                          t("channel.kindMedia"),
                          t("channel.kindMediaHint"),
                        ],
                      ] as const)
                    : []),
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
                      <ChannelIcon kind={value} size={14} />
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
          hint={nameHint || undefined}
        />
        {knowsTopics(server.channels) ? (
          <div className="channel-topic-field">
            <MessageTextField
              text={topic}
              label={t(posts ? "channel.guidelineLabel" : "channel.topicLabel")}
              hint={t(posts ? "channel.guidelineHint" : "channel.topicHint")}
              error={
                topic.code
                  ? fieldMessage("topic", topic.code)
                  : errors.fields.topic
              }
              rows={2}
              onChange={topicChanged}
            />
          </div>
        ) : null}
        {posts ? <ForumTagsField fields={forum} checked={checked} /> : null}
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
        {knowsWarnings(server) ? (
          <FormField
            id="channel-warning"
            label={t("channel.warningLabel")}
            hint={t("channel.warningHint")}
          >
            <Select
              id="channel-warning"
              aria-describedby="channel-warning-hint"
              value={warning}
              onChange={(event) =>
                setWarning(event.target.value as ContentWarning | "")
              }
            >
              <option value="">{t("channel.warning.none")}</option>
              <option value="spoiler">{t("channel.warning.spoiler")}</option>
              <option value="adult">{t("channel.warning.adult")}</option>
            </Select>
          </FormField>
        ) : null}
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
      {topic.suggestions.dialog}
      {editing?.kind === "text" && sections.includes("integrationen") ? (
        <ChannelWebhooks server={server} channel={editing} />
      ) : null}
    </>
  );
}
