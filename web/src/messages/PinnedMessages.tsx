import { useQueryClient, type UseQueryResult } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState } from "react";

import { scopeGeneration, useUserId } from "../auth/scope.ts";
import { BlockedFold } from "../blocks/BlockedFold.tsx";
import { useBlockedRuns } from "../blocks/useBlockedRuns.ts";
import { BotLabel } from "../components/BotLabel.tsx";
import { FileSummary } from "../components/FileSummary.tsx";
import { formatFull, formatWhen } from "../components/messageTime.ts";
import { personName } from "../components/personName.ts";
import { Button } from "../components/ui/Button.tsx";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { messageExcerpt, type Names } from "./excerpt.ts";
import { markPinsSeen, type Pins } from "./pins.ts";
import { useSpoilersShown } from "./spoilers.ts";
import type { Message } from "./types.ts";

/** The pin list of a conversation, shown where its history was (GEL-116). */
export function PinnedMessages({
  onClose,
  ...pins
}: PinListProps & { onClose: () => void }) {
  const t = useT(chat);
  return (
    <section className="lr-search" aria-label={t("pins.title")}>
      <div className="lr-search-summary">
        <span>{t("pins.title")}</span>
        <button type="button" onClick={onClose} className="lr-search-close">
          {t("pane.backToChat")}
        </button>
      </div>
      <PinList {...pins} />
    </section>
  );
}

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
};

export function PinList({
  channelId,
  query,
  names,
  fold,
  onJump,
  onUnpin,
}: PinListProps) {
  const t = useT(chat);
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  const unseen = query.data?.unseen ?? false;
  useEffect(() => {
    if (unseen) markPinsSeen(client, { userId, generation }, channelId);
  }, [unseen, client, userId, generation, channelId]);
  const rows = useMemo(
    () => query.data?.pins.map((pin) => pin.message) ?? [],
    [query.data],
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
      className="lr-search-results"
      aria-busy={query.isFetching || undefined}
    >
      {query.isPending ? <p>{t("pins.loading")}</p> : null}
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
          <article
            key={message.id}
            className="lr-pin"
            aria-label={t("menu.label", { name })}
          >
            <p>
              <strong>
                {name}
                <BotLabel of={message.author} />
              </strong>
              <time
                dateTime={message.created_at}
                title={formatFull(message.created_at)}
              >
                {formatWhen(message.created_at)}
              </time>
            </p>
            {text ? <p className="lr-message-excerpt-text">{text}</p> : null}
            {files.length > 0 ? (
              <ul
                className="lr-composer-attachments"
                aria-label={t("composer.attachmentsLabel")}
              >
                {files.map((file) => (
                  <li key={file.id} className="lr-composer-attachment">
                    {file.spoiler && !spoilersShown ? (
                      // "Springen" leads to where it can be revealed.
                      <div>
                        <p>{t("attachment.spoiler")}</p>
                      </div>
                    ) : (
                      <FileSummary file={file} />
                    )}
                  </li>
                ))}
              </ul>
            ) : null}
            <div className="lr-pin-actions">
              <Button
                size="sm"
                variant="secondary"
                onClick={() => onJump(message.id)}
              >
                {t("pane.jump")}
              </Button>
              {onUnpin ? (
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => {
                    // The button goes with its row.
                    list.current?.focus({ preventScroll: true });
                    onUnpin(message);
                  }}
                >
                  {t("pins.unpin")}
                </Button>
              ) : null}
            </div>
          </article>
        );
      })}
    </div>
  );
}
