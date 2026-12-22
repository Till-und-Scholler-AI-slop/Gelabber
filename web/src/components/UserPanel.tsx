import { Link, useNavigate } from "@tanstack/react-router";
import { useRef, useState, type FormEvent } from "react";

import { ApiError } from "../api/client.ts";
import {
  editedProfileFields,
  fieldMessage,
  fieldMessages,
  validateCardForm,
  withProfileEdit,
  type ProfileEdits,
} from "../auth/rules.ts";
import {
  claimProfileWrite,
  updateProfile,
  useProfileWrites,
  useSession,
} from "../auth/session.ts";
import { useSeveralAccounts } from "../auth/accounts.ts";
import type { User } from "../auth/types.ts";
import { usePresenceStore } from "../ws/live.ts";
import {
  modeAt,
  ownShown,
  usePresenceMode,
  type OwnPresence,
} from "../presence/mode.ts";
import { moveInAccount } from "./accountKeys.ts";
import {
  closeAccountMenu,
  toggleAccountMenu,
  useAccountMenu,
  useAccountPanel,
} from "./accountMenu.ts";
import { BookmarkIcon, GearIcon } from "./Icons.tsx";
import { AccountSwitcher } from "./AccountSwitcher.tsx";
import { logOut, logOutAll } from "./logout.tsx";
import { PresenceAvatar } from "./PresenceAvatar.tsx";
import { PresenceModeMenu } from "./PresenceModeMenu.tsx";
import { StatusEditor, type StatusErrors } from "./StatusEditor.tsx";
import { Button } from "./ui/Button.tsx";
import { InlineStatus } from "./ui/InlineStatus.tsx";
import { openShortcutSheet } from "./shortcutSheetOpen.ts";
import { Popover } from "./ui/Popover.tsx";
import { useMediaQuery } from "./useMediaQuery.ts";
import { useInlineStatus } from "./ui/useInlineStatus.ts";
import { statusLine, statusPatch } from "../profile/status.ts";
import { ownPresence, panelSubtitle, presenceLine } from "./userPresence.ts";
import { useT } from "../i18n/catalog.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { helpUrl } from "../public/urls.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { common } from "../i18n/catalogs/common.ts";
import { DEFAULT_OPERATOR_PAGE } from "../operator/areas.ts";
import { useOperatorOverview } from "../operator/queries.ts";
import { openFeedbackDialog } from "../feedback/dialogStore.ts";
import { useInstallation } from "../pwa/install.ts";
import { mayReload } from "./reload.ts";
import { useFeedbackStatus } from "../feedback/queries.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { openSaved } from "../bookmarks/dialogStore.ts";
import { useMarks } from "../bookmarks/queries.ts";
import { dueCount } from "../bookmarks/times.ts";
import { openScheduled } from "../scheduled/dialogStore.ts";
import { useScheduled } from "../scheduled/queries.ts";
import "../feedback/feedback.css";
import "./shell.css";

