import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { InviteTerms } from "../servers/inviteTerms.ts";
import type { Invite } from "../servers/types.ts";
import {
  INVITE_TERMS_DELAY_MS,
  inviteSession,
  revokesSettled,
  trackRevoke,
} from "./inviteSession.ts";

const WEEK: InviteTerms = { expiry: "7d", uses: "unlimited", roles: [] };
const HOUR: InviteTerms = { ...WEEK, expiry: "1h" };
const DAY: InviteTerms = { ...WEEK, expiry: "24h" };

/** One of the caller's links from before, made for a week. */
const week = {
  code: "vonvorher222",
  server_id: "s1",
  created_by: "u1",
  created_at: "2026-12-01T10:00:00.000Z",
  expires_at: "2026-12-08T10:00:00.000Z",
  max_uses: null,
  uses: 0,
  creator_name: "Lena",
  creator_avatar_url: null,
  role_ids: [],
  admits_directly: false,
} satisfies Invite;

let n = 0;
function setup(own = vi.fn(() => Promise.resolve<Invite[]>([]))) {
  const answers: {
    resolve: (invite: Invite) => void;
    reject: (error: Error) => void;
  }[] = [];
  const create = vi.fn(
    () =>
      new Promise<Invite>((resolve, reject) =>
        answers.push({ resolve, reject }),
      ),
  );
  const invite = () => ({ code: `code-${++n}` }) as Invite;
  const revoke = vi.fn();
  const shown = vi.fn();
  const failed = vi.fn();
  const session = inviteSession({ own, create, revoke, shown, failed });
  /** The answer to the `i`th creation, once the session asked for it: the
   * first one waits for the lookup of the caller's own links. */
  const answer = async (i: number) => {
    await vi.waitFor(() => expect(answers.length).toBeGreaterThan(i));
    return answers[i]!;
  };
  return { session, own, create, answer, invite, revoke, shown, failed };
}

describe("an invite dialog's links", () => {
  beforeEach(() =>
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] }),
  );
  afterEach(() => vi.useRealTimers());

  it("revokes a link nobody copied when the dialog closes", async () => {
    const { session, answer, invite, revoke, shown } = setup();
    session.request(WEEK, false);
    const first = invite();
    (await answer(0)).resolve(first);
    await vi.waitFor(() => expect(shown).toHaveBeenCalledOnce());
    expect(revoke).not.toHaveBeenCalled();
    session.close();
    expect(revoke).toHaveBeenCalledWith(first.code);
  });

  it("keeps a link that was copied or shared", async () => {
    const { session, answer, invite, revoke, shown } = setup();
    session.request(WEEK, false);
    (await answer(0)).resolve(invite());
    await vi.waitFor(() => expect(shown).toHaveBeenCalled());
    session.handOut();
    session.close();
    expect(revoke).not.toHaveBeenCalled();
  });

  it("keeps a link that was copied where someone else shows it too", async () => {
    // The overview's first steps made it, the dialog over them copied it.
    const page = setup();
    page.session.request(WEEK, false);
    const link = { ...week, code: "zweimalgezeigt" };
    (await page.answer(0)).resolve(link);
    await vi.waitFor(() => expect(page.shown).toHaveBeenCalled());
    const dialog = setup(vi.fn(() => Promise.resolve<Invite[]>([link])));
    dialog.session.request(WEEK, false);
    await vi.waitFor(() => expect(dialog.shown).toHaveBeenCalled());
    dialog.session.handOut();
    dialog.session.close();
    page.session.close();
    expect(page.revoke).not.toHaveBeenCalled();
    expect(dialog.revoke).not.toHaveBeenCalled();
  });

  it("revokes a link that arrives after the dialog closed", async () => {
    const { session, answer, invite, revoke, shown } = setup();
    session.request(WEEK, false);
    const pending = await answer(0);
    session.close();
    const late = invite();
    pending.resolve(late);
    await vi.waitFor(() => expect(revoke).toHaveBeenCalledWith(late.code));
    expect(shown).not.toHaveBeenCalled();
  });

  it("makes one link for a run of chip changes", async () => {
    const { session, create, answer, invite, revoke, shown } = setup();
    session.request(WEEK, false);
    const first = invite();
    (await answer(0)).resolve(first);
    await vi.waitFor(() => expect(shown).toHaveBeenCalledOnce());
    session.request(DAY, true);
    session.request(HOUR, true);
    expect(create).toHaveBeenCalledOnce();
    vi.advanceTimersByTime(INVITE_TERMS_DELAY_MS);
    expect(create).toHaveBeenCalledTimes(2);
    expect(create).toHaveBeenLastCalledWith(HOUR);
    const second = invite();
    (await answer(1)).resolve(second);
    await vi.waitFor(() => expect(shown).toHaveBeenCalledTimes(2));
    expect(shown).toHaveBeenLastCalledWith(second, HOUR, true, true);
    expect(revoke).toHaveBeenCalledExactlyOnceWith(first.code);
  });

  it("drops a change still waiting when the dialog closes", () => {
    const { session, create } = setup();
    session.request(DAY, true);
    session.close();
    vi.advanceTimersByTime(INVITE_TERMS_DELAY_MS);
    expect(create).not.toHaveBeenCalled();
  });

  it("revokes a link overtaken by newer terms, and hands back the old terms on failure", async () => {
    const { session, answer, invite, revoke, shown, failed } = setup();
    session.request(WEEK, false);
    (await answer(0)).resolve(invite());
    await vi.waitFor(() => expect(shown).toHaveBeenCalledOnce());
    session.request(DAY, false);
    session.request(HOUR, false);
    const overtaken = invite();
    (await answer(1)).resolve(overtaken);
    await vi.waitFor(() => expect(revoke).toHaveBeenCalledWith(overtaken.code));
    (await answer(2)).reject(new Error("nope"));
    await vi.waitFor(() => expect(failed).toHaveBeenCalledWith(WEEK));
    expect(shown).toHaveBeenCalledOnce();
  });

  it("opens again after StrictMode's trial unmount", async () => {
    const { session, answer, invite, revoke, shown } = setup();
    session.request(WEEK, false);
    session.close();
    session.open();
    (await answer(0)).resolve(invite());
    await vi.waitFor(() => expect(shown).toHaveBeenCalledOnce());
    expect(revoke).not.toHaveBeenCalled();
  });

  it("makes no new link when the chips come back to the shown terms", async () => {
    const { session, create, answer, invite, revoke, shown } = setup();
    session.request(WEEK, false);
    (await answer(0)).resolve(invite());
    await vi.waitFor(() => expect(shown).toHaveBeenCalledOnce());
    session.request(DAY, true);
    session.request({ ...WEEK }, true);
    vi.advanceTimersByTime(INVITE_TERMS_DELAY_MS);
    expect(create).toHaveBeenCalledOnce();
    expect(revoke).not.toHaveBeenCalled();
  });

  it("drops a link on its way when the chips come back to the shown terms", async () => {
    const { session, create, answer, invite, revoke, shown } = setup();
    session.request(WEEK, false);
    (await answer(0)).resolve(invite());
    await vi.waitFor(() => expect(shown).toHaveBeenCalledOnce());
    session.request(DAY, false);
    session.request(WEEK, true);
    vi.advanceTimersByTime(INVITE_TERMS_DELAY_MS);
    expect(create).toHaveBeenCalledTimes(2);
    const unwanted = invite();
    (await answer(1)).resolve(unwanted);
    await vi.waitFor(() => expect(revoke).toHaveBeenCalledWith(unwanted.code));
    expect(shown).toHaveBeenCalledOnce();
  });
});

