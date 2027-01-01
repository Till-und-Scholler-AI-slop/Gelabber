// The links an invite dialog shows. As it opens it asks once for the
// caller's own links that still work and shows one made with the chips'
// terms; only when there is none is a link made. Changing the terms does the
// same, "Neuer Link" always makes one. A link this dialog made that nobody
// copied, shared or sent to a friend is revoked once it is replaced or the
// dialog closes, so no unseen working invite is left behind; a link from
// before may be in someone's chat already and is never revoked here.

import {
  ownLink,
  sameTerms,
  type InviteTerms,
} from "../servers/inviteTerms.ts";
import type { Invite } from "../servers/types.ts";

/** How long the terms rest before a link is made for them: arrowing through
 * the chips selects each one on the way. */
export const INVITE_TERMS_DELAY_MS = 400;

// Revokes a dialog sent that the server has not answered yet, per server.
const revoking = new Map<string, Set<Promise<unknown>>>();

/** Notes a revoke on its way; `done` settles with the server's answer. */
export function trackRevoke(serverId: string, done: Promise<unknown>): void {
  const pending = revoking.get(serverId) ?? new Set();
  revoking.set(serverId, pending);
  const settled = done.then(
    () => undefined,
    () => undefined,
  );
  pending.add(settled);
  void settled.then(() => {
    pending.delete(settled);
    if (pending.size === 0) revoking.delete(serverId);
  });
}

/** Resolves once every revoke noted for the server is answered. A dialog
 * opened right after another closed asks for the own links only then, or it
 * would show a link that is about to go. */
export async function revokesSettled(serverId: string): Promise<void> {
  for (;;) {
    const pending = revoking.get(serverId);
    if (!pending || pending.size === 0) return;
    await Promise.all(pending);
  }
}

// Links someone may hold, whoever showed them: the overview's first steps and
// the dialog over them can show the same one, and what is copied in one must
// outlive the other.
const taken = new Set<string>();

export type InviteSession = {
  /** A link with these terms, an own one from before if there is one: now,
   * or once the terms rested (`wait`). */
  request: (terms: InviteTerms, wait: boolean) => void;
  /** "Neuer Link": a new link with these terms, at once. */
  fresh: (terms: InviteTerms) => void;
  /** A copy, share or send of the link on screen started: someone may hold
   * it. */
  handOut: () => void;
  /** The dialog closed: an untaken link is revoked, one on its way too. */
  close: () => void;
  /** Mounted again (React StrictMode's trial unmount). */
  open: () => void;
};

export function inviteSession({
  own,
  create,
  revoke,
  shown,
  failed,
}: {
  /** The caller's valid links, newest first. Asked once, at the first
   * request; a rejection counts as none, so the dialog still makes one. */
  own: () => Promise<Invite[]>;
  create: (terms: InviteTerms) => Promise<Invite>;
  revoke: (code: string) => void;
  /** A link is on screen; `replaced` when an earlier one was, `made` when
   * this dialog created it (false: one from `own`). */
  shown: (
    invite: Invite,
    terms: InviteTerms,
    replaced: boolean,
    made: boolean,
  ) => void;
  /** The newest request failed; the terms of the link still shown. */
  failed: (shownTerms: InviteTerms | null) => void;
}): InviteSession {
  let current: { invite: Invite; terms: InviteTerms; made: boolean } | null =
    null;
  let closed = false;
  let latest = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let known: readonly Invite[] | null = null;
  let asking: Promise<readonly Invite[]> | null = null;

  const dropUnseen = (link: typeof current) => {
    if (link?.made && !taken.has(link.invite.code)) revoke(link.invite.code);
  };

  const put = (invite: Invite, terms: InviteTerms, made: boolean) => {
    const previous = current;
    current = { invite, terms, made };
    dropUnseen(previous);
    shown(invite, terms, previous !== null, made);
  };

  const make = (terms: InviteTerms) => {
    const request = ++latest;
    create(terms).then(
      (created) => {
        // Closed, or the terms changed again meanwhile: nobody saw it.
        if (closed || request !== latest) {
          revoke(created.code);
          return;
        }
        put(created, terms, true);
      },
      () => {
        if (!closed && request === latest) failed(current?.terms ?? null);
      },
    );
  };

  /** An own link with these terms, else a new one. */
  const want = (terms: InviteTerms) => {
    if (known) {
      const before = ownLink(known, terms);
      if (before) {
        // A link for other terms still on its way revokes itself.
        latest++;
        put(before, terms, false);
      } else make(terms);
      return;
    }
    const request = ++latest;
    asking ??= own().then(
      (list) => (known = list),
      () => (known = []),
    );
    void asking.then(() => {
      if (!closed && request === latest) want(terms);
    });
  };

  return {
    request(terms, wait) {
      clearTimeout(timer);
      // Back to the link on screen: it serves, and one still on its way for
      // other terms is revoked when it arrives.
      if (current && sameTerms(current.terms, terms)) {
        latest++;
        return;
      }
      if (wait) timer = setTimeout(() => want(terms), INVITE_TERMS_DELAY_MS);
      else want(terms);
    },
    fresh(terms) {
      clearTimeout(timer);
      make(terms);
    },
    handOut() {
      if (current) taken.add(current.invite.code);
    },
    close() {
      closed = true;
      clearTimeout(timer);
      dropUnseen(current);
      current = null;
    },
    open() {
      closed = false;
    },
  };
}
