// `/s/$serverId/settings`: name, emoji, roles, invites, spam limits, the
// template link, the directory, flagged messages, statistics, members, bans,
// the audit log, leave, transfer and delete.
// Open to every member; `serverSettingsSections` says who sees which
// section and row; transfer and deletion need the owner.

import {
  useNavigate,
  useParams,
  useRouter,
  useRouterState,
} from "@tanstack/react-router";
import {
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  type CSSProperties,
  type FormEvent,
  type ReactNode,
  type RefObject,
} from "react";

import { useUserId } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { ApiError } from "../api/client.ts";
import { BANNER_TARGET, SERVER_ICON_TARGET } from "../auth/avatarImage.ts";
import { fieldMessage, fieldMessages } from "../auth/rules.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { useT } from "../i18n/catalog.ts";
import { common } from "../i18n/catalogs/common.ts";
import { reports } from "../i18n/catalogs/reports.ts";
import { serverSettings } from "../i18n/catalogs/serverSettings.ts";
import { formatDate } from "../i18n/format.ts";
import { Avatar } from "../components/Avatar.tsx";
import { BotLabel } from "../components/BotLabel.tsx";
import { PictureActions } from "../components/PictureActions.tsx";
import { PresenceAvatar } from "../components/PresenceAvatar.tsx";
import { ActionRow } from "../components/ActionRow.tsx";
import { Field } from "../components/Field.tsx";
import {
  ServerBannerImage,
  ServerIconFace,
} from "../components/ServerIcon.tsx";
import { tileInitials, tileTint } from "../components/initials.ts";
import { confirmAction } from "../components/confirm.ts";
import { LoadError } from "../components/LoadError.tsx";
import { FormError } from "../components/FormError.tsx";
import { InviteDialog } from "../components/InviteDialog.tsx";
import { MemberActionsMenu } from "../components/MemberActions.tsx";
import { MemberRolePicker, RoleChips } from "../components/MemberRoles.tsx";
import { SearchIcon } from "../components/Icons.tsx";
import { formatFull } from "../components/messageTime.ts";
import { levelName } from "../components/notificationActions.ts";
import { Badge } from "../components/ui/Badge.tsx";
import { knowsWarnings } from "../servers/contentWarning.ts";
import { Button } from "../components/ui/Button.tsx";
import { fieldDescription } from "../components/ui/fieldDescription.ts";
import { FormField } from "../components/ui/FormField.tsx";
import { Input } from "../components/ui/Input.tsx";
import { RadioCard } from "../components/ui/RadioCard.tsx";
import { Select } from "../components/ui/Select.tsx";
import { Switch } from "../components/ui/Switch.tsx";
import { useTooltip } from "../components/ui/Tooltip.tsx";
import { Textarea } from "../components/ui/Textarea.tsx";
import { CopyButton } from "../components/ui/CopyButton.tsx";
import { InlineStatus } from "../components/ui/InlineStatus.tsx";
import { useInlineStatus } from "../components/ui/useInlineStatus.ts";
import {
  useDirectoryStatus,
  useOpenJoinRequests,
} from "../discover/queries.ts";
import { validateDescription } from "../discover/rules.ts";
import { JOIN_REQUESTS_FRAGMENT } from "../messages/notify.ts";
import { FlaggedMessages } from "../reports/FlaggedMessages.tsx";
import { useFlagCount } from "../reports/queries.ts";
import {
  ACCOUNT_AGE_DAYS,
  AFK_TIMES,
  inviteUrl,
  WAIT_MINUTES,
} from "../servers/api.ts";
import { copyText } from "../servers/clipboard.ts";
import { inviteLine } from "../servers/inviteText.ts";
import { useSettingsOpened } from "../servers/firstSteps.ts";
import { lastChannelsFor, useLastChannel } from "../servers/lastChannel.ts";
import {
  inviteCodes,
  visibleMembers,
  type MemberSort,
  type RoleFilter,
} from "../servers/memberList.ts";
import { useNicknames } from "../people/nicknames.ts";
import { can } from "../servers/permissions.ts";
import { previewDetail, startPreview, usePreview } from "../servers/preview.ts";
import { channelOrder } from "../servers/rows.ts";
import {
  useBans,
  useDeleteServer,
  useInvites,
  useLeaveServer,
  useMemberJoins,
  useRevokeAllInvites,
  useRevokeInvite,
  useSaveServerSafety,
  useServer,
  useServerPicture,
  useServerSafety,
  useUnbanMember,
  useUpdateServer,
  type ServerPicturePart,
} from "../servers/queries.ts";
import { SELECTION_MAX, maySelect } from "../servers/roles.ts";
import {
  safetyFormOf,
  safetyInput,
  validateName,
  type SafetyForm as SafetyFormValues,
} from "../servers/rules.ts";
import { DeleteServerDialog } from "../servers/DeleteServerDialog.tsx";
import { TransferDialog } from "../servers/TransferDialog.tsx";
import type { DirectoryLanguage } from "../discover/types.ts";
import type {
  AccountAgeDays,
  Invite,
  Member,
  MemberJoin,
  ServerDetail,
  ServerNotifyLevel,
  ServerSafetyInput,
  WaitMinutes,
} from "../servers/types.ts";
import { ColorField } from "../theme/ColorField.tsx";
import { useShownTheme } from "../theme/theme.ts";
import { presenceOf, usePresenceStore } from "../ws/live.ts";
import { descriptionMessage } from "./descriptionMessage.ts";
import { FormActions } from "./FormActions.tsx";
import { ServerDescriptionField } from "./ServerDescriptionField.tsx";
import { sectionInView, type SectionJump } from "./sectionSpy.ts";
import { AuditLog } from "./ServerAuditLog.tsx";
import { JoinApprovalForm } from "./JoinApproval.tsx";
import { JoinRequestQueue } from "./JoinRequests.tsx";
import { ListingSettingsPanel } from "./ServerDirectory.tsx";
import { MemberSelectionBar } from "./MemberSelection.tsx";
import { PruneMembersButton } from "./PruneMembers.tsx";
import { BotList } from "./ServerBots.tsx";
import { WebhookList } from "./ServerWebhooks.tsx";
import { ServerEmojiList } from "./ServerEmoji.tsx";
import { RolesEditor } from "./ServerRoles.tsx";
import { StatsPanel } from "./ServerStats.tsx";
import { TemplatePanel } from "./ServerTemplate.tsx";
import { RulesSettings } from "./RulesSettings.tsx";
import { SettingsCloseButton } from "./SettingsClose.tsx";
import { WelcomeText } from "./WelcomeText.tsx";
import { serverSettingsFallback } from "./settingsClose.ts";
import {
  dangerRows,
  serverSettingsSections,
  transferCandidates,
  type SectionId,
} from "./serverSettingsSections.ts";
import { UnsavedFormsContext, useUnsavedForms } from "./unsavedForms.ts";
import "./settings.css";
import { memberPicture } from "../people/displayName.ts";

