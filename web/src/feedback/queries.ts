// TanStack Query layer for feedback. Keys live under the signed-in user's
// scope like `directoryKeys`, so signing out drops them. There is no gateway
// frame: the unread dot comes from the status route, read on start, on
// window focus, every five minutes and after the person's own changes.

import {
  useInfiniteQuery,
  useIsMutating,
  useMutation,
  useQuery,
  useQueryClient,
  type InfiniteData,
  type QueryClient,
} from "@tanstack/react-query";

import {
  scopeGeneration,
  stampHolds,
  takeStamp,
  useUserId,
} from "../auth/scope.ts";
import type { DiagnosticExport } from "../voice/diagnostics.ts";
import * as remote from "./api.ts";
import type {
  FeedbackContext,
  FeedbackEntry,
  FeedbackKind,
  FeedbackMessage,
  FeedbackPage,
  FeedbackStatus,
} from "./types.ts";

export const feedbackKeys = {
  all: (userId: string, generation: number) =>
    ["user", userId, generation, "feedback"] as const,
  status: (userId: string, generation: number) =>
    ["user", userId, generation, "feedback", "status"] as const,
  list: (userId: string, generation: number) =>
    ["user", userId, generation, "feedback", "list"] as const,
};

/** Fresh for a minute, so the panels of every page share one read. */
const STALE_MS = 60_000;
/** A reply hours later needs no push: the mail tells the person anyway. */
export const STATUS_REFETCH_MS = 300_000;

const statusQuery = (userId: string, generation: number) => ({
  queryKey: feedbackKeys.status(userId, generation),
  queryFn: ({ signal }: { signal?: AbortSignal }) =>
    remote.feedbackStatus(signal),
  staleTime: STALE_MS,
});

/** `GET /api/feedback/status`: on or off, and the unread count. */
export function useFeedbackStatus() {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    ...statusQuery(userId, generation),
    enabled: userId.length > 0,
    refetchInterval: STATUS_REFETCH_MS,
    refetchOnWindowFocus: true,
    // A failed check shows no item rather than retrying.
    retry: false,
  });
}

/** The status from the cache, else fetched: the `/settings/feedback` guard. */
export function ensureFeedbackStatus(
  client: QueryClient,
  stamp: { userId: string; generation: number },
): Promise<FeedbackStatus> {
  return client.ensureQueryData(statusQuery(stamp.userId, stamp.generation));
}

/** The status and the list are read again after a change of the person's. */
export function refreshFeedback(
  client: QueryClient,
  stamp: { userId: string; generation: number },
): void {
  void client.invalidateQueries({
    queryKey: feedbackKeys.all(stamp.userId, stamp.generation),
  });
}

export type FeedbackSend = {
  kind: FeedbackKind;
  text: string;
  image: File | null;
  diagnostics: DiagnosticExport | null;
  context: FeedbackContext;
};

/** Every send of the dialog, so a dialog opened again sees one in flight. */
const SEND_FEEDBACK_KEY = ["feedback", "send"] as const;

/** A send is under way, from this dialog or one closed since. */
export function useFeedbackSending(): boolean {
  return useIsMutating({ mutationKey: SEND_FEEDBACK_KEY }) > 0;
}

/**
 * "Senden": the image goes up first, then the entry is created. `onSent`
 * runs here, not per call, so it runs even when the dialog that sent has
 * gone meanwhile; and only while the same person is signed in.
 */
export function useSendFeedback(onSent?: () => void) {
  const client = useQueryClient();
  return useMutation({
    mutationKey: SEND_FEEDBACK_KEY,
    mutationFn: ({ kind, text, image, diagnostics, context }: FeedbackSend) =>
      remote.sendFeedback(
        {
          kind,
          text: text.trim(),
          ...(diagnostics ? { diagnostics } : {}),
          context,
        },
        image,
      ),
    onMutate: () => takeStamp(),
    onSuccess: (_entry, _input, stamp) => {
      if (!stampHolds(stamp)) return;
      refreshFeedback(client, stamp);
      onSent?.();
    },
  });
}

/** The offset of the next page of 20, or undefined once all are loaded. */
export function nextFeedbackOffset(
  last: FeedbackPage,
  pages: FeedbackPage[],
): number | undefined {
  const loaded = pages.reduce((sum, page) => sum + page.entries.length, 0);
  return last.entries.length > 0 && loaded < last.total ? loaded : undefined;
}

/** Einstellungen → Feedback: the person's entries, newest activity first. */
export function useFeedbackList() {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useInfiniteQuery({
    queryKey: feedbackKeys.list(userId, generation),
    queryFn: ({ pageParam, signal }) => remote.listFeedback(pageParam, signal),
    initialPageParam: 0,
    getNextPageParam: nextFeedbackOffset,
    enabled: userId.length > 0,
  });
}

/** Rewrites one entry in the cached list. */
function patchEntry(
  client: QueryClient,
  stamp: { userId: string; generation: number },
  id: string,
  update: (entry: FeedbackEntry) => FeedbackEntry,
): void {
  client.setQueryData<InfiniteData<FeedbackPage, number>>(
    feedbackKeys.list(stamp.userId, stamp.generation),
    (data) =>
      data && {
        ...data,
        pages: data.pages.map((page) => ({
          ...page,
          entries: page.entries.map((entry) =>
            entry.id === id ? update(entry) : entry,
          ),
        })),
      },
  );
}

/**
 * The entry's replies up to message `through` are seen:
 * `POST /api/feedback/{id}/read`, then the status is read again for the
 * dot. The cached list forgets those "Neu" marks, so the next visit shows
 * none; the page on screen keeps its own (see `FeedbackArea`). A reply
 * after `through` stays new, on the server and here.
 */
export async function markFeedbackRead(
  client: QueryClient,
  stamp: { userId: string; generation: number },
  id: string,
  through: string,
): Promise<void> {
  await remote.readFeedback(id, through);
  if (!stampHolds(stamp)) return;
  patchEntry(client, stamp, id, (entry) => {
    const seen = entry.messages.findIndex((message) => message.id === through);
    const messages = entry.messages.map((message, index) =>
      message.new && index <= seen ? { ...message, new: false } : message,
    );
    return {
      ...entry,
      unread: messages.some((message) => message.new),
      messages,
    };
  });
  void client.invalidateQueries({
    queryKey: feedbackKeys.status(stamp.userId, stamp.generation),
  });
}

/** A person's reply in a thread. It opens a done entry again. */
export function useReplyFeedback() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, text }: { id: string; text: string }) =>
      remote.replyFeedback(id, text.trim()),
    onMutate: () => takeStamp(),
    onSuccess: (message: FeedbackMessage, { id }, stamp) => {
      if (!stampHolds(stamp)) return;
      patchEntry(client, stamp, id, (entry) => ({
        ...entry,
        status: "open",
        last_activity_at: message.created_at,
        messages: entry.messages.some((known) => known.id === message.id)
          ? entry.messages
          : [...entry.messages, message],
      }));
      refreshFeedback(client, stamp);
    },
  });
}