export function UserPanel({ contextId }: { contextId?: string }) {
  const t = useT(shell);
  const tChat = useT(chat);
  const user = useSession((state) => state.user);
  const reported = usePresenceStore((state) =>
    user ? ownPresence(state.byServer, user.id, contextId) : "o",
  );
  // The mode you chose wins (#590): invisible shows as such, not offline.
  const mode = usePresenceMode((state) => modeAt(state));
  const presence = ownShown(mode, reported);
  // "Nicht stören bis 18:30" while a mode with an end lasts.
  const line = usePresenceMode((state) => presenceLine(presence, state));
  const profileButton = useRef<HTMLButtonElement>(null);
  // Shared, not this panel's own: it stays open when a loaded sidebar's
  // panel takes this one's place (accountMenu.ts).
  const open = useAccountMenu((state) => state.open);
  useAccountPanel();
  const feedbackStatus = useFeedbackStatus().data;
  const feedback = feedbackStatus?.enabled === true;
  const unread = feedback && feedbackStatus.unread > 0;
  const waiting = useOperatorWaiting();
  const schedules = Boolean(useScheduled().data);
  // Messages saved for later (GEL-120), with a dot while a reminder is due.
  const marks = useMarks().data;
  const due = dueCount(marks);
  if (!user) return null;

  return (
    <div className="user-dock">
      <footer className="user-panel">
        <button
          ref={profileButton}
          type="button"
          className="user-panel-profile"
          aria-haspopup="dialog"
          aria-expanded={open}
          onClick={toggleAccountMenu}
        >
          {/* The subtitle names the presence; the avatar adds nothing to the
              button's name, which starts with the person's name. */}
          <span className="user-panel-avatar" aria-hidden="true">
            <PresenceAvatar
              id={user.id}
              name={user.name}
              url={user.avatar_url}
              status={presence}
              size="md"
              decoration={user.avatar_decoration}
              accent={user.accent_color}
            />
            {unread || waiting > 0 ? (
              <span className="unread-dot" aria-hidden="true" />
            ) : null}
          </span>
          <span>
            <strong>{user.name}</strong>
            <small>{panelSubtitle(line, statusLine(user))}</small>
            {unread ? (
              <span className="sr-only">
                {", "}
                {t("userPanel.feedbackUnread")}
              </span>
            ) : null}
            {waiting > 0 ? (
              <span className="sr-only">
                {", "}
                {t("userPanel.operatorWaiting", { count: waiting })}
              </span>
            ) : null}
          </span>
        </button>
        <Popover
          open={open}
          onClose={closeAccountMenu}
          anchor={profileButton}
          label={t("userPanel.accountLabel")}
          placement="top-start"
          className="user-account-popover"
        >
          <div className="user-account" onKeyDown={moveInAccount}>
            <StatusCard user={user} presence={presence} line={line} />
            <AccountMenu
              feedback={feedback}
              unread={unread}
              waiting={waiting}
              onDone={closeAccountMenu}
              schedules={schedules}
              onDialog={(open) => {
                // The popover closes first, and the avatar holds the focus,
                // so the dialog hands it back there when it closes.
                closeAccountMenu();
                profileButton.current?.focus({ preventScroll: true });
                open();
              }}
            />
          </div>
        </Popover>
        {marks ? (
          <button
            type="button"
            className="shell-icon-button user-panel-saved"
            aria-haspopup="dialog"
            aria-label={
              due > 0
                ? tChat("bookmarks.titleDue", { count: due })
                : tChat("bookmarks.title")
            }
            title={tChat("bookmarks.title")}
            onClick={openSaved}
          >
            <BookmarkIcon size={21} />
            {due > 0 ? (
              <span className="unread-dot" aria-hidden="true" />
            ) : null}
          </button>
        ) : null}
        {/* Always Settings, in a call too: the call's own settings are in
            the voice room and in Settings → Audio (#570). */}
        <Link
          to="/settings/$area"
          params={{ area: "appearance" }}
          className="shell-icon-button"
          aria-label={t("userPanel.settings")}
          title={t("userPanel.settings")}
        >
          <GearIcon size={21} />
        </Link>
      </footer>
    </div>
  );
}

/** Open reports and feedback entries, for an operator; 0 for anyone else. */
function useOperatorWaiting(): number {
  const operator = useSession((state) => state.operator);
  const overview = useOperatorOverview().data;
  return operator && overview
    ? overview.open_reports + overview.open_feedback
    : 0;
}

/** The account's entries under the status card: the presence modes
 * (#590), then profile, scheduled messages, feedback, the desktop app on
 * Windows and Linux, operator, then the accounts signed in here (GEL-281) and signing out,
 * each after a line. `waiting`: what is open in Betrieb. */
