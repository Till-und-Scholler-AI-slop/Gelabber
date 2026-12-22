// What an operator can do to an account on the Konten page: write to it,
// directly or officially (GEL-191), disable it (a dialog with a reason and an optional end, GEL-176) or
// enable it again, delete it (GEL-179), and for an address that was never
// confirmed, mail a new link or mark it confirmed (GEL-40), and turn off
// the authenticator app its owner lost (GEL-258). An operator's
// account can be neither disabled nor deleted here: who is one is set by
// the deployment. The menus are data, so tests can choose their entries.

import { useState } from "react";

import { useSession } from "../auth/store.ts";
import type { MenuEntry } from "../components/rowMenuEntries.ts";
import { notify } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { useMessagePerson } from "../dms/useMessagePerson.ts";
import { operator } from "../i18n/catalogs/operator.ts";
import {
  SendOfficialMessageDialog,
  SentOfficialMessagesDialog,
} from "./OfficialMessageDialogs.tsx";
import { DeleteAccountDialog, type DeleteTarget } from "./OwnershipDialogs.tsx";
import * as remote from "./api.ts";
import { ReasonDialog, type ReasonRequest } from "./parts.tsx";
import { useOperatorOverview, useOperatorRefresh } from "./queries.ts";
import { askThenRun, measureFields, measureInput } from "./serverActions.tsx";
import type { Account, Person } from "./types.ts";

export type AccountTarget = Pick<
  Account,
  | "id"
  | "name"
  | "email"
  | "status"
  | "operator"
  | "email_verified"
  | "two_factor"
>;

export type AccountHandlers = {
  /** Absent for your own account. */
  message?: () => void;
  /** An official message in the app (GEL-191); absent for your own
   * account. */
  official?: () => void;
  disable: () => void;
  enable: () => void;
  /** Absent while the instance sends no mail. */
  resend?: () => void;
  confirm: () => void;
  /** Absent for your own account. */
  twoFactorOff?: () => void;
  /** Absent for your own account. */
  remove?: () => void;
};

/**
 * A row's menu. Any other account can be written to, directly or
 * officially (GEL-191). An unconfirmed address that is not disabled can get a new
 * link, and be marked confirmed unless it is a pending registration. An
 * authenticator app can be turned off. A
 * disabled account can be enabled; any other can be disabled unless it is
 * an operator's. Any account but an operator's can be deleted. Empty when
 * nothing applies.
 */
export function accountMenuEntries(
  account: Pick<
    AccountTarget,
    "status" | "operator" | "email_verified" | "two_factor"
  >,
  on: AccountHandlers,
): MenuEntry[] {
  const entries: MenuEntry[] = [];
  if (on.message)
    entries.push({
      kind: "item",
      label: translate(operator, "accounts.menu.message"),
      onSelect: on.message,
    });
  if (on.official)
    entries.push({
      kind: "item",
      label: translate(operator, "accounts.menu.official"),
      onSelect: on.official,
    });
  const help: MenuEntry[] = [];
  if (!account.email_verified && account.status !== "disabled") {
    if (on.resend)
      help.push({
        kind: "item",
        label: translate(operator, "accounts.menu.resend"),
        onSelect: on.resend,
      });
    // Anyone who registers a pending address replaces its password, so
    // nobody can vouch for it; its owner gets a new link instead.
    if (account.status !== "pending")
      help.push({
        kind: "item",
        label: translate(operator, "accounts.menu.confirm"),
        onSelect: on.confirm,
      });
  }
  if (account.two_factor && on.twoFactorOff)
    help.push({
      kind: "item",
      label: translate(operator, "accounts.menu.twoFactorOff"),
      onSelect: on.twoFactorOff,
    });
  if (help.length > 0 && entries.length > 0)
    entries.push({ kind: "separator" });
  entries.push(...help);
  const change: MenuEntry | null =
    account.status === "disabled"
      ? {
          kind: "item",
          label: translate(operator, "accounts.menu.enable"),
          onSelect: on.enable,
        }
      : account.operator
        ? null
        : {
            kind: "item",
            label: translate(operator, "accounts.menu.disable"),
            danger: true,
            onSelect: on.disable,
          };
  const remove: MenuEntry | null =
    on.remove && !account.operator
      ? {
          kind: "item",
          label: translate(operator, "accounts.menu.delete"),
          danger: true,
          onSelect: on.remove,
        }
      : null;
  const lasting = [change, remove].filter((entry) => entry !== null);
  if (lasting.length > 0) {
    if (entries.length > 0) entries.push({ kind: "separator" });
    entries.push(...lasting);
  }
  return entries;
}

