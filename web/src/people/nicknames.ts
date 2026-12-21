// Nicknames the signed-in user gives friends (GEL-313): only they see them,
// in place of the name wherever a person shows. A change on any of their
// devices arrives as the account frame `nn`, which reads the list again.
// Nothing that goes out to others carries a nickname: a mention, a quote, a
// report keep the account's name.

import {
  useMutation,
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useCallback, useEffect } from "react";
import { create } from "zustand";

import {
  scopeGeneration,
  stampHolds,
  takeStamp,
  useUserId,
} from "../auth/scope.ts";
import { notifyError } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { people } from "../i18n/catalogs/people.ts";
import type { AccountFrame } from "../ws/protocol.ts";
import { getGateway } from "../ws/client.ts";
import * as remote from "./api.ts";
import { displayName, type NamedPerson } from "./displayName.ts";

/** At most this many characters (Unicode scalar values), as the server
 * counts them. */
export const NICKNAME_MAX = 32;

export const nicknameKeys = {
  list: (userId: string, generation: number) =>
    ["user", userId, generation, "nicknames"] as const,
};

const NONE: ReadonlyMap<string, string> = new Map();

/** The list as last read, and whose it is: read without a query client
 * wherever a name shows. `useNicknamesBridge` fills it. */
const useNicknameStore = create<{
  owner: string;
  byId: ReadonlyMap<string, string>;
}>(() => ({ owner: "", byId: NONE }));

/** Whom the user gave a nickname, by user id; empty until known, and when
 * the list cannot be read. */
export function useNicknames(): ReadonlyMap<string, string> {
  const userId = useUserId();
  return useNicknameStore((state) =>
    state.owner === userId && userId ? state.byId : NONE,
  );
}

/** The user's nickname for `personId`: for code outside React, such as the
 * message popups. */
export function nicknameOf(
  userId: string,
  personId: string,
): string | undefined {
  const { owner, byId } = useNicknameStore.getState();
  return owner === userId ? byId.get(personId) : undefined;
}

/** `displayName` with the user's nicknames. */
export function useDisplayName(): (person: NamedPerson) => string {
  const nicknames = useNicknames();
  return useCallback(
    (person: NamedPerson) => displayName(person, nicknames),
    [nicknames],
  );
}

/** Why a nickname cannot be saved, or null when it can. It is trimmed
 * first, as the server does. */
export function nicknameProblem(
  text: string,
): "empty" | "long" | "control" | null {
  const nickname = text.trim();
  if (!nickname) return "empty";
  if ([...nickname].length > NICKNAME_MAX) return "long";
  if (/\p{Cc}/u.test(nickname)) return "control";
  return null;
}

function refreshNicknames(client: QueryClient, userId: string): Promise<void> {
  return client.invalidateQueries({
    queryKey: nicknameKeys.list(userId, scopeGeneration()),
  });
}

function useNicknameAction<A>(
  run: (arg: A) => Promise<void>,
  failed: "nickname.failed" | "nickname.removeFailed",
) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: run,
    onMutate: () => takeStamp(),
    onSettled: (_data, error, _arg, stamp) => {
      if (!stamp || !stampHolds(stamp)) return;
      if (error) notifyError(error, translate(people, failed));
      void refreshNicknames(client, stamp.userId);
    },
  });
}

/** Saves a nickname (trimmed); the list is read again after it. */
export const useSetNickname = () =>
  useNicknameAction(
    ({ userId, nickname }: { userId: string; nickname: string }) =>
      remote.setNickname(userId, nickname.trim()),
    "nickname.failed",
  );

export const useRemoveNickname = () =>
  useNicknameAction(remote.removeNickname, "nickname.removeFailed");

/** What `nn` changes in the cache; other frames pass by. */
export function applyNicknameFrame(
  client: QueryClient,
  userId: string,
  frame: AccountFrame,
): void {
  if (frame.op === "nn") void refreshNicknames(client, userId);
}

/** Mounted once in the app shell: reads the list, again on `nn`. */
export function useNicknamesBridge(): void {
  const client = useQueryClient();
  const userId = useUserId();
  const { data } = useQuery({
    queryKey: nicknameKeys.list(userId, scopeGeneration()),
    queryFn: ({ signal }) => remote.listNicknames(signal),
    enabled: userId.length > 0,
    staleTime: Infinity,
    // Without the list every name shows as it is: nothing to retry for.
    retry: false,
  });
  useEffect(() => {
    useNicknameStore.setState({
      owner: userId,
      byId: data
        ? new Map(data.map((row) => [row.user_id, row.nickname] as const))
        : NONE,
    });
  }, [userId, data]);
  useEffect(() => {
    if (!userId) return;
    return getGateway().onAccount((frame) =>
      applyNicknameFrame(client, userId, frame),
    );
  }, [client, userId]);
}
