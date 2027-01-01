// Polls (GEL-90): the reader's votes, the time left and the requests.

import { notifyManager, type QueryClient } from "@tanstack/react-query";
import { useSyncExternalStore } from "react";
import { create } from "zustand";

import { api, serverNow } from "../api/client.ts";
import { record } from "../api/shapes.ts";
import { malformed } from "../api/wire.ts";
import { wholeMessage } from "./api.ts";
import { stampHolds, takeStamp, type ScopeStamp } from "../auth/scope.ts";
import { answered } from "./reactions.ts";
import type { Message, MessageAuthor, Poll } from "./types.ts";

export const POLL_QUESTION_MAX = 300;
export const POLL_ANSWER_MAX = 55;
export const POLL_ANSWERS_MIN = 2;
export const POLL_ANSWERS_MAX = 10;
export const POLL_HOURS = [1, 24, 72, 168] as const;

export type NewPoll = {
  question: string;
  answers: string[];
  multiple: boolean;
  duration_hours: (typeof POLL_HOURS)[number];
};

/** `nonce`: the same one for the same poll, so that a repeat after a lost
 *  answer does not make a second one. */
export const createPoll = (channelId: string, poll: NewPoll, nonce: string) =>
  api<unknown>(`/channels/${channelId}/messages`, {
    method: "POST",
    body: { poll, nonce },
  }).then(wholeMessage);

const votePath = (messageId: string, answer: number) =>
  `/messages/${messageId}/poll/votes/${answer}`;

export const listVoters = (
  messageId: string,
  answer: number,
  signal?: AbortSignal,
) =>
  api<unknown>(votePath(messageId, answer), { signal }).then((value) => {
    if (!record(value) || !Array.isArray(value.voters))
      throw malformed("list of poll voters", value);
    return value.voters as MessageAuthor[];
  });

export async function endPoll(
  client: QueryClient,
  channelId: string,
  messageId: string,
): Promise<void> {
  const scope = takeStamp();
  if (!scope) return;
  const { onSuccess, onError } = answered(client, channelId, "poll.endFailed");
  await api<unknown>(`/messages/${messageId}/poll/end`, { method: "POST" })
    .then(wholeMessage)
    .then(
      (message) => onSuccess(message, { scope }),
      (error: Error) => onError(error, { scope }),
    );
}

/** The answers the reader wants, by message id, while the server does not
 *  have them all yet. */
type Wanted = { mine: number[]; scope: ScopeStamp };
const useWantedVotes = create<Record<string, Wanted>>(() => ({}));

function wantedVotes(messageId: string): Wanted | undefined {
  const wanted = useWantedVotes.getState()[messageId];
  return wanted && stampHolds(wanted.scope) ? wanted : undefined;
}

/** The poll with the reader's own change already in it. The counts under it
 *  stay the server's, so a failed vote leaves no trace. */
export function displayedPoll(poll: Poll, wanted: number[] | undefined): Poll {
  const mine = poll.mine ?? [];
  if (!wanted) return poll;
  const voted = (list: number[], index: number) =>
    list.includes(index) ? 1 : 0;
  return {
    ...poll,
    mine: wanted,
    voters: poll.voters - Math.sign(mine.length) + Math.sign(wanted.length),
    answers: poll.answers.map((answer, index) => ({
      ...answer,
      votes: answer.votes - voted(mine, index) + voted(wanted, index),
    })),
  };
}

export function usePoll(messageId: string, poll: Poll): Poll {
  const wanted = useWantedVotes((state) => state[messageId]);
  return displayedPoll(
    poll,
    wanted && stampHolds(wanted.scope) ? wanted.mine : undefined,
  );
}

/** Votes for an answer, or takes the vote back. Clicks while a request runs
 *  only change what is wanted: the requests of one poll go one by one until
 *  the server has the last state. */
export function vote(
  client: QueryClient,
  message: Message & { poll: Poll },
  answer: number,
): void {
  const { id, poll } = message;
  const scope = takeStamp();
  if (!scope) return;
  const running = wantedVotes(id);
  const before = running?.mine ?? poll.mine ?? [];
  const mine = before.includes(answer)
    ? before.filter((index) => index !== answer)
    : poll.multiple
      ? [...before, answer]
      : [answer];
  useWantedVotes.setState({ [id]: { mine, scope } });
  if (!running) void settle(client, message, scope);
}

async function settle(
  client: QueryClient,
  { id, channel_id, poll }: Message & { poll: Poll },
  scope: ScopeStamp,
): Promise<void> {
  const { onSuccess, onError } = answered(
    client,
    channel_id,
    "poll.voteFailed",
  );
  let saved = poll.mine ?? [];
  const next = () => {
    const mine = wantedVotes(id)?.mine;
    if (!mine) return undefined;
    const add = mine.find((index) => !saved.includes(index));
    if (add !== undefined) return { answer: add, add: true };
    const drop = saved.find((index) => !mine.includes(index));
    return drop === undefined ? undefined : { answer: drop, add: false };
  };
  try {
    for (;;) {
      const step = next();
      if (!step) {
        // The answer's counts are on screen only once the query cache told
        // its readers; dropping the overlay before would show the old ones.
        await new Promise<void>((resolve) => notifyManager.schedule(resolve));
        if (next()) continue;
        break;
      }
      const message = await api<unknown>(votePath(id, step.answer), {
        method: step.add ? "PUT" : "DELETE",
      }).then(wholeMessage);
      const others = saved.filter((index) => index !== step.answer);
      saved = !step.add
        ? others
        : poll.multiple
          ? [...others, step.answer]
          : [step.answer];
      onSuccess(message, { scope });
    }
  } catch (error) {
    onError(error as Error, { scope });
  }
  // Another account's votes have a run of their own.
  if (stampHolds(scope) || !wantedVotes(id)) forget(id);
}

function forget(messageId: string): void {
  const others = { ...useWantedVotes.getState() };
  delete others[messageId];
  useWantedVotes.setState(others, true);
}

const MINUTE = 60_000;
const watchers = new Set<() => void>();
let clock: ReturnType<typeof setInterval> | undefined;

function watchClock(onTick: () => void): () => void {
  watchers.add(onTick);
  clock ??= setInterval(() => watchers.forEach((tell) => tell()), 1_000);
  return () => {
    watchers.delete(onTick);
    if (watchers.size > 0) return;
    clearInterval(clock);
    clock = undefined;
  };
}

/** Whole minutes until the poll ends, rounded up; 0 once it ended, also
 *  before the server says so. */
export function useMinutesLeft({ ends_at, ended_at }: Poll): number {
  return useSyncExternalStore(watchClock, () =>
    ended_at
      ? 0
      : Math.max(0, Math.ceil((Date.parse(ends_at) - serverNow()) / MINUTE)),
  );
}
