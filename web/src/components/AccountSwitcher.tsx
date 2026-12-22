// The accounts signed in on this browser (GEL-281): "Konto wechseln" in the
// account menu, with "Konto hinzufügen", and the waiting accounts on the
// sign-in page, to go back to without a password.

import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useId, useState } from "react";

import { useAccounts, type Account } from "../auth/accounts.ts";
import { addAccount, switchAccount } from "../auth/session.ts";
import { useT } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { Avatar } from "./Avatar.tsx";
import { switchTo } from "./logout.tsx";
import { notifyError } from "./toasts.ts";

/** Name, @username and, for the account that gets the pushes here, so. */
function AccountLabel({ account }: { account: Account }) {
  const t = useT(shell);
  return (
    <>
      <Avatar
        id={account.id}
        name={account.name}
        url={account.avatar_url}
        decorative
      />
      <span className="shell-menu-label">
        {account.name}
        <small>@{account.username}</small>
        {account.push ? <small>{t("accounts.push")}</small> : null}
      </span>
    </>
  );
}

/** "Konto wechseln": the signed-in accounts, the one in use checked, and
 * "Konto hinzufügen" until five are signed in. */
export function AccountSwitcher({ onDone }: { onDone: () => void }) {
  const t = useT(shell);
  const heading = useId();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const accounts = useAccounts().data;
  const full = accounts ? accounts.accounts.length >= accounts.max : false;

  const choose = async (account: Account) => {
    onDone();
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
    onDone();
    try {
      await addAccount();
      void navigate({ to: "/login" });
    } catch (error) {
      notifyError(error);
    }
  };

  return (
    <div role="group" aria-labelledby={heading}>
      <div id={heading} className="presence-mode__heading">
        {t("accounts.switch")}
      </div>
      {accounts?.accounts.map((account) => (
        <button
          key={account.id}
          type="button"
          role="menuitemradio"
          aria-checked={account.current}
          className="shell-menu-item account-switch"
          onClick={() => void choose(account)}
        >
          <AccountLabel account={account} />
        </button>
      ))}
      <button
        type="button"
        role="menuitem"
        className="shell-menu-item"
        disabled={full}
        onClick={() => void add()}
      >
        <span className="shell-menu-label">
          {t("accounts.add")}
          {full ? <small>{t("accounts.full")}</small> : null}
        </span>
      </button>
    </div>
  );
}

/** The sign-in page's list of the accounts still signed in here, each one
 * click away. Nothing while there is none. */
export function SignedInAccounts({ redirect }: { redirect?: string }) {
  const t = useT(shell);
  const heading = useId();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const accounts = useAccounts().data?.accounts ?? [];
  const [busy, setBusy] = useState<string | null>(null);
  if (accounts.length === 0) return null;

  const resume = async (account: Account) => {
    setBusy(account.id);
    try {
      await switchAccount(account.id);
      void navigate({ href: redirect ?? "/", replace: true });
    } catch (error) {
      void queryClient.invalidateQueries({ queryKey: ["auth", "accounts"] });
      notifyError(error, t("accounts.notSwitched"), t("accounts.gone"));
    } finally {
      setBusy(null);
    }
  };

  return (
    <section className="signed-in-accounts" aria-labelledby={heading}>
      <h2 id={heading}>{t("accounts.signedIn")}</h2>
      <ul>
        {accounts.map((account) => (
          <li key={account.id}>
            <button
              type="button"
              className="signed-in-accounts__item"
              aria-label={t("accounts.continueAs", { name: account.name })}
              disabled={busy !== null}
              onClick={() => void resume(account)}
            >
              <AccountLabel account={account} />
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
