// The accounts signed in on this browser (GEL-281): `GET /api/auth/accounts`
// and which accounts keep their drafts and unsent messages here. Switching,
// adding and signing out of all of them change the session, so they live
// in session.ts.

import { useQuery } from "@tanstack/react-query";

import { api } from "../api/client.ts";
import { forgetEndedAccounts } from "../saved/sync.ts";
import { keepAccountsHere } from "./accountsHere.ts";
import { useSession } from "./store.ts";

/** One signed-in account of this browser, as the switcher shows it. */
export type Account = {
  id: string;
  name: string;
  username: string;
  avatar_url: string | null;
  avatar_decoration: string | null;
  accent_color: string | null;
  /** The account in use. */
  current: boolean;
  /** Gets the push notifications on this device. */
  push: boolean;
};

export type Accounts = {
  /** The account in use first, then the waiting ones. */
  accounts: Account[];
  /** How many accounts one browser keeps: 5. */
  max: number;
};

/** The browser's signed-in accounts; signed out, only the waiting ones. */
export async function listAccounts(signal?: AbortSignal): Promise<Accounts> {
  const body = await api<Accounts>("/auth/accounts", signal ? { signal } : {});
  keepAccountsHere(body.accounts.map((account) => account.id));
  void forgetEndedAccounts();
  return body;
}

export function accountsKey(userId: string | null) {
  return ["auth", "accounts", userId ?? ""] as const;
}

/** The switcher's list, asked again whenever the account in use changes. */
export function useAccounts({ enabled = true } = {}) {
  const userId = useSession((state) => state.user?.id ?? null);
  return useQuery({
    queryKey: accountsKey(userId),
    queryFn: ({ signal }) => listAccounts(signal),
    staleTime: 0,
    enabled,
  });
}

/** Whether more than one account is signed in here: then the account menu
 * offers "Von allen Konten abmelden" too. */
export function useSeveralAccounts(): boolean {
  return (useAccounts().data?.accounts.length ?? 0) > 1;
}
