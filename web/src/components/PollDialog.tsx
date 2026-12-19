// "Umfrage erstellen" (GEL-90), from the composer's paperclip and "/poll".

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useId, useRef, useState, type KeyboardEvent } from "react";
import { flushSync } from "react-dom";

import { fieldMessage } from "../auth/rules.ts";
import { stampHolds, takeStamp } from "../auth/scope.ts";
import { useFormErrors } from "../auth/useFormErrors.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { common } from "../i18n/catalogs/common.ts";
import { randomUuid } from "../lib/uuid.ts";
import {
  createPoll,
  POLL_ANSWER_MAX,
  POLL_ANSWERS_MAX,
  POLL_ANSWERS_MIN,
  POLL_HOURS,
  POLL_QUESTION_MAX,
  type NewPoll,
} from "../messages/polls.ts";
import { applyMessageCreated } from "../messages/queries.ts";
import { refreshChatWorkflows } from "../messages/readState.ts";
import { FormError } from "./FormError.tsx";
import { CloseIcon, PlusIcon } from "./Icons.tsx";
import { Modal } from "./Modal.tsx";
import { Button } from "./ui/Button.tsx";
import { fieldDescription } from "./ui/fieldDescription.ts";
import { FormField } from "./ui/FormField.tsx";
import { Input } from "./ui/Input.tsx";
import { Select } from "./ui/Select.tsx";
import { Switch } from "./ui/Switch.tsx";

const LASTS = {
  1: "poll.lastsHour",
  24: "poll.lastsDay",
  72: "poll.lastsThreeDays",
  168: "poll.lastsWeek",
} as const satisfies Record<NewPoll["duration_hours"], string>;

const lengthOf = (text: string) => Array.from(text.trim()).length;

/** Closed, it stays to hand the keyboard back; each opening is a new one
 *  (`key`), with empty fields. */
