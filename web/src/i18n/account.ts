// The account's language (users.locale) and time format (users.time_format,
// GEL-260) and the interface's: the session user brings them, `PUT
// /api/me/locale` changes them, and the `lc` and `tf` frames tell every
// other tab and device of the account.

import { useEffect } from "react";

import { api } from "../api/client.ts";
import { stampHolds, takeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import type { User } from "../auth/types.ts";
import { getGateway } from "../ws/client.ts";
import {
  currentLocale,
  currentTimeFormat,
  isLocale,
  isTimeFormat,
  setLocale,
  setTimeFormat,
  type Locale,
  type TimeFormat,
} from "./locale.ts";

/** What the account keeps in `field` and the interface shows. */
type Choice<T> = {
  field: "locale" | "time_format";
  is: (value: unknown) => value is T;
  current: () => T;
  show: (value: T) => void;
};

const LOCALE: Choice<Locale> = {
  field: "locale",
  is: isLocale,
  current: currentLocale,
  show: (locale) => setLocale(locale),
};

const TIME_FORMAT: Choice<TimeFormat> = {
  field: "time_format",
  is: isTimeFormat,
  current: currentTimeFormat,
  show: setTimeFormat,
};

/** Writes the choice into the signed-in user, while it is still them. */
function recordOnUser<T>(
  { field }: Choice<T>,
  value: T,
  userId?: string,
): void {
  const user = useSession.getState().user;
  if (!user || (userId !== undefined && user.id !== userId)) return;
  if (user[field] !== value)
    useSession.setState({ user: { ...user, [field]: value } });
}

function follow<T>(choice: Choice<T>, user: User | null, before: User | null) {
  const value = user?.[choice.field];
  if (!choice.is(value)) return;
  if (user?.id === before?.id && value === before?.[choice.field]) return;
  if (value !== choice.current()) choice.show(value);
}

/**
 * Shows the account's language and time format whenever the session user
 * changes to another account or another choice. Signing out keeps the last
 * ones. Returns the unsubscribe.
 */
export function followAccountLocale(): () => void {
  return useSession.subscribe(({ user }, { user: before }) => {
    follow(LOCALE, user, before);
    follow(TIME_FORMAT, user, before);
  });
}

/** One of them changed on another tab or device of this account. */
export function useAccountLocaleBridge(): void {
  const userId = useSession((state) => state.user?.id);
  useEffect(() => {
    if (!userId) return;
    const take = <T>(choice: Choice<T>, value: unknown) => {
      if (!choice.is(value)) return;
      choice.show(value);
      recordOnUser(choice, value, userId);
    };
    return getGateway().onAccount((frame) => {
      if (frame.op === "lc") take(LOCALE, frame.l);
      if (frame.op === "tf") take(TIME_FORMAT, frame.f);
    });
  }, [userId]);
}

/**
 * Makes the function that shows a choice at once and saves it with the
 * account. A failed save goes back to what the server last confirmed;
 * resolves whether it was saved.
 */
function saver<T>(choice: Choice<T>): (next: T) => Promise<boolean> {
  // Only the newest change speaks for the account: an older answer that
  // arrives late must not undo a newer choice.
  let latestChange = 0;
  let latestSettled = 0;
  // What the server confirmed for an older change while a newer one was
  // still in flight, so a failing newer change knows what is really saved.
  let savedMeanwhile: { userId?: string; value: T } | null = null;

  return async (next) => {
    const change = ++latestChange;
    const previous = choice.current();
    const stamp = takeStamp();
    choice.show(next);
    try {
      const saved = await api<Partial<Record<Choice<T>["field"], unknown>>>(
        "/me/locale",
        { method: "PUT", body: { [choice.field]: next } },
      );
      const value = saved[choice.field];
      const confirmed = stampHolds(stamp) && choice.is(value) ? value : null;
      if (change === latestChange) {
        latestSettled = change;
        savedMeanwhile = null;
        if (confirmed !== null) recordOnUser(choice, confirmed, stamp?.userId);
      } else if (confirmed !== null && latestSettled !== latestChange) {
        savedMeanwhile = { userId: stamp?.userId, value: confirmed };
      }
      return true;
    } catch {
      if (change !== latestChange) return false;
      latestSettled = change;
      const meanwhile =
        savedMeanwhile &&
        stampHolds(stamp) &&
        savedMeanwhile.userId === stamp.userId
          ? savedMeanwhile.value
          : null;
      savedMeanwhile = null;
      const kept = useSession.getState().user?.[choice.field];
      const confirmed = meanwhile ?? (choice.is(kept) ? kept : previous);
      // Only while nothing else chose another one meanwhile.
      if (choice.current() === next) choice.show(confirmed);
      if (meanwhile !== null && stampHolds(stamp))
        recordOnUser(choice, meanwhile, stamp.userId);
      return false;
    }
  };
}

export const changeAccountLocale = saver(LOCALE);
export const changeTimeFormat = saver(TIME_FORMAT);