/** The dialog that disables an account. */
export function disableRequest(
  account: AccountTarget,
  refresh: () => void,
): ReasonRequest {
  const name = account.name;
  return {
    title: translate(operator, "dialogs.disableTitle", { name }),
    message: translate(operator, "dialogs.disableMessage"),
    ...measureFields(),
    confirmLabel: translate(operator, "accounts.menu.disable"),
    danger: true,
    submit: async (reason, until, message) => {
      try {
        await remote.disableAccount(
          account.id,
          measureInput(reason, until, message),
        );
      } finally {
        refresh();
      }
      notify(translate(operator, "toasts.disabled", { name }));
    },
  };
}

export function enableAccount(account: AccountTarget, refresh: () => void) {
  const name = account.name;
  return askThenRun({
    title: translate(operator, "dialogs.enableTitle", { name }),
    message: translate(operator, "dialogs.enableMessage"),
    confirmLabel: translate(operator, "accounts.menu.enable"),
    tone: "neutral",
    run: () => remote.enableAccount(account.id),
    done: translate(operator, "toasts.enabled", { name }),
    failed: translate(operator, "toasts.enableFailed"),
    gone: translate(operator, "toasts.accountGone"),
    refresh,
  });
}

export function resendConfirmation(
  account: AccountTarget,
  refresh: () => void,
) {
  const name = account.name;
  return askThenRun({
    title: translate(operator, "dialogs.resendTitle", { name }),
    message: translate(operator, "dialogs.resendMessage"),
    confirmLabel: translate(operator, "accounts.menu.resend"),
    tone: "neutral",
    run: () => remote.resendConfirmation(account.id),
    done: translate(operator, "toasts.resent", { name }),
    failed: translate(operator, "toasts.resendFailed"),
    gone: translate(operator, "toasts.accountGone"),
    refresh,
  });
}

/** Vouches for whoever chose the password, so the question says so. */
export function confirmAddress(account: AccountTarget, refresh: () => void) {
  const name = account.name;
  return askThenRun({
    title: translate(operator, "dialogs.confirmTitle", { name }),
    message: translate(operator, "dialogs.confirmMessage"),
    confirmLabel: translate(operator, "accounts.menu.confirm"),
    tone: "neutral",
    run: () => remote.confirmAccount(account.id),
    done: translate(operator, "toasts.confirmed", { name }),
    failed: translate(operator, "toasts.confirmFailed"),
    gone: translate(operator, "toasts.accountGone"),
    refresh,
  });
}

export function turnOffTwoFactor(account: AccountTarget, refresh: () => void) {
  const name = account.name;
  return askThenRun({
    title: translate(operator, "dialogs.twoFactorOffTitle", { name }),
    message: translate(operator, "dialogs.twoFactorOffMessage", { name }),
    confirmLabel: translate(operator, "accounts.menu.twoFactorOff"),
    run: () => remote.turnOffTwoFactor(account.id),
    done: translate(operator, "toasts.twoFactorOff", { name }),
    failed: translate(operator, "toasts.twoFactorOffFailed"),
    gone: translate(operator, "toasts.accountGone"),
    refresh,
  });
}

/** The account actions of the page plus the dialog; render `dialog` once. */
export function useAccountActions() {
  const me = useSession((state) => state.user?.id);
  const refresh = useOperatorRefresh();
  const { message } = useMessagePerson();
  const mail = useOperatorOverview().data?.mail === true;
  const [request, setRequest] = useState<ReasonRequest | null>(null);
  const [deleting, setDeleting] = useState<DeleteTarget | null>(null);
  const [writing, setWriting] = useState<Person | null>(null);
  const [reading, setReading] = useState<Person | null>(null);
  const handlers = (account: AccountTarget): AccountHandlers => ({
    message: account.id !== me ? () => message(account.id) : undefined,
    official: account.id !== me ? () => setWriting(account) : undefined,
    disable: () => setRequest(disableRequest(account, refresh)),
    enable: () => void enableAccount(account, refresh),
    resend: mail ? () => void resendConfirmation(account, refresh) : undefined,
    confirm: () => void confirmAddress(account, refresh),
    twoFactorOff:
      account.id !== me
        ? () => void turnOffTwoFactor(account, refresh)
        : undefined,
    remove: account.id !== me ? () => setDeleting(account) : undefined,
  });
  return {
    handlers,
    /** The official messages sent to the account. */
    showSent: setReading,
    dialog: (
      <>
        <ReasonDialog request={request} onClose={() => setRequest(null)} />
        <SendOfficialMessageDialog
          account={writing}
          onClose={() => setWriting(null)}
          onSent={refresh}
        />
        <SentOfficialMessagesDialog
          account={reading}
          onClose={() => setReading(null)}
        />
        <DeleteAccountDialog
          account={deleting}
          onClose={() => setDeleting(null)}
        />
      </>
    ),
  };
}
