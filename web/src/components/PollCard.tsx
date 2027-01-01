// A poll in the message list (GEL-90): its question, the answers with their
// counts, and who voted.

import {
  keepPreviousData,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useLayoutEffect, useRef, useState } from "react";

import { scopeGeneration, useUserId } from "../auth/scope.ts";
import { useBlockedIds } from "../blocks/queries.ts";
import { blocks } from "../i18n/catalogs/blocks.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { translate, useT } from "../i18n/catalog.ts";
import { formatNumber } from "../i18n/format.ts";
import {
  endPoll,
  listVoters,
  useMinutesLeft,
  usePoll,
  vote,
} from "../messages/polls.ts";
import type { Message, MessageAuthor, Poll } from "../messages/types.ts";
import { Avatar } from "./Avatar.tsx";
import { latePicture } from "./latePicture.ts";
import { confirmAction } from "./confirm.ts";
import { CheckIcon } from "./Icons.tsx";
import { LoadError } from "./LoadError.tsx";
import { Modal } from "./Modal.tsx";
import { personName } from "./personName.ts";
import { useShownPerson } from "../people/shownPerson.ts";

function timeLeft(minutes: number): string {
  if (minutes === 0) return translate(chat, "poll.ended");
  if (minutes === 1) return translate(chat, "poll.endsNow");
  if (minutes < 60)
    return translate(chat, "poll.minutesLeft", { count: minutes });
  const hours = Math.ceil(minutes / 60);
  if (hours < 24) return translate(chat, "poll.hoursLeft", { count: hours });
  return translate(chat, "poll.daysLeft", { count: Math.ceil(hours / 24) });
}

export function PollCard({
  message,
  questionId,
  canVote,
  canEnd,
  readOnly,
}: {
  message: Message & { poll: Poll };
  /** The row is described by the question. */
  questionId: string;
  /** May react; without it a vote can still be taken back. */
  canVote: boolean;
  /** Its author, or someone who manages messages. */
  canEnd: boolean;
  /** A role preview: nothing here changes anything. */
  readOnly: boolean;
}) {
  const t = useT(chat);
  const client = useQueryClient();
  const poll = usePoll(message.id, message.poll);
  const minutes = useMinutesLeft(poll);
  const ended = minutes === 0;
  const mine = poll.mine ?? [];
  const most = Math.max(...poll.answers.map(({ votes }) => votes));
  const [shown, setShown] = useState<number | null>(null);
  const foot = [
    timeLeft(minutes),
    poll.voters > 0 ? t("poll.voters", { count: poll.voters }) : null,
  ].filter(Boolean);
  return (
    <div className="lr-poll">
      <p id={questionId} className="lr-poll-question">
        {message.content}
      </p>
      {poll.multiple && !ended ? (
        <p className="lr-poll-note">{t("poll.chooseSeveral")}</p>
      ) : null}
      <ul className="lr-poll-answers" aria-labelledby={questionId}>
        {poll.answers.map(({ text, votes }, index) => {
          const chosen = mine.includes(index);
          const won = ended && votes > 0 && votes === most;
          const share = poll.voters > 0 ? votes / poll.voters : 0;
          const percent = formatNumber(share, { style: "percent" });
          const label = t("poll.answerLabel", {
            text,
            count: votes,
            share: percent,
          });
          const count = t("poll.votesShare", { count: votes, share: percent });
          const open = !ended && !readOnly && (canVote || chosen);
          return (
            <li
              key={index}
              className="lr-poll-answer"
              data-mine={chosen || undefined}
              data-won={won || undefined}
              data-open={open || undefined}
            >
              <span
                className="lr-poll-bar"
                style={{ width: `${Math.min(share, 1) * 100}%` }}
              />
              <button
                type="button"
                className="lr-poll-vote"
                aria-pressed={chosen}
                // Focusable all the same: the answers stay readable.
                aria-disabled={!open || undefined}
                aria-label={won ? `${label}, ${t("poll.won")}` : label}
                onClick={open ? () => vote(client, message, index) : undefined}
              >
                {chosen ? <CheckIcon size={14} /> : null}
                <span>{text}</span>
                {won ? (
                  <span className="lr-poll-won">{t("poll.won")}</span>
                ) : null}
              </button>
              {votes > 0 ? (
                <button
                  type="button"
                  className="lr-poll-count"
                  aria-haspopup="dialog"
                  aria-label={`${count}, ${t("poll.votersTitle", { answer: text })}`}
                  title={count}
                  onClick={() => setShown(index)}
                >
                  {percent}
                </button>
              ) : (
                <span className="lr-poll-count" aria-hidden="true">
                  {percent}
                </span>
              )}
            </li>
          );
        })}
      </ul>
      <div className="lr-poll-foot">
        <span>{foot.join(", ")}</span>
        {canEnd && !readOnly && !ended ? (
          <EndButton
            onEnd={() => endPoll(client, message.channel_id, message.id)}
          />
        ) : null}
      </div>
      <Modal
        open={shown !== null}
        onClose={() => setShown(null)}
        title={t("poll.votersTitle", {
          answer: poll.answers[shown ?? 0]?.text ?? "",
        })}
      >
        {shown !== null ? (
          <PollVoters message={message} answer={shown} />
        ) : null}
      </Modal>
    </div>
  );
}