describe("an invite dialog's links from before", () => {
  it("shows an own link with the chips' terms and makes none", async () => {
    const { session, create, shown } = setup(
      vi.fn(() => Promise.resolve([week])),
    );
    session.request(WEEK, false);
    await vi.waitFor(() =>
      expect(shown).toHaveBeenCalledWith(week, WEEK, false, false),
    );
    expect(create).not.toHaveBeenCalled();
  });

  it("never revokes a link from before", async () => {
    const { session, answer, invite, revoke, shown } = setup(
      vi.fn(() => Promise.resolve([week])),
    );
    session.request(WEEK, false);
    await vi.waitFor(() => expect(shown).toHaveBeenCalledOnce());
    session.request(HOUR, false);
    const hour = invite();
    (await answer(0)).resolve(hour);
    await vi.waitFor(() => expect(shown).toHaveBeenCalledTimes(2));
    expect(revoke).not.toHaveBeenCalled();
    session.close();
    expect(revoke).toHaveBeenCalledExactlyOnceWith(hour.code);
  });

  it("makes a new link on request and keeps the one from before", async () => {
    const { session, create, answer, invite, revoke, shown } = setup(
      vi.fn(() => Promise.resolve([week])),
    );
    session.request(WEEK, false);
    await vi.waitFor(() => expect(shown).toHaveBeenCalledOnce());
    session.fresh(WEEK);
    expect(create).toHaveBeenCalledExactlyOnceWith(WEEK);
    const created = invite();
    (await answer(0)).resolve(created);
    await vi.waitFor(() =>
      expect(shown).toHaveBeenLastCalledWith(created, WEEK, true, true),
    );
    expect(revoke).not.toHaveBeenCalled();
    session.close();
    expect(revoke).toHaveBeenCalledExactlyOnceWith(created.code);
  });

  it("makes a link when the lookup fails", async () => {
    const { session, create } = setup(
      vi.fn(() => Promise.reject<Invite[]>(new Error("offline"))),
    );
    session.request(WEEK, false);
    await vi.waitFor(() =>
      expect(create).toHaveBeenCalledExactlyOnceWith(WEEK),
    );
  });

  it("asks for the own links once", async () => {
    const { session, own, create } = setup();
    session.request(WEEK, false);
    session.request(HOUR, false);
    session.request(DAY, false);
    await vi.waitFor(() => expect(create).toHaveBeenCalledExactlyOnceWith(DAY));
    expect(own).toHaveBeenCalledOnce();
  });

  it("shows nothing when the dialog closed during the lookup", async () => {
    let answerOwn: (list: Invite[]) => void = () => {};
    const lookup = new Promise<Invite[]>((resolve) => (answerOwn = resolve));
    const { session, create, shown } = setup(vi.fn(() => lookup));
    session.request(WEEK, false);
    session.close();
    answerOwn([]);
    // The session's two handlers on the lookup were chained before these
    // two waits, so both have run behind them.
    await lookup;
    await Promise.resolve();
    expect(shown).not.toHaveBeenCalled();
    expect(create).not.toHaveBeenCalled();
  });
});

describe("revokes on their way", () => {
  it("hold back the next lookup of that server until they are answered", async () => {
    let answer: () => void = () => {};
    trackRevoke("s1", new Promise<void>((resolve) => (answer = resolve)));
    const order: string[] = [];
    const other = revokesSettled("s2").then(() => order.push("s2"));
    const same = revokesSettled("s1").then(() => order.push("s1"));
    await other;
    expect(order).toEqual(["s2"]);
    answer();
    await same;
    expect(order).toEqual(["s2", "s1"]);
  });

  it("do not hold it back for good when the revoke fails", async () => {
    trackRevoke("s1", Promise.reject(new Error("offline")));
    await expect(revokesSettled("s1")).resolves.toBeUndefined();
  });
});
