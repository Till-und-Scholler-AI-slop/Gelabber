import { useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useRef, useState, type RefObject } from "react";
import { createPortal } from "react-dom";

import { useAccounts, type Account } from "../auth/accounts.ts";
import { addAccount, useSession } from "../auth/session.ts";
import type { User } from "../auth/types.ts";
import { openSaved } from "../bookmarks/dialogStore.ts";
import { useMarks } from "../bookmarks/queries.ts";
import { dueCount } from "../bookmarks/times.ts";
import { openFeedbackDialog } from "../feedback/dialogStore.ts";
import { useFeedbackStatus } from "../feedback/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { useCurrentLocale } from "../i18n/locale.ts";
import { DEFAULT_OPERATOR_PAGE } from "../operator/areas.ts";
import { useOperatorOverview } from "../operator/queries.ts";
import { useSettingsEntry } from "../pages/lastSettingsArea.ts";
import {
  modeAt,
  ownShown,
  setPresenceMode,
  usePresenceMode,
  type PresenceMode,
} from "../presence/mode.ts";
import { statusLine, untilLabel } from "../profile/status.ts";
import { helpUrl } from "../public/urls.ts";
import { useInstallation } from "../pwa/install.ts";
import { openScheduled } from "../scheduled/dialogStore.ts";
import { useScheduled } from "../scheduled/queries.ts";
import { usePresenceStore } from "../ws/live.ts";
import { accountEntries } from "./accountEntries.ts";
import {
  closeAccountMenu,
  toggleAccountMenu,
  useAccountMenu,
  useAccountPanel,
} from "./accountMenu.ts";
import { Avatar } from "./Avatar.tsx";
import { BookmarkIcon, GearIcon } from "./Icons.tsx";
import { logOut, logOutAll, switchTo } from "./logout.tsx";
import { PresenceAvatar } from "./PresenceAvatar.tsx";
import { mayReload } from "./reload.ts";
import { RowMenu } from "./RowMenu.tsx";
import { openShortcutSheet } from "./shortcutSheetOpen.ts";
import { StatusDialog } from "./StatusDialog.tsx";
import { notifyError } from "./toasts.ts";
import { useMediaQuery } from "./useMediaQuery.ts";
import { ownPresence, panelSubtitle, presenceLine } from "./userPresence.ts";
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
  const entry = useSettingsEntry();
  if (!user) return null;

  return (
    <div className="user-dock">
      <footer className="user-panel">
        <button
          ref={profileButton}
          type="button"
          className="user-panel-profile"
          aria-haspopup="menu"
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
        <AccountMenu
          user={user}
          mode={mode}
          anchor={profileButton}
          feedback={feedback}
          unread={unread}
          waiting={waiting}
          schedules={schedules}
        />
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
        <Link
          to="/settings/$area"
          params={{ area: entry }}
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

/** The account menu (GEL-919): who you are, then `accountEntries`. */
function AccountMenu({
  user,
  mode,
  anchor,
  feedback,
  unread,
  waiting,
  schedules,
}: {
  user: User;
  mode: PresenceMode;
  anchor: RefObject<HTMLButtonElement | null>;
  feedback: boolean;
  unread: boolean;
  waiting: number;
  schedules: boolean;
}) {
  const t = useT(shell);
  const open = useAccountMenu((state) => state.open);
  const operator = useSession((state) => state.operator);
  const standalone = useInstallation((state) => state.standalone);
  const desktop = useInstallation((state) => state.desktop);
  const ends = usePresenceMode((state) => state.until);
  const accounts = useAccounts({ enabled: open }).data;
  const locale = useCurrentLocale();
  const touchOnly = useMediaQuery("(hover: none) and (pointer: coarse)");
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  // `null` until it was first asked for.
  const [status, setStatus] = useState<boolean | null>(null);

  // The avatar holds the focus, so a dialog hands it back there.
  const dialog = (show: () => void) => () => {
    anchor.current?.focus({ preventScroll: true });
    show();
  };
  const signedOut = (done: boolean) => {
    if (done) void navigate({ to: "/login" });
  };
  const choose = async (account: Account) => {
    if (account.current) return;
    try {
      // What the tab showed belongs to the other account.
      if (await switchTo(account.id)) void navigate({ to: "/" });
    } catch (error) {
      void queryClient.invalidateQueries({ queryKey: ["auth", "accounts"] });
      notifyError(error, t("accounts.notSwitched"), t("accounts.gone"));
    }
  };
  const add = async () => {
    try {
      await addAccount();
      void navigate({ to: "/login" });
    } catch (error) {
      notifyError(error);
    }
  };
  const line = statusLine(user);

  return (
    <>
      <RowMenu
        open={open}
        onClose={closeAccountMenu}
        anchor={anchor}
        label={t("userPanel.menuLabel")}
        placement="top-start"
        intro={
          <div className="user-account-head">
            <Avatar
              id={user.id}
              name={user.name}
              url={user.avatar_url}
              decorative
            />
            <span>
              <strong>{user.name}</strong>
              <span>{line || `@${user.username}`}</span>
            </span>
          </div>
        }
        entries={accountEntries(
          {
            mode,
            until:
              mode !== "auto" && ends ? untilLabel(ends, new Date()) : null,
            schedules,
            feedback,
            reply: unread,
            waiting: operator ? waiting : null,
            keyboard: !touchOnly,
            desktop: desktop !== null,
            standalone,
            accounts: accounts?.accounts ?? [],
            full: accounts ? accounts.accounts.length >= accounts.max : false,
          },
          {
            setStatus: dialog(() => setStatus(true)),
            setMode: (next, duration) =>
              void setPresenceMode(next, duration).catch((error: unknown) =>
                notifyError(error, t("presenceMode.notSaved")),
              ),
            openProfile: () =>
              void navigate({
                to: "/settings/$area",
                params: { area: "profile" },
              }),
            openScheduled: dialog(openScheduled),
            openOperator: () =>
              void navigate({
                to: "/operator/$page",
                params: { page: DEFAULT_OPERATOR_PAGE },
              }),
            openShortcuts: dialog(openShortcutSheet),
            openHelp: () =>
              void window.open(helpUrl(locale), "_blank", "noopener"),
            openFeedback: dialog(openFeedbackDialog),
            openDesktopApp: () =>
              void navigate({ to: "/settings/$area", params: { area: "app" } }),
            reload: () =>
              void mayReload().then((may) => {
                if (may) window.location.reload();
              }),
            choose: (account) => void choose(account),
            addAccount: () => void add(),
            signOut: () => void logOut().then(signedOut),
            signOutAll: () => void logOutAll().then(signedOut),
          },
        )}
      />
      {status === null
        ? null
        : createPortal(
            <StatusDialog
              user={user}
              open={status}
              onClose={() => setStatus(false)}
            />,
            document.body,
          )}
    </>
  );
}