export function ServerSettingsPage() {
  const { serverId } = useParams({ from: "/workspace/s/$serverId/settings" });
  const { data: server, error, isFetching, refetch } = useServer(serverId);
  const t = useT(serverSettings);
  if (error && !server)
    return (
      <div className="p-6">
        <LoadError
          message={t("loadFailed")}
          pending={isFetching}
          onRetry={() => void refetch()}
        />
      </div>
    );
  if (!server) return null;
  return <Settings key={server.id} server={server} />;
}

/** Each section's label; the ids stay German, they are URL fragments. */
const SECTION_LABEL = {
  allgemein: "section.general",
  regeln: "rules.label",
  emojis: "section.emoji",
  rollen: "section.roles",
  bots: "section.bots",
  integrationen: "section.integrations",
  einladungen: "section.invites",
  sicherheit: "section.safety",
  vorlagen: "section.template",
  statistik: "section.stats",
  mitglieder: "section.members",
  sperren: "section.bans",
  protokoll: "section.audit",
  gefahrenzone: "section.danger",
  verzeichnis: "section.directory",
  gemeldet: "section.flags",
} as const satisfies Record<SectionId, string>;

const sectionId = (id: SectionId) => `server-settings-${id}`;

/** A heading an address can name, and the section it is in. */
type Target = { heading: string; section: SectionId };

const sectionTarget = (section: SectionId): Target => ({
  heading: sectionId(section),
  section,
});

/** What `#server-settings-…` names, whether or not the page shows it. */
function linkedTarget(hash: string): Target | null {
  if (hash === JOIN_REQUESTS_FRAGMENT)
    return { heading: hash, section: "verzeichnis" };
  const section = (Object.keys(SECTION_LABEL) as SectionId[]).find(
    (id) => sectionId(id) === hash,
  );
  return section ? sectionTarget(section) : null;
}

/**
 * Brings a target's heading up under the anchor row. Only this scroller
 * moves: scrollIntoView would also shift the shell around it (it scrolls
 * clipped ancestors too).
 */
function scrollToSection(
  element: HTMLElement,
  target: Target,
): HTMLElement | null {
  const heading = document.getElementById(target.heading);
  if (!heading) return null;
  const margin = parseFloat(getComputedStyle(heading).scrollMarginTop) || 0;
  element.scrollBy({
    top:
      heading.getBoundingClientRect().top -
      element.getBoundingClientRect().top -
      margin,
  });
  return heading;
}

/**
 * The section in view, for the anchor row. A jump marks its section even
 * where the page cannot scroll that heading up to the row (the short last
 * ones), until the reader scrolls on.
 */
function useCurrentSection(
  sections: readonly SectionId[],
  scroller: RefObject<HTMLDivElement | null>,
  nav: RefObject<HTMLElement | null>,
) {
  const [current, setCurrent] = useState(sections[0]);
  const jumped = useRef<SectionJump<SectionId> | null>(null);
  // Opened at a section (`#server-settings-gefahrenzone` from Konto
  // löschen): go there and mark it, again while content loading above moves
  // it, until the reader scrolls or clicks by themselves. The section may
  // still be missing, as Verzeichnis is until the instance answered.
  const opened = useRef(
    typeof window === "undefined"
      ? null
      : linkedTarget(window.location.hash.slice(1)),
  );
  const key = sections.join(" ");

  useEffect(() => {
    const element = scroller.current;
    if (!element) return;
    const ids = key.split(" ") as SectionId[];
    const follow = () => {
      const target = opened.current;
      if (!target || !ids.includes(target.section)) return;
      if (!scrollToSection(element, target)) return;
      jumped.current = { id: target.section, scrollTop: element.scrollTop };
      setCurrent(target.section);
    };
    const release = () => {
      opened.current = null;
    };
    const update = () => {
      const line = nav.current?.getBoundingClientRect().bottom ?? 0;
      const headings = ids.flatMap((id) => {
        const heading = document.getElementById(sectionId(id));
        return heading
          ? [{ id, top: heading.getBoundingClientRect().top - line }]
          : [];
      });
      const view = sectionInView({
        headings,
        scrollTop: element.scrollTop,
        clientHeight: element.clientHeight,
        scrollHeight: element.scrollHeight,
        jump: jumped.current,
      });
      jumped.current = view.jump;
      setCurrent((before) => view.current ?? before);
    };
    const relayout = () => {
      follow();
      update();
    };
    relayout();
    element.addEventListener("scroll", update, { passive: true });
    const own = ["wheel", "touchstart", "keydown", "pointerdown"] as const;
    for (const type of own)
      element.addEventListener(type, release, { passive: true });
    // Invites and bans load later and move the sections below them.
    const resized =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(relayout);
    resized?.observe(element);
    if (element.lastElementChild) resized?.observe(element.lastElementChild);
    return () => {
      element.removeEventListener("scroll", update);
      for (const type of own) element.removeEventListener(type, release);
      resized?.disconnect();
    };
  }, [key, scroller, nav]);

  // On a narrow window the row scrolls sideways: keep the marked link in it.
  useEffect(() => {
    const row = nav.current;
    const link = row?.querySelector('[aria-current="location"]');
    if (!row || !link || row.scrollWidth <= row.clientWidth) return;
    const bounds = row.getBoundingClientRect();
    const box = link.getBoundingClientRect();
    if (box.left < bounds.left)
      row.scrollBy({ left: box.left - bounds.left - 32 });
    else if (box.right > bounds.right)
      row.scrollBy({ left: box.right - bounds.right + 32 });
  }, [current, nav]);

  const jumpTo = (target: Target) => {
    const element = scroller.current;
    const heading = element && scrollToSection(element, target);
    if (!element || !heading) return;
    heading.focus({ preventScroll: true });
    jumped.current = { id: target.section, scrollTop: element.scrollTop };
    setCurrent(target.section);
  };
  const jump = (id: SectionId) => jumpTo(sectionTarget(id));

  // A link to a section while the page is open already, as the server
  // menu's "Beitrittsanfragen" (GEL-146): the page stays, so go there.
  const router = useRouter();
  useEffect(() =>
    router.subscribe("onResolved", ({ toLocation, pathChanged }) => {
      const target = linkedTarget(toLocation.hash);
      if (!target || pathChanged) return;
      opened.current = target;
      jumpTo(target);
    }),
  );
  return [current, jump] as const;
}