export function AccountMenu({
  feedback,
  unread,
  waiting,
  schedules,
  onDone,
  onDialog,
}: {
  feedback: boolean;
  unread: boolean;
  waiting: number;
  /** The server schedules messages (GEL-96). */
  schedules: boolean;
  onDone: () => void;
  /** Runs `open` once the menu is out of the way. */
  onDialog: (open: () => void) => void;
}) {
  const t = useT(shell);
  const tChat = useT(chat);
  const operator = useSession((state) => state.operator);
  const standalone = useInstallation((state) => state.standalone);
  const desktop = useInstallation((state) => state.desktop);
  const several = useSeveralAccounts();
  const locale = useCurrentLocale();
  const touchOnly = useMediaQuery("(hover: none) and (pointer: coarse)");
  const navigate = useNavigate();
  return (
    <div
      role="menu"
      aria-label={t("userPanel.menuLabel")}
      className="user-account-menu"
    >
      <PresenceModeMenu onDone={onDone} />
      <hr className="shell-menu-separator" />
      <Link
        to="/settings/$area"
        params={{ area: "profile" }}
        role="menuitem"
        className="shell-menu-item"
        onClick={onDone}
      >
        {t("userPanel.editProfile")}
      </Link>
      {schedules ? (
        <button
          type="button"
          role="menuitem"
          className="shell-menu-item"
          onClick={() => onDialog(openScheduled)}
        >
          {tChat("schedule.title")}
        </button>
      ) : null}
      {feedback ? (
        <button
          type="button"
          role="menuitem"
          className="shell-menu-item"
          onClick={() => onDialog(openFeedbackDialog)}
        >
          {t("userPanel.feedback")}
          {unread ? (
            <>
              <span className="sr-only">
                {", "}
                {t("userPanel.feedbackUnread")}
              </span>
              <span className="unread-dot" aria-hidden="true" />
            </>
          ) : null}
        </button>
      ) : null}
      {touchOnly ? null : (
        <button
          type="button"
          role="menuitem"
          className="shell-menu-item"
          onClick={() => onDialog(openShortcutSheet)}
        >
          {t("shortcuts.title")}
        </button>
      )}
      <a
        href={helpUrl(locale)}
        target="_blank"
        rel="noopener"
        role="menuitem"
        className="shell-menu-item"
        onClick={onDone}
      >
        {t("userPanel.help")}
      </a>
      {desktop ? (
        <Link
          to="/settings/$area"
          params={{ area: "app" }}
          role="menuitem"
          className="shell-menu-item"
          onClick={onDone}
        >
          {t("userPanel.desktopApp")}
        </Link>
      ) : null}
      {operator ? (
        <Link
          to="/operator/$page"
          params={{ page: DEFAULT_OPERATOR_PAGE }}
          role="menuitem"
          className="shell-menu-item"
          onClick={onDone}
        >
          {waiting > 0 ? (
            <>
              {t("userPanel.operatorOpen", { count: waiting })}
              <span className="unread-dot" aria-hidden="true" />
            </>
          ) : (
            t("userPanel.operator")
          )}
        </Link>
      ) : null}
      {standalone ? (
        // The installed app has no browser menu and no pull-to-refresh.
        <button
          type="button"
          role="menuitem"
          className="shell-menu-item"
          onClick={async () => {
            onDone();
            if (await mayReload()) window.location.reload();
          }}
        >
          {t("userPanel.reload")}
        </button>
      ) : null}
      <hr className="shell-menu-separator" />
      <AccountSwitcher onDone={onDone} />
      <hr className="shell-menu-separator" />
      <button
        type="button"
        role="menuitem"
        className="shell-menu-item is-danger"
        onClick={async () => {
          onDone();
          if (await logOut()) void navigate({ to: "/login" });
        }}
      >
        {t("userPanel.signOut")}
      </button>
      {several ? (
        <button
          type="button"
          role="menuitem"
          className="shell-menu-item is-danger"
          onClick={async () => {
            onDone();
            if (await logOutAll()) void navigate({ to: "/login" });
          }}
        >
          {t("accounts.signOutAll")}
        </button>
      ) : null}
    </div>
  );
}

/** The popover's top: who you are right now, and the status to edit. */
function StatusCard({
  user,
  presence,
  line,
}: {
  user: User;
  presence: OwnPresence;
  line: string;
}) {
  const t = useT(shell);
  const tc = useT(common);
  // Until it is edited the card shows the saved status as it is now.
  const [edits, setEdits] = useState<ProfileEdits>({});
  const draft = editedProfileFields(user, edits).status;
  const [errors, setErrors] = useState<StatusErrors>({});
  const [saving, setSaving] = useState(false);
  const status = useInlineStatus();
  const busy = useProfileWrites((state) => state.pending > 0);
  const changed = Object.keys(statusPatch(draft, user)).length > 0;

  const onSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    // As of now: the saved status may have ended since the last render.
    const now = new Date();
    const fields = editedProfileFields(user, edits, now);
    const patch = statusPatch(fields.status, user, now);
    if (Object.keys(patch).length === 0) return;
    const code = validateCardForm(fields).status_text;
    if (code) {
      setErrors({ status_text: fieldMessage("status_text", code) });
      return;
    }
    // One profile write at a time, like the profile forms.
    const release = claimProfileWrite();
    if (!release) return;
    setErrors({});
    setSaving(true);
    try {
      // "Heute" and the lengths count from now, not from opening the menu.
      await updateProfile(patch);
      setEdits({});
      status.show({ tone: "success", message: tc("saved") });
    } catch (error) {
      if (error instanceof ApiError && Object.keys(error.fields).length > 0)
        setErrors(fieldMessages(error.fields));
      else status.show({ tone: "error", message: tc("notSaved") });
    } finally {
      release();
      setSaving(false);
    }
  };

  return (
    <div className="user-status-card">
      <div className="user-status-card__who">
        <PresenceAvatar
          id={user.id}
          name={user.name}
          url={user.avatar_url}
          status={presence}
          size="md"
          decoration={user.avatar_decoration}
          accent={user.accent_color}
        />
        <span>
          <strong>{user.name}</strong>
          <small>{line}</small>
        </span>
      </div>
      <form className="user-status-card__form" onSubmit={onSubmit} noValidate>
        <StatusEditor
          id="user-status-text"
          label={t("userPanel.status")}
          value={draft}
          onChange={(next) => {
            setEdits((current) =>
              withProfileEdit(current, "status", next, user),
            );
            setErrors({});
          }}
          savedUntil={user.status_until}
          errors={errors}
          autoFocus
          action={
            <Button
              type="submit"
              size="sm"
              disabled={!changed || (busy && !saving)}
              pending={saving}
              pendingLabel={t("userPanel.saving")}
            >
              {tc("save")}
            </Button>
          }
        />
        <InlineStatus status={status.status} />
      </form>
    </div>
  );
}
