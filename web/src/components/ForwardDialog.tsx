// "Nachricht weiterleiten" (GEL-151): up to five conversations the user
// writes in, with a comment that follows the message as one of its own.

import { useQueryClient } from "@tanstack/react-query";
import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type FormEvent,
} from "react";

import { fieldMessage } from "../auth/rules.ts";
import { takeStamp, useUserId } from "../auth/scope.ts";
import { useDms } from "../dms/queries.ts";
import { useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import {
  deliver,
  forwardConversations,
  MAX_FORWARD_TARGETS,
  newDelivery,
  type Conversation,
  type Delivery,
} from "../messages/forward.ts";
import { useReadState } from "../messages/readState.ts";
import { normaliseContent, validateContent } from "../messages/rules.ts";
import { useServerDetails, useServers } from "../servers/queries.ts";
import { copyLink } from "./copyLink.ts";
import {
  closeForward,
  useForwardTarget,
  type ForwardTarget,
} from "./forwardTarget.ts";
import { CloseIcon, LinkIcon } from "./Icons.tsx";
import { Modal } from "./Modal.tsx";
import { Picker, type PickerOption } from "./Picker.tsx";
import { EntryIcon } from "./QuickSwitcher.tsx";
import { rankEntries } from "./quickSwitch.ts";
import { SubmitButton } from "./SubmitButton.tsx";
import { notify, notifyError } from "./toasts.ts";
import { Button } from "./ui/Button.tsx";
import { fieldDescription } from "./ui/fieldDescription.ts";
import { FormField } from "./ui/FormField.tsx";
import { Textarea } from "./ui/Textarea.tsx";
import "./forward.css";

/** The app's one forward dialog, opened by `openForward`. */
export function ForwardHost() {
  const target = useForwardTarget((state) => state.target);
  // Not carried over to the next account signed in.
  useEffect(() => closeForward, []);
  return <ForwardDialog target={target} onClose={closeForward} />;
}

export function ForwardDialog({
  target,
  onClose,
}: {
  /** What is forwarded; `null` closes the dialog. */
  target: ForwardTarget | null;
  onClose: () => void;
}) {
  const t = useT(chat);
  return (
    <Modal open={target !== null} onClose={onClose} title={t("forward.title")}>
      {target ? (
        <ForwardForm key={target.id} target={target} onClose={onClose} />
      ) : null}
    </Modal>
  );
}

type Chosen = { to: Conversation; delivery: Delivery };

const nameOf = (entry: Conversation) =>
  entry.kind === "text" ? `#${entry.label}` : entry.label;

function ForwardForm({
  target,
  onClose,
}: {
  target: ForwardTarget;
  onClose: () => void;
}) {
  const t = useT(chat);
  const client = useQueryClient();
  const commentId = useId();
  const conversations = useConversations(target);
  const [query, setQuery] = useState("");
  const [chosen, setChosen] = useState<Chosen[]>([]);
  const [comment, setComment] = useState("");
  const [sending, setSending] = useState(false);
  // Closed while it sends: the rest still goes, and a toast says what failed.
  const closed = useRef(false);
  useEffect(() => {
    closed.current = false;
    return () => {
      closed.current = true;
    };
  }, []);

  const full = chosen.length >= MAX_FORWARD_TARGETS;
  const failureOf = ({ to, delivery }: Chosen) =>
    t(delivery.forwarded ? "forward.commentFailed" : "forward.failed", {
      name: nameOf(to),
      reason: delivery.error ?? "",
    });
  const isChosen = (entry: Conversation) =>
    chosen.some(({ to }) => to.id === entry.id);
  const drop = (entry: Conversation) =>
    setChosen((rows) => rows.filter(({ to }) => to.id !== entry.id));
  const toggle = (entry: Conversation) => {
    if (isChosen(entry)) return drop(entry);
    const delivery = newDelivery(entry.target.channelId);
    setChosen((rows) => [...rows, { to: entry, delivery }]);
    setQuery("");
  };
  const options = rankEntries(conversations, query).map(
    (entry): PickerOption<Conversation> => {
      const checked = isChosen(entry);
      return {
        id: entry.id,
        value: entry,
        label: nameOf(entry),
        detail: entry.detail,
        icon: <EntryIcon entry={entry} />,
        checked,
        disabled: full && !checked,
      };
    },
  );

  const text = normaliseContent(comment);
  const code = text ? validateContent(comment) : null;
  const commentError = code ? fieldMessage("content", code) : undefined;

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (sending || commentError || chosen.length === 0) return;
    setSending(true);
    const stamp = takeStamp();
    let left = chosen;
    for (const { to, delivery } of chosen) {
      const rest = await deliver(client, stamp, target.id, text, delivery);
      left = left.flatMap((row) =>
        row.to.id !== to.id ? [row] : rest ? [{ to, delivery: rest }] : [],
      );
      setChosen(left);
    }
    setSending(false);
    if (left.length === 0) {
      notify(t("forward.done"));
      if (!closed.current) onClose();
    } else if (closed.current)
      for (const row of left) notifyError(new Error(failureOf(row)));
  };

  return (
    <form
      className="forward-form"
      onSubmit={(event) => void submit(event)}
      noValidate
    >
      <p className="forward-quote">
        <b>{target.author}</b> {target.excerpt}
      </p>
      <Picker
        label={t("forward.search")}
        placeholder={t("forward.searchPlaceholder")}
        query={query}
        onQuery={setQuery}
        options={options}
        onPick={(option) => toggle(option.value)}
        busy={sending}
        empty={
          query.trim()
            ? t("forward.empty", { query: query.trim() })
            : t("forward.none")
        }
      />
      {chosen.length > 0 ? (
        <ul className="forward-chosen" aria-label={t("forward.chosen")}>
          {chosen.map(({ to }) => (
            <li key={to.id}>
              <span>{nameOf(to)}</span>
              <button
                type="button"
                disabled={sending}
                aria-label={t("forward.drop", { name: nameOf(to) })}
                onClick={() => drop(to)}
              >
                <CloseIcon size={13} />
              </button>
            </li>
          ))}
        </ul>
      ) : null}
      <p role="status" className={full ? "ui-hint" : "sr-only"}>
        {full ? t("forward.limit", { max: MAX_FORWARD_TARGETS }) : null}
      </p>
      <FormField
        id={commentId}
        label={t("forward.comment")}
        error={commentError}
      >
        <Textarea
          id={commentId}
          rows={2}
          value={comment}
          disabled={sending}
          onChange={(event) => setComment(event.target.value)}
          invalid={Boolean(commentError)}
          aria-describedby={fieldDescription(commentId, {
            error: commentError,
          })}
        />
      </FormField>
      <ul role="alert" className="forward-failures">
        {chosen.map((row) =>
          row.delivery.error ? (
            <li key={row.to.id} className="ui-field-error">
              {failureOf(row)}
            </li>
          ) : null,
        )}
      </ul>
      <div className="forward-actions">
        <Button
          variant="ghost"
          onClick={() => void copyLink(target.path, target.id)}
        >
          <LinkIcon size={16} />
          {t("link.copy")}
        </Button>
        <SubmitButton
          pending={sending}
          pendingLabel={t("row.sending")}
          disabled={chosen.length === 0 || Boolean(commentError)}
        >
          {t("forward.send")}
        </SubmitButton>
      </div>
    </form>
  );
}

/** Where the message can go, the conversation with the newest message
 * first. */
function useConversations({ files, textOnly }: ForwardTarget): Conversation[] {
  const userId = useUserId();
  const { data: servers } = useServers();
  const details = useServerDetails((servers ?? []).map((server) => server.id));
  const { data: dms } = useDms();
  const { data: read } = useReadState();
  return useMemo(
    () =>
      forwardConversations({
        servers: servers ?? [],
        details,
        dms: dms ?? [],
        latest: new Map(
          read?.map((row) => [row.channel_id, row.latest_order ?? -1]),
        ),
        userId,
        files,
        textOnly,
      }),
    [servers, details, dms, read, userId, files, textOnly],
  );
}