function Settings({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const { data: directory } = useDirectoryStatus();
  // A preview of the server as a role (GEL-110) shows a member's
  // settings, which change nothing: no "Server verlassen".
  const previewed = usePreview(server.id) !== null;
  const sections = serverSettingsSections(server, directory?.enabled).filter(
    (id) => !previewed || id !== "gefahrenzone",
  );
  const shows = (id: SectionId) => sections.includes(id);
  useSettingsOpened(server);
  const scroller = useRef<HTMLDivElement>(null);
  const nav = useRef<HTMLElement>(null);
  const unsaved = useUnsavedForms();
  const [current, jump] = useCurrentSection(sections, scroller, nav);
  const requestCount = useOpenJoinRequests(server);
  const tr = useT(reports);
  // Read with the list in its section, like the requests.
  const flagCount = useFlagCount(server, false);
  /** What waits in a section, as its anchor's count and how it is read. */
  const waiting: Partial<Record<SectionId, { n: number; label: string }>> = {
    verzeichnis: requestCount
      ? {
          n: requestCount,
          label: t("joinRequests.count", { count: requestCount }),
        }
      : undefined,
    gemeldet: flagCount
      ? { n: flagCount, label: tr("flags.count", { count: flagCount }) }
      : undefined,
  };
  const userId = useUserId();
  const lastChannel = useLastChannel(
    (s) => lastChannelsFor(s.byUser, userId)[server.id],
  );
  return (
    <div className="settings-screen">
      <header className="lr-channel-header settings-header">
        <h1>
          {/* The server menu's word for this page (ChannelSidebar). */}
          {t(can(server, "manage_server") ? "title" : "membersTitle")}
          <span className="settings-header-context"> · {server.name}</span>
        </h1>
        <SettingsCloseButton
          fallback={serverSettingsFallback(server.id, lastChannel)}
        />
      </header>
      <div ref={scroller} className="settings-scroll">
        <nav
          ref={nav}
          className="server-settings-nav"
          aria-label={t("navLabel")}
        >
          {sections.map((id) => (
            <a
              key={id}
              href={`#${sectionId(id)}`}
              aria-current={id === current ? "location" : undefined}
              onClick={(event) => {
                // Scroll inside the page; the address stays the server's.
                event.preventDefault();
                jump(id);
              }}
            >
              {t(SECTION_LABEL[id])}
              {waiting[id] ? (
                <Badge tone="count">
                  <span aria-hidden="true">{waiting[id].n}</span>
                  <span className="sr-only">{waiting[id].label}</span>
                </Badge>
              ) : null}
            </a>
          ))}
        </nav>
        <UnsavedFormsContext value={unsaved}>
          <div className="settings-area server-settings">
            {shows("allgemein") ? <GeneralSection server={server} /> : null}
            {shows("regeln") ? (
              <Section id="regeln" hint={t("rules.hint")}>
                <RulesSettings server={server} />
              </Section>
            ) : null}
            {shows("emojis") ? (
              <Section
                id="emojis"
                hint={t(
                  can(server, "manage_server")
                    ? "emoji.hintManage"
                    : "emoji.hint",
                )}
              >
                <ServerEmojiList server={server} emoji={server.emoji} />
              </Section>
            ) : null}
            {shows("rollen") ? <RolesSection server={server} /> : null}
            {shows("bots") ? (
              <Section id="bots" hint={t("bots.hint")}>
                <BotList server={server} onManageRoles={() => jump("rollen")} />
              </Section>
            ) : null}
            {shows("integrationen") ? (
              <Section id="integrationen" hint={t("webhooks.hint")}>
                <WebhookList server={server} />
              </Section>
            ) : null}
            {shows("einladungen") ? <InvitesSection server={server} /> : null}
            {shows("sicherheit") ? <SafetySection server={server} /> : null}
            {shows("vorlagen") ? (
              <Section id="vorlagen" hint={t("template.hint")}>
                <TemplatePanel serverId={server.id} />
              </Section>
            ) : null}
            {shows("verzeichnis") && directory ? (
              directory.enabled ? (
                <DirectorySection
                  server={server}
                  languages={directory.languages}
                />
              ) : (
                // Switched off by the operator (GEL-219): no listing, but
                // requests from before are still answered.
                <Section id="verzeichnis" hint={t("directory.off")}>
                  <JoinRequestQueue server={server} />
                </Section>
              )
            ) : null}
            {shows("gemeldet") ? (
              <Section id="gemeldet">
                <FlaggedMessages server={server} />
              </Section>
            ) : null}
            {shows("statistik") ? (
              <Section id="statistik" hint={t("stats.hint")}>
                <StatsPanel server={server} />
              </Section>
            ) : null}
            <MembersSection
              server={server}
              onManageRoles={() => jump("rollen")}
            />
            {shows("sperren") ? <BansSection server={server} /> : null}
            {shows("protokoll") ? (
              <Section id="protokoll" hint={t("audit.hint")}>
                <AuditLog server={server} />
              </Section>
            ) : null}
            {shows("gefahrenzone") ? <DangerSection server={server} /> : null}
          </div>
        </UnsavedFormsContext>
      </div>
    </div>
  );
}

function Section({
  id,
  title,
  hint,
  className,
  children,
}: {
  id: SectionId;
  title?: string;
  hint?: string;
  className?: string;
  children?: ReactNode;
}) {
  const t = useT(serverSettings);
  return (
    <section
      className={["server-settings-section", className]
        .filter(Boolean)
        .join(" ")}
      aria-labelledby={sectionId(id)}
    >
      <header className="server-settings-section__heading">
        <h2 id={sectionId(id)} tabIndex={-1}>
          {title ?? t(SECTION_LABEL[id])}
        </h2>
        {hint ? <p>{hint}</p> : null}
      </header>
      {children}
    </section>
  );
}

/** What the form under "Allgemein" holds. */
type Profile = { name: string; description: string };

function GeneralSection({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const saved: Profile = {
    name: server.name,
    description: server.description ?? "",
  };
  // What was typed; a field left alone follows the server's.
  const [draft, setDraft] = useState<Partial<Profile>>({});
  const { name, description } = { ...saved, ...draft };
  const { errors, clear, clearField, setFields, fromError } = useFormErrors();
  const update = useUpdateServer(server.id);
  const status = useInlineStatus();
  const changed: Partial<Profile> = {
    ...(name.trim() !== saved.name ? { name } : {}),
    ...(description.trim() !== saved.description ? { description } : {}),
  };
  const edit = (field: keyof Profile, value: string) => {
    setDraft((current) => ({ ...current, [field]: value }));
    clearField(field);
  };

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const fields: Record<string, string> = {};
    const nameCode = validateName(name);
    if (nameCode) fields.name = fieldMessage("name", nameCode);
    // Whether the directory needs one is the server's to say.
    const code = validateDescription(description, false);
    if (code) fields.description = descriptionMessage(code);
    if (Object.keys(fields).length > 0) {
      setFields(fields);
      return;
    }
    status.clear();
    update.mutate(changed, {
      onSuccess: () => {
        // What was typed since stays, unsaved.
        setDraft((current) => (current === draft ? {} : current));
        status.show({ tone: "success", message: tc("saved") });
      },
      onError: (error) => {
        fromError(error);
        const code =
          error instanceof ApiError ? error.fields?.description : undefined;
        if (code) setFields({ description: descriptionMessage(code) });
      },
    });
  };

  return (
    <Section id="allgemein" hint={t("general.hint")}>
      <IconRow server={server} />
      <BannerRow server={server} />
      <form onSubmit={onSubmit} noValidate className="settings-form">
        <Field
          id="server-name"
          label={t("general.nameLabel")}
          type="text"
          maxLength={100}
          value={name}
          onChange={(event) => edit("name", event.target.value)}
          error={errors.fields.name}
        />
        <ServerDescriptionField
          value={description}
          hint={t("general.descriptionHint")}
          error={errors.fields.description}
          onChange={(value) => edit("description", value)}
        />
        <FormError message={errors.form} reference={errors.reference} />
        <FormActions
          dirty={Object.keys(changed).length > 0}
          pending={update.isPending}
          status={status.status}
          onReset={() => {
            setDraft({});
            clear();
          }}
        />
      </form>
      <WelcomeText server={server} />
      {server.accent !== undefined ? (
        <ServerAccent server={server} saved={server.accent} />
      ) : null}
      {knowsWarnings(server) ? <AdultServer server={server} /> : null}
      <NotifyDefault server={server} />
      <AfkSettings server={server} />
      <WelcomeSettings server={server} />
    </Section>
  );
}

/** The accent colour members see in the server (GEL-232). Without one the
 * field starts at that of the viewer's theme. */
function ServerAccent({
  server,
  saved,
}: {
  server: ServerDetail;
  saved: string | null;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const [draft, setDraft] = useState<string | null>(null);
  const own = useShownTheme((s) => s.theme?.colors.accent);
  const update = useUpdateServer(server.id);
  const status = useInlineStatus();
  const save = (accent: string) => {
    status.clear();
    update.mutate(
      { accent },
      {
        onSuccess: () => {
          setDraft((current) => (current === draft ? null : current));
          status.show({ tone: "success", message: tc("saved") });
        },
      },
    );
  };
  return (
    <form
      className="settings-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (draft !== null) save(draft);
      }}
    >
      <div className="ui-form-field">
        <ColorField
          name={t("accent.label")}
          value={draft ?? saved ?? own ?? "#000000"}
          onChange={(color) => {
            const next = color.toLowerCase();
            setDraft(next === saved ? null : next);
          }}
        />
        <p className="ui-hint">
          {t("accent.hint")}
          {saved === null ? ` ${t("accent.none")}` : null}
        </p>
      </div>
      {saved !== null ? (
        <div className="settings-actions">
          <Button
            size="sm"
            disabled={update.isPending}
            onClick={() => save("")}
          >
            {t("accent.remove")}
          </Button>
        </div>
      ) : null}
      <FormActions
        dirty={draft !== null}
        pending={update.isPending}
        status={status.status}
        onReset={() => setDraft(null)}
      />
    </form>
  );
}

