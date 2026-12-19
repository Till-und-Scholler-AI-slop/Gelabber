// Scheduling what a composer holds (GEL-96): its files go up as for a send,
// then the server takes the message with its time. It runs apart from the
// composer, which may close meanwhile; the draft goes only once the server
// has the message.

import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { create } from "zustand";

import { ApiError } from "../api/client.ts";
import { apiErrorMessage } from "../auth/rules.ts";
import {
  scopeGeneration,
  stampHolds,
  takeStamp,
  useUserId,
  type ScopeStamp,
} from "../auth/scope.ts";
import { refreshBlocks } from "../blocks/queries.ts";
import { loadDraft, saveDraft, type Draft } from "../messages/drafts.ts";
import type { SendStage } from "../messages/pending.ts";
import { normaliseContent } from "../messages/rules.ts";
import { sendFailure } from "../messages/sendFailure.ts";
import {
  altTextsById,
  spoilersById,
  forgetUploads,
  rejectedUploads,
  uploadFile,
} from "../messages/uploads.ts";
import { createScheduled } from "./api.ts";
import { changeScheduled } from "./queries.ts";

type Running = {
  /** Share of all files that is up; `null` without files or once all are:
   * the message itself cannot be stopped. */
  percent: number | null;
  cancel: () => void;
};

/** By account and channel (`place`). */
type Schedulings = {
  running: Record<string, Running>;
  /** Why the last one failed, until its composer says so. */
  failed: Record<string, string>;
};

const useSchedulings = create<Schedulings>(() => ({
  running: {},
  failed: {},
}));

const place = (stamp: ScopeStamp, channelId: string) =>
  `${stamp.userId}:${stamp.generation}:${channelId}`;

const without = <T>(rows: Record<string, T>, id: string) =>
  Object.fromEntries(Object.entries(rows).filter(([key]) => key !== id));

/** Why a scheduled message was not saved or sent, as a send's row says it. */
export function scheduleFailure(
  error: unknown,
  stage: SendStage = "bind",
): string {
  return error instanceof ApiError &&
    (error.code === "network" || error.code === "timeout")
    ? apiErrorMessage(error)
    : sendFailure(error, stage, false).text;
}

/** What the draft holds once `sent` is scheduled: only what came since. */
function afterScheduling(now: Draft, sent: Draft): Draft {
  return {
    text: now.text === sent.text ? "" : now.text,
    files: now.files.filter((file) => !sent.files.includes(file)),
    gif: now.gif,
    reply:
      now.reply?.original.id === sent.reply?.original.id
        ? undefined
        : now.reply,
  };
}

/** Schedules the channel's draft, with `content` as its text on the wire.
 * Never rejects: a failure waits in the store for the composer. */
async function scheduleDraft(
  client: QueryClient,
  channelId: string,
  content: string,
  sendAt: Date,
): Promise<void> {
  const stamp = takeStamp();
  if (!stamp) return;
  const at = place(stamp, channelId);
  if (useSchedulings.getState().running[at]) return;
  const draft = loadDraft(stamp.userId, channelId);
  const { files, reply } = draft;
  const controller = new AbortController();
  const { signal } = controller;
  const show = (percent: number | null) =>
    useSchedulings.setState((state) => ({
      running: {
        ...state.running,
        [at]: { percent, cancel: () => controller.abort() },
      },
      failed: without(state.failed, at),
    }));
  const check = () => {
    if (signal.aborted || !stampHolds(stamp))
      throw new DOMException("No longer wanted", "AbortError");
  };
  let stage: SendStage = "bind";
  show(files.length > 0 ? 0 : null);
  try {
    const total = files.reduce((sum, file) => sum + file.size, 0);
    const ids: string[] = [];
    let up = 0;
    for (const file of files) {
      const done = up;
      ids.push(
        await uploadFile(channelId, file, {
          userId: stamp.userId,
          signal,
          check,
          onStage: (next) => {
            stage = next;
          },
          onPercent: (percent) =>
            show(Math.floor((done * 100 + file.size * percent) / total)),
        }),
      );
      up += file.size;
    }
    check();
    stage = "bind";
    show(null);
    const scheduled = await createScheduled({
      channel_id: channelId,
      send_at: sendAt.toISOString(),
      content: normaliseContent(content),
      attachment_ids: ids,
      attachment_descriptions: altTextsById(files, ids),
      attachment_spoilers: spoilersById(files, ids),
      ...(reply
        ? { reply_to: reply.original.id, reply_mention: reply.notify }
        : {}),
    });
    if (!stampHolds(stamp)) return;
    forgetUploads(files);
    changeScheduled(client, stamp, (rows) => [
      ...rows.filter((row) => row.id !== scheduled.id),
      scheduled,
    ]);
    saveDraft(
      stamp.userId,
      channelId,
      afterScheduling(loadDraft(stamp.userId, channelId), draft),
    );
  } catch (error) {
    if (signal.aborted || !stampHolds(stamp)) return;
    if (error instanceof ApiError && error.code === "blocked")
      void refreshBlocks(client, stamp.userId);
    const rejected = rejectedUploads(error, files);
    const text = rejected
      ? [scheduleFailure(null), ...rejected].join(" ")
      : scheduleFailure(error, stage);
    useSchedulings.setState((state) => ({
      failed: { ...state.failed, [at]: text },
    }));
  } finally {
    useSchedulings.setState((state) => ({
      running: without(state.running, at),
    }));
  }
}

/** A channel's scheduling that runs, and the start of one. */
export function useScheduling(channelId: string) {
  const client = useQueryClient();
  const at = place(
    { userId: useUserId(), generation: scopeGeneration() },
    channelId,
  );
  return {
    running: useSchedulings((state) => state.running[at]),
    failure: useSchedulings((state) => state.failed[at]),
    /** The composer said why. */
    takeFailure: () =>
      useSchedulings.setState((state) => ({
        failed: without(state.failed, at),
      })),
    schedule: (content: string, sendAt: Date) =>
      scheduleDraft(client, channelId, content, sendAt),
  };
}