/** "Umfrage beenden". It goes with the running poll; the keyboard it had
 *  then goes to the message. */
function EndButton({ onEnd }: { onEnd: () => Promise<void> }) {
  const t = useT(chat);
  const button = useRef<HTMLButtonElement>(null);
  const [busy, setBusy] = useState(false);
  useLayoutEffect(() => {
    const element = button.current;
    return () => {
      if (element && document.activeElement === element)
        element
          .closest<HTMLElement>(".lr-message-row")
          ?.focus({ preventScroll: true });
    };
  }, []);
  const end = async () => {
    const sure = await confirmAction({
      title: t("poll.endConfirm"),
      message: t("poll.endMessage"),
      confirmLabel: t("poll.end"),
    });
    if (!sure) return;
    setBusy(true);
    await onEnd();
    setBusy(false);
  };
  return (
    <button
      ref={button}
      type="button"
      className="lr-blocked-fold__show"
      aria-disabled={busy || undefined}
      onClick={busy ? undefined : () => void end()}
    >
      {t("poll.end")}
    </button>
  );
}

/** Who voted for an answer. People the reader blocks are folded at the end,
 *  as their messages are. */
function PollVoters({ message, answer }: { message: Message; answer: number }) {
  const t = useT(chat);
  const tb = useT(blocks);
  const tc = useT(common);
  const userId = useUserId();
  const blocked = useBlockedIds();
  const [unfolded, setUnfolded] = useState(false);
  const { data, error, isFetching, refetch } = useQuery({
    queryKey: [
      "user",
      userId,
      scopeGeneration(),
      "poll-voters",
      message.id,
      answer,
      // Every vote is a revision of its message.
      message.revision,
    ],
    queryFn: ({ signal }) => listVoters(message.id, answer, signal),
    placeholderData: keepPreviousData,
    retry: false,
  });
  const voters = data ?? [];
  const folded = voters.filter(({ id }) => blocked.has(id));
  if (error && !data)
    return (
      <LoadError
        message={t("poll.votersFailed")}
        pending={isFetching}
        onRetry={() => void refetch()}
      />
    );
  if (!data) return <p role="status">{tc("loading")}</p>;
  return (
    <>
      <VoterList
        voters={[
          ...voters.filter(({ id }) => !blocked.has(id)),
          ...(unfolded ? folded : []),
        ]}
      />
      {folded.length > 0 && !unfolded ? (
        <p className="lr-poll-blocked">
          <span>{t("poll.votersBlocked", { count: folded.length })}</span>{" "}
          <button
            type="button"
            className="lr-blocked-fold__show"
            onClick={() => setUnfolded(true)}
          >
            {tb("folded.show")}
          </button>
        </p>
      ) : null}
    </>
  );
}

function VoterList({ voters }: { voters: MessageAuthor[] }) {
  const shown = useShownPerson();
  return (
    <ul className="lr-poll-voters">
      {voters.map((voter, index) => (
        <li key={voter.id}>
          <Avatar
            id={voter.id}
            name={voter.name}
            url={shown(voter).avatarUrl}
            decorative
            lazy={latePicture(index)}
          />
          <span>{personName(voter)}</span>
        </li>
      ))}
    </ul>
  );
}