/** An 18+ server (GEL-264); applies at once. */
function AdultServer({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const update = useUpdateServer(server.id);
  return (
    <div className="settings-form">
      <Switch
        label={t("adult.label")}
        description={t("adult.hint")}
        checked={server.adult ?? false}
        onChange={(event) => update.mutate({ adult: event.target.checked })}
      />
    </div>
  );
}

const NOTIFY_DEFAULTS = [
  "all",
  "mentions",
] as const satisfies readonly ServerNotifyLevel[];

/** What members without their own setting get (GEL-203); applies at once,
 * like the picture. */
function NotifyDefault({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const update = useUpdateServer(server.id);
  const hintId = useId();
  const current = server.default_notify_level;
  return (
    <fieldset
      className="settings-fieldset settings-radio-group"
      aria-describedby={hintId}
    >
      <legend className="ui-label">{t("general.notifyLabel")}</legend>
      {NOTIFY_DEFAULTS.map((level) => (
        <RadioCard
          key={level}
          name={`server-notify-default-${server.id}`}
          value={level}
          checked={current === level}
          onChange={() => update.mutate({ default_notify_level: level })}
          label={levelName(level)}
        />
      ))}
      <p id={hintId} className="ui-hint">
        {t("general.notifyHint")}
      </p>
    </fieldset>
  );
}

/** Where idle members of voice channels go, and after how long (GEL-198);
 * both apply at once. */
function AfkSettings({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const update = useUpdateServer(server.id);
  const channelId = useId();
  const timeId = useId();
  const current = server.afk_channel_id;
  const channels = server.channels.filter((c) => c.kind === "voice");
  const hint = t("afk.channelHint");
  return (
    <div className="settings-form">
      <FormField id={channelId} label={t("afk.channelLabel")} hint={hint}>
        <Select
          id={channelId}
          value={current ?? ""}
          aria-describedby={fieldDescription(channelId, { hint })}
          onChange={(event) =>
            update.mutate({ afk_channel_id: event.target.value })
          }
        >
          <option value="">{t("afk.none")}</option>
          {current && !channels.some((c) => c.id === current) ? (
            <option value={current}>{t("afk.hidden")}</option>
          ) : null}
          {channels.map((channel) => (
            <option key={channel.id} value={channel.id}>
              {channel.name}
            </option>
          ))}
        </Select>
      </FormField>
      <FormField id={timeId} label={t("afk.timeLabel")}>
        <Select
          id={timeId}
          value={String(server.afk_timeout_s)}
          disabled={current === null}
          onChange={(event) =>
            update.mutate({ afk_timeout_s: Number(event.target.value) })
          }
        >
          {AFK_TIMES.map((seconds) => (
            <option key={seconds} value={seconds}>
              {t("afk.minutes", { minutes: seconds / 60 })}
            </option>
          ))}
        </Select>
      </FormField>
    </div>
  );
}

/** Whether a line in a text channel says who joined, and which channel
 * (GEL-138); both apply at once. */
function WelcomeSettings({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const update = useUpdateServer(server.id);
  const channelId = useId();
  const current = server.system_channel_id;
  const channels = server.channels.filter((c) => c.kind === "text");
  const chosen = channels.find((c) => c.id === current);
  // Switched on, it starts with a channel that new members see.
  const first = channels.find((c) => !c.limited) ?? channels[0];
  const hint = chosen?.limited ? t("welcome.limited") : undefined;
  const choose = (id: string) => update.mutate({ system_channel_id: id });
  return (
    <div className="settings-form">
      <Switch
        label={t("welcome.label")}
        description={t(first ? "welcome.hint" : "welcome.noChannel")}
        checked={current !== null}
        disabled={current === null && !first}
        onChange={(event) =>
          choose(event.target.checked && first ? first.id : "")
        }
      />
      {current === null ? null : (
        <FormField id={channelId} label={t("welcome.channelLabel")} hint={hint}>
          <Select
            id={channelId}
            value={current}
            aria-describedby={fieldDescription(channelId, { hint })}
            onChange={(event) => choose(event.target.value)}
          >
            {chosen ? null : <option value={current}>{t("afk.hidden")}</option>}
            {channels.map((channel) => (
              <option key={channel.id} value={channel.id}>
                {channel.name}
              </option>
            ))}
          </Select>
        </FormField>
      )}
    </div>
  );
}

const PICTURE = {
  icon: {
    target: SERVER_ICON_TARGET,
    upload: "icon.upload",
    pickLabel: "icon.pickLabel",
  },
  banner: {
    target: BANNER_TARGET,
    upload: "banner.upload",
    pickLabel: "banner.pickLabel",
  },
} as const;

function ServerPicture({
  server,
  part,
}: {
  server: ServerDetail;
  part: ServerPicturePart;
}) {
  const t = useT(serverSettings);
  const { target, upload, pickLabel } = PICTURE[part];
  return (
    <PictureActions
      picture={useServerPicture(server.id, part)}
      shown={Boolean(server[`${part}_url`])}
      target={target}
      upload={t(upload)}
      pickLabel={t(pickLabel)}
    />
  );
}

function IconRow({ server }: { server: ServerDetail }) {
  return (
    <div className="settings-avatar-row">
      <span
        className="server-tile server-settings-icon"
        style={{ "--server-tile": tileTint(server.id) } as CSSProperties}
        aria-hidden="true"
      >
        <ServerIconFace
          url={server.icon_url}
          fallback={tileInitials(server.name)}
        />
      </span>
      <div className="settings-avatar-actions">
        <ServerPicture server={server} part="icon" />
      </div>
    </div>
  );
}

function BannerRow({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const labelId = useId();
  return (
    <div className="ui-form-field" role="group" aria-labelledby={labelId}>
      <span id={labelId} className="ui-label">
        {t("banner.label")}
      </span>
      <ServerBannerImage
        url={server.banner_url}
        className="server-settings-banner"
      />
      <ServerPicture server={server} part="banner" />
      <p className="ui-hint">{t("banner.hint")}</p>
    </div>
  );
}

/** Roles: the list and the chosen role's panel; each change saves at once. */
function RolesSection({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const navigate = useNavigate();
  const unsaved = useContext(UnsavedFormsContext);
  const userId = useUserId();
  const lastChannel = useLastChannel(
    (s) => lastChannelsFor(s.byUser, userId)[server.id],
  );
  // "Beenden" of a role preview comes back to the role it showed (GEL-110).
  const initial = useRouterState({
    select: (s) => s.location.state.rolesEditor,
  });
  /** "Als diese Rolle ansehen": the preview starts in the channel the user
   * had open, where the role sees it, else in the role's first channel,
   * else on the server's page. */
  const viewAs = async (roles: string[]) => {
    // Asked before the preview starts: it already shows a member's settings,
    // without the forms.
    if (unsaved && !(await unsaved.mayLeave())) return;
    const view = previewDetail(server, roles, userId);
    const channel =
      view.channels.find((c) => c.id === lastChannel) ?? channelOrder(view)[0];
    startPreview({ server: server.id, roles });
    void navigate(
      channel
        ? {
            to: "/s/$serverId/c/$channelId",
            params: { serverId: server.id, channelId: channel.id },
            ignoreBlocker: true,
          }
        : {
            to: "/s/$serverId",
            params: { serverId: server.id },
            ignoreBlocker: true,
          },
    );
  };
  return (
    <Section
      id="rollen"
      hint={t("roles.hint")}
      className="server-settings-section--roles"
    >
      <RolesEditor
        server={server}
        initial={initial}
        onViewAs={(roles) => void viewAs(roles)}
      />
    </Section>
  );
}

function InvitesSection({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const {
    data: invites,
    isPending,
    error,
    isFetching,
    refetch,
  } = useInvites(server.id, true);
  const revoke = useRevokeInvite(server.id);
  const [inviting, setInviting] = useState(false);
  const status = useInlineStatus();
  // When the page opened: "läuft in 6 Tagen ab" needs no live clock.
  const [now] = useState(Date.now);

  // The row's button says "Kopiert"; only a failure needs the line.
  const copy = async (invite: Invite): Promise<boolean> => {
    if (await copyText(inviteUrl(invite.code))) {
      status.clear();
      return true;
    }
    status.show({
      tone: "error",
      message: t("invites.copyFailed", { code: invite.code }),
    });
    return false;
  };

  return (
    <Section id="einladungen" hint={t("invites.hint")}>
      {server.role === "owner" ? <JoinApprovalForm server={server} /> : null}
      <div className="settings-actions">
        {can(server, "create_invites") ? (
          <Button onClick={() => setInviting(true)}>
            {t("invites.create")}
          </Button>
        ) : null}
        <InlineStatus status={status.status} />
      </div>
      <InviteDialog
        server={server}
        open={inviting}
        onClose={() => setInviting(false)}
      />
      {isPending ? (
        <p className="settings-hint">{t("invites.loading")}</p>
      ) : error ? (
        <LoadError
          message={t("invites.loadFailed")}
          pending={isFetching}
          onRetry={() => void refetch()}
        />
      ) : !invites || invites.length === 0 ? (
        <p className="settings-hint">{t("invites.empty")}</p>
      ) : (
        <ul className="server-settings-list">
          {invites.map((invite) => (
            <InviteRow
              key={invite.code}
              server={server}
              invite={invite}
              now={now}
              onCopy={() => copy(invite)}
              onRevoke={async () => {
                if (
                  await confirmAction({
                    title: t("invites.revokeTitle"),
                    message: t("invites.revokeMessage"),
                    confirmLabel: t("invites.revoke"),
                  })
                )
                  revoke.mutate(invite.code, {
                    onSuccess: () =>
                      status.show({
                        tone: "success",
                        message: t("invites.revoked"),
                      }),
                  });
              }}
            />
          ))}
        </ul>
      )}
    </Section>
  );
}

function InviteRow({
  server,
  invite,
  now,
  onCopy,
  onRevoke,
}: {
  server: ServerDetail;
  invite: Invite;
  now: number;
  onCopy: () => Promise<boolean>;
  onRevoke: () => void;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  return (
    <li className="server-settings-row">
      <Avatar
        id={invite.created_by}
        name={invite.creator_name}
        url={invite.creator_avatar_url}
        decorative
      />
      <div className="server-settings-row__main">
        <code className="server-settings-code">{invite.code}</code>
        <span className="settings-hint">
          {t("invites.createdBy", {
            name: invite.creator_name,
            date: formatDate(invite.created_at, { dateStyle: "medium" }),
          })}{" "}
          · {inviteLine(invite, now)}
        </span>
        {server.join_approval && invite.admits_directly ? (
          <Badge>{t("approval.admitsDirectly")}</Badge>
        ) : null}
        <RoleChips server={server} roleIds={invite.role_ids} />
      </div>
      <div className="server-settings-row__actions">
        <CopyButton size="sm" onCopy={onCopy}>
          {tc("copy")}
        </CopyButton>
        <Button size="sm" variant="danger-outline" onClick={onRevoke}>
          {t("invites.revoke")}
        </Button>
      </div>
    </li>
  );
}

/** Sicherheit (GEL-154): the mention limit and the blocked words in names. */
function SafetySection({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const { data, error, isFetching, refetch } = useServerSafety(server.id, true);
  return (
    <Section id="sicherheit">
      {data ? (
        <SafetyForm server={server} saved={data} />
      ) : error ? (
        <LoadError
          message={t("safety.loadFailed")}
          pending={isFetching}
          onRetry={() => void refetch()}
        />
      ) : (
        <p className="settings-hint">{t("safety.loading")}</p>
      )}
    </Section>
  );
}

function SafetyForm({
  server,
  saved,
}: {
  server: ServerDetail;
  saved: ServerSafetyInput;
}) {
  const t = useT(serverSettings);
  const tc = useT(common);
  const ids = useId();
  const formRef = useRef<HTMLFormElement>(null);
  // What was edited; `null` follows what the server holds.
  const [draft, setDraft] = useState<SafetyFormValues | null>(null);
  const form = draft ?? safetyFormOf(saved);
  const { errors, clear, clearField, setFields, fromError } =
    useFormErrors(formRef);
  const save = useSaveServerSafety(server.id);
  const status = useInlineStatus();
  const parsed = safetyInput(form);
  const dirty =
    parsed.errors !== undefined ||
    parsed.input.mention_limit !== saved.mention_limit ||
    parsed.input.blocked_name_words.join("\n") !==
      saved.blocked_name_words.join("\n") ||
    form.wait_minutes !== saved.wait_minutes ||
    form.min_account_age_days !== saved.min_account_age_days;
  const wordsId = `${ids}-words`;
  const wordsError = errors.fields.blocked_name_words;
  const wordsHint = t("safety.blockedWordsHint");

  const edit = <K extends keyof typeof form>(
    field: K,
    value: (typeof form)[K],
  ) => {
    setDraft((current) => ({
      ...(current ?? safetyFormOf(saved)),
      [field]: value,
    }));
    clearField(field);
  };

  const onSubmit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (parsed.errors) {
      setFields(fieldMessages(parsed.errors));
      return;
    }
    status.clear();
    save.mutate(parsed.input, {
      // The words as stored: trimmed, lower-case, each once.
      onSuccess: () => {
        setDraft((current) => (current === draft ? null : current));
        status.show({ tone: "success", message: tc("saved") });
      },
      onError: fromError,
    });
  };

  return (
    <form
      ref={formRef}
      onSubmit={onSubmit}
      noValidate
      className="settings-form"
    >
      <Field
        id={`${ids}-mentions`}
        label={t("safety.mentionLimit")}
        hint={t("safety.mentionLimitHint")}
        type="text"
        inputMode="numeric"
        value={form.mention_limit}
        onChange={(event) => edit("mention_limit", event.target.value)}
        error={errors.fields.mention_limit}
      />
      <FormField
        id={wordsId}
        label={t("safety.blockedWords")}
        hint={wordsHint}
        error={wordsError}
      >
        <Textarea
          id={wordsId}
          rows={5}
          value={form.blocked_name_words}
          onChange={(event) => edit("blocked_name_words", event.target.value)}
          invalid={Boolean(wordsError)}
          aria-describedby={fieldDescription(wordsId, {
            error: wordsError,
            hint: wordsHint,
          })}
          spellCheck={false}
          autoCapitalize="none"
          className="resize-y"
        />
      </FormField>
      <SafetyChoice
        id={`${ids}-wait`}
        label={t("safety.waitMinutes")}
        hint={t("safety.waitMinutesHint")}
        choices={WAIT_MINUTES.map((value) => ({
          value,
          label: t(WAIT_LABEL[value]),
        }))}
        value={form.wait_minutes}
        onChange={(value) => edit("wait_minutes", value)}
        error={errors.fields.wait_minutes}
      />
      <SafetyChoice
        id={`${ids}-age`}
        label={t("safety.accountAge")}
        hint={t("safety.accountAgeHint")}
        choices={ACCOUNT_AGE_DAYS.map((value) => ({
          value,
          label: t(AGE_LABEL[value]),
        }))}
        value={form.min_account_age_days}
        onChange={(value) => edit("min_account_age_days", value)}
        error={errors.fields.min_account_age_days}
      />
      <FormError message={errors.form} reference={errors.reference} />
      <FormActions
        dirty={dirty}
        pending={save.isPending}
        status={status.status}
        onReset={() => {
          setDraft(null);
          clear();
        }}
      />
    </form>
  );
}

const WAIT_LABEL = {
  5: "safety.wait5",
  10: "safety.wait10",
  60: "safety.wait60",
  1440: "safety.wait1440",
} as const satisfies Record<WaitMinutes, keyof typeof serverSettings.de>;

const AGE_LABEL = {
  1: "safety.age1",
  7: "safety.age7",
} as const satisfies Record<AccountAgeDays, keyof typeof serverSettings.de>;

/** A Sicherheit setting that is off or one of a few values (GEL-157). */
function SafetyChoice<T extends number>({
  id,
  label,
  hint,
  choices,
  value,
  onChange,
  error,
}: {
  id: string;
  label: string;
  hint: string;
  choices: { value: T; label: string }[];
  value: T | null;
  onChange: (value: T | null) => void;
  error?: string;
}) {
  const t = useT(serverSettings);
  return (
    <FormField id={id} label={label} hint={hint} error={error}>
      <Select
        id={id}
        value={value === null ? "" : String(value)}
        invalid={Boolean(error)}
        aria-describedby={fieldDescription(id, { error, hint })}
        onChange={(event) =>
          onChange(
            choices.find(
              (choice) => String(choice.value) === event.target.value,
            )?.value ?? null,
          )
        }
      >
        <option value="">{t("safety.off")}</option>
        {choices.map((choice) => (
          <option key={choice.value} value={String(choice.value)}>
            {choice.label}
          </option>
        ))}
      </Select>
    </FormField>
  );
}

/** The owner's listing, then the join requests for everyone who answers. */
function DirectorySection({
  server,
  languages,
}: {
  server: ServerDetail;
  languages: readonly DirectoryLanguage[];
}) {
  const t = useT(serverSettings);
  const owner = server.role === "owner";
  return (
    <Section id="verzeichnis" hint={owner ? t("directory.hint") : undefined}>
      {owner ? (
        <ListingSettingsPanel server={server} languages={languages} />
      ) : null}
      <JoinRequestQueue server={server} />
    </Section>
  );
}

const SORT_LABEL = {
  oldest: "members.sortOldest",
  newest: "members.sortNewest",
  name: "members.sortName",
} as const satisfies Record<MemberSort, string>;

const VIA_LABEL = {
  directory: "members.viaDirectory",
  request: "members.viaRequest",
  created: "members.viaCreated",
} as const;

/** The role select's value: "all", "none" or a role id. */
const roleFilter = (value: string): RoleFilter =>
  value === "all" || value === "none" ? value : { roleId: value };

function MembersSection({
  server,
  onManageRoles,
}: {
  server: ServerDetail;
  onManageRoles: () => void;
}) {
  const t = useT(serverSettings);
  const byServer = usePresenceStore((s) => s.byServer);
  const manage = can(server, "manage_server");
  const moderate = can(server, "moderate_members");
  const me = useSession((s) => s.user?.id);
  // How each member joined: moderators only (GEL-166). A disabled query
  // still answers from its cache, so a role preview or a lost right must
  // not show what was loaded before.
  const { data: cachedJoins } = useMemberJoins(server.id, moderate);
  const joins = moderate ? cachedJoins : undefined;
  const [search, setSearch] = useState("");
  const [sort, setSort] = useState<MemberSort>("oldest");
  const [pickedRole, setRole] = useState("all");
  const [pickedInvite, setInvite] = useState("");
  const codes = joins ? inviteCodes(server.members, joins) : [];
  // A role deleted or a code no member holds any more: everyone again.
  const role =
    pickedRole === "all" ||
    pickedRole === "none" ||
    server.roles.some((r) => r.id === pickedRole)
      ? pickedRole
      : "all";
  const invite = codes.includes(pickedInvite) ? pickedInvite : "";
  const nicknames = useNicknames();
  const shown = visibleMembers(server.members, joins, {
    search,
    sort,
    role: roleFilter(role),
    invite: invite || null,
    nicknames,
  });
  const joinOf = new Map(joins?.map((join) => [join.user_id, join]));
  const id = useId();
  // Whose name holds one of the server's blocked words (GEL-154).
  const { data: safety } = useServerSafety(server.id, manage || moderate);
  const flagged = new Set(safety?.flagged_members);
  // Selected user ids (GEL-121). Only members still here and still
  // selectable count, so one who left or rose above the caller drops out.
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const selectable = (member: Member) => maySelect(server, me ?? "", member);
  const chosen = server.members.filter(
    (member) => selected.has(member.user_id) && selectable(member),
  );
  const toggle = (userId: string) =>
    setSelected((current) => {
      const next = new Set(current);
      if (!next.delete(userId)) next.add(userId);
      return next;
    });
  const selects = server.members.some(selectable);
  return (
    <Section
      id="mitglieder"
      title={t("members.title", { count: server.members.length })}
      hint={manage ? t("members.hint") : undefined}
    >
      <div className="server-settings-members-tools">
        <div className="server-settings-search">
          <SearchIcon size={16} aria-hidden="true" />
          <Input
            type="search"
            aria-label={t("members.search")}
            placeholder={t("members.search")}
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />
        </div>
        <FormField id={`${id}-sort`} label={t("members.sort")}>
          <Select
            id={`${id}-sort`}
            value={sort}
            onChange={(event) => setSort(event.target.value as MemberSort)}
          >
            {(Object.keys(SORT_LABEL) as MemberSort[]).map((key) => (
              <option key={key} value={key}>
                {t(SORT_LABEL[key])}
              </option>
            ))}
          </Select>
        </FormField>
        <FormField id={`${id}-role`} label={t("members.filterRole")}>
          <Select
            id={`${id}-role`}
            value={role}
            onChange={(event) => setRole(event.target.value)}
          >
            <option value="all">{t("members.filterAllRoles")}</option>
            <option value="none">{t("members.filterNoRole")}</option>
            {server.roles.map((r) => (
              <option key={r.id} value={r.id}>
                {r.name}
              </option>
            ))}
          </Select>
        </FormField>
        {codes.length > 0 ? (
          <FormField id={`${id}-invite`} label={t("members.filterInvite")}>
            <Select
              id={`${id}-invite`}
              value={invite}
              onChange={(event) => setInvite(event.target.value)}
            >
              <option value="">{t("members.filterAllInvites")}</option>
              {codes.map((code) => (
                <option key={code} value={code}>
                  {code}
                </option>
              ))}
            </Select>
          </FormField>
        ) : null}
        {moderate ? <PruneMembersButton serverId={server.id} /> : null}
      </div>
      {selects ? (
        <MemberSelectionBar
          server={server}
          chosen={chosen}
          onClear={() => setSelected(new Set())}
        />
      ) : null}
      {shown.length === 0 ? (
        <p className="settings-hint">{t("members.noMatch")}</p>
      ) : (
        <ul className="server-settings-list">
          {shown.map((member) => (
            <li key={member.user_id} className="server-settings-row">
              {selects ? (
                <span className="server-settings-row__check">
                  {selectable(member) ? (
                    <input
                      type="checkbox"
                      className="ui-check"
                      aria-label={t("members.select", { name: member.name })}
                      checked={chosen.includes(member)}
                      disabled={
                        !chosen.includes(member) &&
                        chosen.length >= SELECTION_MAX
                      }
                      onChange={() => toggle(member.user_id)}
                    />
                  ) : null}
                </span>
              ) : null}
              {member.bot ? (
                <Avatar
                  id={member.user_id}
                  name={member.name}
                  url={memberPicture(member)}
                />
              ) : (
                <PresenceAvatar
                  id={member.user_id}
                  name={member.name}
                  url={memberPicture(member)}
                  status={presenceOf(byServer, server.id, member.user_id)}
                />
              )}
              <div className="server-settings-row__main">
                <span className="server-settings-row__name">
                  {member.name}
                  <BotLabel of={member} />
                </span>
                <JoinedLine
                  member={member}
                  // Without the list (no right, loading, failed): no source.
                  join={
                    joins && !member.bot
                      ? (joinOf.get(member.user_id) ?? null)
                      : undefined
                  }
                />
              </div>
              {flagged.has(member.user_id) ? (
                <Badge tone="warning">{t("members.flagged")}</Badge>
              ) : null}
              {member.role === "owner" ? (
                <Badge tone="accent">{t("members.owner")}</Badge>
              ) : (
                <>
                  <RoleChips server={server} roleIds={member.role_ids} />
                  {manage ? (
                    <MemberRolePicker
                      server={server}
                      member={member}
                      onManage={onManageRoles}
                    />
                  ) : null}
                </>
              )}
              <MemberActionsMenu
                server={server}
                member={member}
                fallback={
                  // Keeps the column of the "…", so the badge and chips
                  // line up.
                  moderate ? (
                    <span
                      className="server-settings-row__menu-slot"
                      aria-hidden
                    />
                  ) : null
                }
              />
            </li>
          ))}
        </ul>
      )}
    </Section>
  );
}

/**
 * "Beigetreten am 03.05.2026", the exact time on hover and keyboard focus;
 * for moderators also how: `join` is the member's entry, `null` for one
 * who joined before sources were kept, `undefined` without the list.
 */
function JoinedLine({
  member,
  join,
}: {
  member: Member;
  join: MemberJoin | null | undefined;
}) {
  const t = useT(serverSettings);
  const tip = useTooltip({ label: formatFull(member.joined_at) });
  const source =
    join === undefined
      ? null
      : join === null
        ? t("members.viaUnknown")
        : join.via === "invite"
          ? join.invited_by
            ? t("members.viaInviteBy", {
                code: join.invite_code,
                name: join.invited_by.name,
              })
            : t("members.viaInvite", { code: join.invite_code })
          : t(VIA_LABEL[join.via]);
  return (
    <span className="settings-hint">
      <time
        dateTime={member.joined_at}
        tabIndex={0}
        className="server-settings-joined"
        {...tip.trigger}
      >
        {t("members.joined", {
          date: formatDate(member.joined_at, { dateStyle: "medium" }),
        })}
      </time>
      {tip.tooltip}
      {source ? <> · {source}</> : null}
    </span>
  );
}

function BansSection({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const {
    data: bans,
    isPending,
    error,
    isFetching,
    refetch,
  } = useBans(server.id, true);
  const unban = useUnbanMember(server.id);

  return (
    <Section id="sperren" title={t("bans.title")} hint={t("bans.hint")}>
      {/* A second account can still come in by a live link (GEL-121). */}
      {can(server, "manage_server") && bans && bans.length > 0 ? (
        <RevokeAllInvites serverId={server.id} />
      ) : null}
      {isPending ? (
        <p className="settings-hint">{t("bans.loading")}</p>
      ) : error ? (
        <LoadError
          message={t("bans.loadFailed")}
          pending={isFetching}
          onRetry={() => void refetch()}
        />
      ) : !bans || bans.length === 0 ? (
        <p className="settings-hint">{t("bans.empty")}</p>
      ) : (
        <ul className="server-settings-list">
          {bans.map((ban) => (
            <li key={ban.user_id} className="server-settings-row">
              <PresenceAvatar
                id={ban.user_id}
                name={ban.name}
                url={ban.avatar_url}
                status="x"
              />
              <div className="server-settings-row__main">
                <span className="server-settings-row__name">{ban.name}</span>
                <span className="settings-hint">
                  <time dateTime={ban.banned_at}>
                    {formatDate(ban.banned_at, { dateStyle: "medium" })}
                  </time>
                  {" · "}
                  {ban.banned_by_name
                    ? t("bans.bannedBy", { name: ban.banned_by_name })
                    : t("bans.bannedByDeleted")}
                </span>
                {ban.reason ? (
                  <span className="settings-hint server-settings-ban-reason">
                    {t("bans.reason", { reason: ban.reason })}
                  </span>
                ) : null}
              </div>
              <Button
                size="sm"
                onClick={async () => {
                  if (
                    await confirmAction({
                      title: t("bans.unbanTitle", { name: ban.name }),
                      message: t("bans.unbanMessage"),
                      confirmLabel: t("bans.unban"),
                      tone: "neutral",
                    })
                  )
                    unban.mutate(ban.user_id);
                }}
              >
                {t("bans.unban")}
              </Button>
            </li>
          ))}
        </ul>
      )}
    </Section>
  );
}

/** "Alle aktiven Einladungslinks widerrufen", after a question, and how
 * many it revoked. */
function RevokeAllInvites({ serverId }: { serverId: string }) {
  const t = useT(serverSettings);
  const revokeAll = useRevokeAllInvites(serverId);
  const status = useInlineStatus();
  const revoke = async () => {
    if (
      !(await confirmAction({
        title: t("bans.revokeInvitesTitle"),
        message: t("bans.revokeInvitesMessage"),
        confirmLabel: t("bans.revokeInvitesConfirm"),
      }))
    )
      return;
    status.clear();
    revokeAll.mutate(undefined, {
      onSuccess: (count) =>
        status.show({
          tone: count > 0 ? "success" : "neutral",
          message:
            count > 0
              ? t("bans.invitesRevoked", { count })
              : t("bans.noInvites"),
        }),
    });
  };
  return (
    <div className="settings-actions">
      <Button
        variant="danger-outline"
        pending={revokeAll.isPending}
        pendingLabel={t("bans.revokeInvites")}
        onClick={() => void revoke()}
      >
        {t("bans.revokeInvites")}
      </Button>
      <InlineStatus status={status.status} />
    </div>
  );
}

function DangerSection({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const navigate = useNavigate();
  const user = useSession((s) => s.user);
  const forget = useLastChannel((s) => s.forget);
  const remove = useDeleteServer();
  const leave = useLeaveServer();
  const [deleting, setDeleting] = useState(false);

  if (!user) return null;

  // Optimistic: the server is already gone from the rail, and what its
  // forms hold with it.
  const go = () => {
    forget(user.id, server.id);
    void navigate({ to: "/", replace: true, ignoreBlocker: true });
  };

  const onLeave = async () => {
    if (
      !(await confirmAction({
        title: t("danger.leaveTitle", { name: server.name }),
        confirmLabel: t("danger.leaveConfirm"),
      }))
    )
      return;
    leave.mutate(server.id);
    go();
  };

  // The owner's rows each say what they do; the deletion sentence is the
  // hint of Server löschen, not of the section above Server übergeben.
  if (dangerRows(server).includes("transfer"))
    return (
      <Section id="gefahrenzone">
        <ul className="settings-action-list">
          <TransferRow server={server} />
          <ActionRow
            title={t("danger.delete")}
            hint={t("danger.ownerHint")}
            status={null}
            action={(describedBy) => (
              <Button
                size="sm"
                variant="danger-outline"
                aria-describedby={describedBy}
                onClick={() => setDeleting(true)}
              >
                {t("danger.delete")}
              </Button>
            )}
          >
            <DeleteServerDialog
              name={server.name}
              open={deleting}
              onClose={() => setDeleting(false)}
              onDelete={() => {
                remove.mutate(server.id);
                go();
              }}
            />
          </ActionRow>
        </ul>
      </Section>
    );

  return (
    <Section id="gefahrenzone" hint={t("danger.memberHint")}>
      <div className="settings-actions">
        <Button variant="danger-outline" onClick={() => void onLeave()}>
          {t("danger.leave")}
        </Button>
      </div>
    </Section>
  );
}

/** "Server übergeben", above "Server löschen" (#519). */
function TransferRow({ server }: { server: ServerDetail }) {
  const t = useT(serverSettings);
  const [open, setOpen] = useState(false);
  const none = transferCandidates(server).length === 0;
  return (
    <ActionRow
      title={t("transfer.title")}
      hint={none ? t("transfer.noMember") : t("transfer.hint")}
      status={null}
      action={(describedBy) => (
        <Button
          size="sm"
          aria-describedby={describedBy}
          disabled={none}
          onClick={() => setOpen(true)}
        >
          {t("transfer.open")}
        </Button>
      )}
    >
      <TransferDialog
        server={server}
        open={open}
        onClose={() => setOpen(false)}
      />
    </ActionRow>
  );
}
