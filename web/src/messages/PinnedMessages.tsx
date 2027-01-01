import { useQueryClient, type UseQueryResult } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState } from "react";

import { scopeGeneration, useUserId } from "../auth/scope.ts";
import { BlockedFold } from "../blocks/BlockedFold.tsx";
import { useBlockedRuns } from "../blocks/useBlockedRuns.ts";
import { CloseIcon, FileIcon } from "../components/Icons.tsx";
import { personName } from "../components/personName.ts";
import { SmallRow } from "../components/SmallRow.tsx";
import { SkeletonRows } from "../components/ui/Skeleton.tsx";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { messageExcerpt, type Names } from "./excerpt.ts";
import { markPinsSeen, type Pins } from "./pins.ts";
import { useSpoilersShown } from "./spoilers.ts";
import type { Message } from "./types.ts";

export type PinListProps = {
  channelId: string;
  query: UseQueryResult<Pins>;
  names: Names;
  /** Fold the pinned messages of people the user blocks, as the list does
   * (#565). */
  fold: boolean;
  onJump: (id: string) => void;
  /** None where the user may not unpin. */
  onUnpin?: (message: Message) => void;
  /** Only the first of them: a part of the overview. */
  few?: number;
};

export function PinList({
  channelId,
  query,
  names,
  fold,
  onJump,
  onUnpin,
  few,
}: PinListProps) {
  const t = useT(chat);
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  const unseen = query.data?.unseen ?? false;
  useEffect(() => {
    if (unseen && few === undefined)
      markPinsSeen(client, { userId, generation }, channelId);
  }, [few, unseen, client, userId, generation, channelId]);
  const rows = useMemo(
    () => query.data?.pins.slice(0, few).map((pin) => pin.message) ?? [],
    [query.data, few],
  );
  const runs = useBlockedRuns(rows, fold);
  const spoilersShown = useSpoilersShown();
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const list = useRef<HTMLDivElement>(null);
  return (
    <div
      ref={list}
      tabIndex={-1}
      className={few === undefined ? "lr-search-results" : undefined}
      aria-busy={query.isFetching || undefined}
    >
      {query.isPending ? <SkeletonRows count={3} avatars /> : null}
      {query.isError && !query.data ? (
        <div role="alert">
          <p>{t("pins.failed")}</p>
          <button type="button" onClick={() => void query.refetch()}>
            {t("list.reload")}
          </button>
        </div>
      ) : null}
      {query.data && rows.length === 0 ? <p>{t("pins.none")}</p> : null}
      {rows.map((message, index) => {
        const start = runs?.start[index] ?? -1;
        if (start !== -1 && !unfolded.has(rows[start]!.id))
          return start === index ? (
            <BlockedFold
              key={message.id}
              count={runs?.length.get(index) ?? 1}
              onShow={() =>
                setUnfolded((current) => new Set(current).add(message.id))
              }
            />
          ) : null;
        const name = personName(message.author);
        const text = messageExcerpt(message, names);
        // A voice message is named by its excerpt already.
        const files = message.attachments.filter((file) => !file.voice);
        return (
          <SmallRow
            key={message.id}
            author={message.author}
            at={message.created_at}
            label={t("search.hitLabel", { name, text })}
            onOpen={() => onJump(message.id)}
            actions={
              onUnpin
                ? [
                    {
                      label: t("pins.unpin"),
                      icon: <CloseIcon size={14} />,
                      onSelect: () => {
                        // The button goes with its row.
                        list.current?.focus({ preventScroll: true });
                        onUnpin(message);
                      },
                    },
                  ]
                : []
            }
          >
            {text}
            {files.map((file) => (
              <span key={file.id} className="lr-small-row__file">
                <FileIcon size={14} />
                {file.spoiler && !spoilersShown
                  ? t("attachment.spoiler")
                  : file.filename}
              </span>
            ))}
          </SmallRow>
        );
      })}
    </div>
  );
}