export function PollDialog({
  open,
  channelId,
  question: asked,
  onCreated,
  onClose,
}: {
  open: boolean;
  channelId: string;
  /** What "/poll" was given. */
  question: string;
  onCreated: () => void;
  onClose: () => void;
}) {
  const t = useT(chat);
  const tc = useT(common);
  const client = useQueryClient();
  const ids = useId();
  const form = useRef<HTMLFormElement>(null);
  const [question, setQuestion] = useState(() => asked.replace(/\s+/g, " "));
  const [answers, setAnswers] = useState(["", ""]);
  const [multiple, setMultiple] = useState(false);
  const [hours, setHours] = useState<NewPoll["duration_hours"]>(24);
  const { errors, clear, fromError, cooldown } = useFormErrors(form);

  const filled = answers.map((text) => text.trim()).filter(Boolean);
  const left = POLL_QUESTION_MAX - lengthOf(question);
  const ready =
    question.trim() !== "" &&
    left >= 0 &&
    filled.length >= POLL_ANSWERS_MIN &&
    filled.every((text) => lengthOf(text) <= POLL_ANSWER_MAX);

  // Sent again as it was, it is the same poll: the first answer may only
  // have been lost.
  const tried = useRef({ poll: "", nonce: "" });
  const create = useMutation({
    mutationFn: async (poll: NewPoll) => {
      const key = JSON.stringify(poll);
      if (tried.current.poll !== key)
        tried.current = { poll: key, nonce: randomUuid() };
      const stamp = takeStamp();
      const message = await createPoll(channelId, poll, tried.current.nonce);
      if (!stamp || !stampHolds(stamp)) return;
      const { userId, generation } = stamp;
      applyMessageCreated(client, userId, generation, channelId, message);
      void refreshChatWorkflows(client, stamp, channelId);
      onCreated();
      onClose();
    },
    onError: fromError,
    networkMode: "always",
    retry: false,
  });
  const submit = () => {
    if (!ready || create.isPending || cooldown > 0) return;
    clear();
    create.mutate({
      question: question.trim(),
      answers: filled,
      multiple,
      duration_hours: hours,
    });
  };

  const answerId = (index: number) => `${ids}-answer-${index}`;
  const focusAnswer = (index: number) =>
    document.getElementById(answerId(index))?.focus();
  /** Other fields, with the keyboard in one of them at once: whoever types
   *  on must not lose a letter. */
  const changeFields = (next: string[], focused: number) => {
    clear();
    flushSync(() => setAnswers(next));
    focusAnswer(focused);
  };
  const setAnswer = (index: number, text: string) => {
    clear();
    setAnswers(answers.map((was, at) => (at === index ? text : was)));
  };
  /** Enter goes on to answer `index`, and from the last one nowhere: only
   *  the button makes the poll. */
  const enterTo =
    (index: number) => (event: KeyboardEvent<HTMLInputElement>) => {
      if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
      event.preventDefault();
      focusAnswer(index);
    };

  const questionError =
    errors.fields.question ??
    (left < 0 ? fieldMessage("question", "too_long") : null);
  const otherError = Object.entries(errors.fields).find(
    ([field]) => field !== "question",
  )?.[1];
  const formId = `${ids}-form`;
  const questionId = `${ids}-question`;
  const durationId = `${ids}-duration`;
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={t("poll.create")}
      dirty={question.trim() !== "" || filled.length > 0}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {tc("cancel")}
          </Button>
          <Button
            type="submit"
            form={formId}
            variant="primary"
            disabled={!ready || cooldown > 0}
            pending={create.isPending}
          >
            {t("poll.createSubmit")}
          </Button>
        </>
      }
    >
      <form
        ref={form}
        id={formId}
        className="lr-poll-form"
        onSubmit={(event) => {
          event.preventDefault();
          submit();
        }}
      >
        <FormField
          id={questionId}
          label={t("poll.question")}
          error={questionError}
          hint={left < 50 ? t("composer.charsLeft", { count: left }) : null}
        >
          <Input
            id={questionId}
            value={question}
            autoFocus
            autoComplete="off"
            invalid={questionError !== null}
            aria-describedby={fieldDescription(questionId, {
              error: questionError,
              hint: left < 50,
            })}
            onChange={(event) => {
              clear();
              setQuestion(event.target.value);
            }}
            onKeyDown={enterTo(0)}
          />
        </FormField>
        {answers.map((answer, index) => {
          const id = answerId(index);
          const error =
            lengthOf(answer) > POLL_ANSWER_MAX
              ? fieldMessage("answers", "too_long")
              : null;
          const number = index + 1;
          return (
            <FormField
              key={index}
              id={id}
              label={t("poll.answer", { number })}
              error={error}
            >
              <span className="lr-poll-form-answer">
                <Input
                  id={id}
                  value={answer}
                  autoComplete="off"
                  invalid={error !== null}
                  aria-describedby={fieldDescription(id, { error })}
                  onChange={(event) => setAnswer(index, event.target.value)}
                  onKeyDown={enterTo(index + 1)}
                />
                {index >= POLL_ANSWERS_MIN ? (
                  <button
                    type="button"
                    className="lr-composer-icon"
                    aria-label={t("poll.removeAnswer", { number })}
                    title={t("poll.removeAnswer", { number })}
                    onClick={() =>
                      changeFields(
                        answers.filter((_, at) => at !== index),
                        index - 1,
                      )
                    }
                  >
                    <CloseIcon size={14} />
                  </button>
                ) : null}
              </span>
            </FormField>
          );
        })}
        {answers.length < POLL_ANSWERS_MAX ? (
          <Button
            size="sm"
            variant="ghost"
            className="lr-poll-form-add"
            icon={<PlusIcon size={14} />}
            onClick={() => changeFields([...answers, ""], answers.length)}
          >
            {t("poll.addAnswer")}
          </Button>
        ) : null}
        <Switch
          label={t("poll.multiple")}
          checked={multiple}
          onChange={(event) => setMultiple(event.target.checked)}
        />
        <FormField id={durationId} label={t("poll.duration")}>
          <Select
            id={durationId}
            value={hours}
            onChange={(event) =>
              setHours(Number(event.target.value) as NewPoll["duration_hours"])
            }
          >
            {POLL_HOURS.map((option) => (
              <option key={option} value={option}>
                {t(LASTS[option])}
              </option>
            ))}
          </Select>
        </FormField>
        <FormError
          message={errors.form ?? otherError ?? null}
          reference={errors.reference}
        />
      </form>
    </Modal>
  );
}
