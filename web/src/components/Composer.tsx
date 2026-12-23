// The message composer: draft, attachments, GIFs, mentions, and the
// optimistic send.

import {
  useCallback,
  useEffect,
  useEffectEvent,
  useId,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
  useState,
  type ChangeEvent,
  type FormEvent,
  type KeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type Ref,
  type RefObject,
} from "react";
import { flushSync } from "react-dom";
import {
  setReplyNotify,
  setReplyTarget,
  useReplyCheck,
  useReplyTarget,
} from "../messages/replyTarget.ts";
import { loadDraft, useChatDraft } from "../messages/drafts.ts";
import {
  takeMention,
  useMentionRequest,
  type MentionRequest,
} from "../people/requests.ts";
import { recordEmojiUse } from "../messages/emojiUsage.ts";
import { fieldMessage } from "../auth/rules.ts";
import {
  commandName,
  commandsIn,
  literalDraft,
  planDraft,
  type Plan,
} from "../messages/commands.ts";
import { massMentionReach, type Reach } from "../messages/massMention.ts";
import { discardAttempt, type SendAttempt } from "../messages/pending.ts";
import { useSendMessage } from "../messages/queries.ts";
import { fitFiles } from "../messages/attachmentFit.ts";
import { useAttachmentLimits } from "../messages/attachmentLimits.ts";
import { fileNameOf } from "../messages/fileName.ts";
import { moveMarks, shrinkPicture } from "../messages/pictures.ts";
import { isSpoiler } from "../messages/spoilers.ts";
import { AttachmentDialog } from "./AttachmentDialog.tsx";
import {
  carriesFiles,
  droppedFiles,
  pastedFiles,
} from "../messages/clipboard.ts";
import {
  CONTENT_MAX,
  formatSize,
  validateAttachment,
  validateAttachmentSet,
  validateContent,
} from "../messages/rules.ts";
import { gifLabel, type GifPick } from "../gifs/api.ts";
import { useGifStatus } from "../gifs/queries.ts";
import GifPicker, { GifImage } from "./GifPicker.tsx";
import { NewMessageDialog } from "./NewMessageDialog.tsx";
import { capByPane, sizeByDraft, type DraftHeight } from "./composerHeight.ts";
import { enterSends } from "./composerEnter.ts";
import {
  focusComposer,
  mayFocusOnOpen,
  registerComposer,
  type ComposerTool,
} from "./composerFocus.ts";
import { DraftField } from "./DraftField.tsx";
import { EmojiPickerLoader } from "./ReactionBar.tsx";
import { useServerEmoji } from "./serverEmojiContext.ts";
import { emojiForDraft } from "../messages/emojiCodes.ts";
import { Modal } from "./Modal.tsx";
import {
  CloseIcon,
  FileIcon,
  PaperclipIcon,
  PencilIcon,
  PollIcon,
  ReplyIcon,
  SendIcon,
  SmileIcon,
  WarningIcon,
} from "./Icons.tsx";
import { useMentions, useNamed } from "./mentionContext.ts";
import { moveFocus } from "./menuKeys.ts";
import { personName } from "./personName.ts";
import { PollDialog } from "./PollDialog.tsx";
import { useEmojiConversion, useWhenReady } from "./useEmojiConversion.ts";
import { useSuggestions } from "./useSuggestions.tsx";
import { fromWire, toWire, withTokens } from "../messages/mentions.ts";
import {
  pasteTooLong,
  plainLineBreaks,
  textFile,
} from "../messages/textFile.ts";
import { type ComposerHandle } from "./messagePaneContext.ts";
import { T, useT } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { Button } from "./ui/Button.tsx";
import { Switch } from "./ui/Switch.tsx";
import { FieldShell } from "./ui/FieldShell.tsx";
import { Textarea } from "./ui/Textarea.tsx";
import { useInterfacePreferences } from "../interface/preferences.ts";
import { useReducedMotion } from "../interface/useReducedMotion.ts";
import { useFormatting } from "./useFormatting.tsx";
import { PictureEditor } from "./PictureEditor.tsx";
import { useEditable } from "./useEditable.ts";
import { useMediaQuery } from "./useMediaQuery.ts";
import { useFileNote } from "./useFileNote.ts";
import type { TextCommands } from "./useTextCommands.ts";
import { usePresenceStore } from "../ws/live.ts";
import { useScheduling } from "../scheduled/schedule.ts";
import { holdLongText, takeShare, useLanding } from "../share/landing.ts";
import { ScheduleSend } from "../scheduled/ScheduleSend.tsx";
import { TimeDialog as ScheduleDialog } from "../scheduled/TimeDialog.tsx";
import { SchedulingProgress } from "../scheduled/SchedulingProgress.tsx";
import { VoiceRecorder } from "./VoiceRecorder.tsx";

export function Composer({
  handle,
  channelId,
  channelName,
  canSend,
  readOnlyNote,
  preview = false,
  canSendFiles,
  textOnly = false,
  mention,
  voice = false,
  author,
  attempts,
  onSent,
  onShowAttempt,
  onEditLast,
  textCommands,
  serverId,
  onDraftChange,
  onDraftStop,
}: {
  handle: Ref<ComposerHandle>;
  channelId: string;
  channelName: string;
  canSend: boolean;
  /** Why the user does not write here, in place of the field; by default
   * "Du kannst in diesem Kanal nicht schreiben." */
  readOnlyNote?: string;
  /** A role preview where the role would write (GEL-110): the field shows,
   * disabled, above `readOnlyNote`. Only where `canSend` is false. */
  preview?: boolean;
  canSendFiles: boolean;
  /** A message request (#563) takes text alone: no poll and no GIF. Files
   * go by `canSendFiles`. */
  textOnly?: boolean;
  /** Before the name in "Message to …": nothing for a voice channel's chat. */
  mention: "#" | "@" | "";
  /** A voice channel's chat (GEL-512): its column is narrow, so the field
   *  shows only "Message"; the label keeps the channel's name. */
  voice?: boolean;
  author: { id: string; name: string; avatar_url: string | null } | null;
  attempts: SendAttempt[];
  /** A message left: the list shows the end, where it appears. */
  onSent: () => void;
  /** Scrolls to the row of a send that did not go through. */
  onShowAttempt: (id: string) => void;
  /** ↑ in the empty field: open my last message's editor; false when there
   *  is none. */
  onEditLast?: () => boolean;
  /** What "s/old/new" and "+👍" do here. */
  textCommands?: TextCommands;
  /** The channel's server; none for a DM. */
  serverId?: string;
  onDraftChange?: (value: string) => void;
  onDraftStop?: () => void;
}) {
  const t = useT(chat);
  const send = useSendMessage(
    channelId,
    author ?? { id: "", name: "", avatar_url: null },
  );
  const [savedDraft, updateDraft, previews] = useChatDraft(
    author?.id ?? "",
    channelId,
  );
  const limits = useAttachmentLimits(author?.id ?? "");
  const draft = savedDraft.text;
  const files = savedDraft.files;
  const attachedGif = savedDraft.gif;
  const reducedMotion = useReducedMotion();
  const setDraft = (text: string) => updateDraft({ text });
  const setFiles = (files: File[]) => updateDraft({ files });
  // The files left out last, and why (GEL-8: it does not stay for good).
  const fileNote = useFileNote();
  const [emojiOpen, setEmojiOpen] = useState(false);
  /** What the GIF picker opens with in its search; null while closed. */
  const [gifSearch, setGifSearch] = useState<string | null>(null);
  /** Whom "/msg" names; null while its dialog is closed. */
  const [writeTo, setWriteTo] = useState<string | null>(null);
  /** "Umfrage erstellen": the question it opens with, and which opening. */
  const [poll, setPoll] = useState({ question: "", open: false, times: 0 });
  const openPoll = (question: string) =>
    setPoll(({ times }) => ({ question, open: true, times: times + 1 }));
  const canPoll = !textOnly;
  const gifs = useGifStatus();
  // Hidden until the server answers, and in a message request; switched
  // off, the button says so (GEL-219).
  const gifStatus = textOnly ? undefined : gifs.data?.enabled;
  const gifsEnabled = gifStatus === true;
  const gifsOff = gifStatus === false;
  const gifBlocked = gifsOff
    ? t("composer.gifsOff")
    : files.length > 0
      ? t("composer.gifWithFiles")
      : undefined;
  const replyTarget = useReplyTarget(channelId);
  useReplyCheck(channelId);
  const replied = replyTarget?.original;
  const composerInput = useRef<HTMLTextAreaElement>(null);
  const composerForm = useRef<HTMLFormElement>(null);
  const keepKeyboard = useRef(false);
  const revealComposerFocus = useCallback(() => {
    const form = composerForm.current;
    const pane = form?.closest<HTMLElement>(".lr-message-pane");
    const focused = document.activeElement;
    if (
      !form ||
      !pane ||
      !(focused instanceof HTMLElement) ||
      !form.contains(focused)
    )
      return;
    const boundary = pane.getBoundingClientRect();
    const target = focused.getBoundingClientRect();
    const focusMargin = 4;
    if (target.bottom + focusMargin > boundary.bottom)
      pane.scrollTop += target.bottom + focusMargin - boundary.bottom;
    else if (target.top - focusMargin < boundary.top)
      pane.scrollTop -= boundary.top - target.top + focusMargin;
  }, []);
  // "Antworten" moves the keyboard to the field it fills; a reply that comes
  // back with a stored draft does not.
  const focusReply = useEffectEvent(() => {
    if (!replyTarget?.unchecked)
      composerInput.current?.focus({ preventScroll: true });
  });
  const repliedId = replied?.id;
  useEffect(() => {
    if (repliedId) focusReply();
  }, [repliedId]);
  // The shell hands letters typed on the page to this field (GEL-143).
  // Their shortcuts do what the buttons do, and nothing where those are off.
  const attachInput = useRef<HTMLInputElement>(null);
  const openTool = useEffectEvent((tool: ComposerTool) => {
    if (tool === "attach") {
      if (canSendFiles) attachInput.current?.click();
    } else if (tool === "emoji") {
      setGifSearch(null);
      setEmojiOpen(true);
    } else if (gifsEnabled && !gifBlocked) {
      setEmojiOpen(false);
      setGifSearch("");
    }
  });
  useLayoutEffect(() => {
    const input = composerInput.current;
    return input
      ? registerComposer(input, (tool) => openTool(tool))
      : undefined;
  }, [canSend]);
  // Opening a conversation puts the keyboard here, to write at once. In
  // the next frame: the quick switcher that opened it gives focus back to
  // its opener as it closes.
  useEffect(() => {
    if (!canSend) return;
    const frame = requestAnimationFrame(() => {
      if (mayFocusOnOpen(window)) focusComposer();
    });
    return () => cancelAnimationFrame(frame);
  }, [channelId, canSend]);
  // Toolbar/read-state changes can move a focused form without resizing it.
  useLayoutEffect(revealComposerFocus, [revealComposerFocus]);
  useLayoutEffect(() => {
    const form = composerForm.current;
    const pane = form?.closest<HTMLElement>(".lr-message-pane");
    if (!form || !pane) return;
    // The field grows with its draft up to half the conversation.
    const resized = () => {
      capByPane(form, pane);
      revealComposerFocus();
    };
    const observer = new ResizeObserver(resized);
    observer.observe(form);
    observer.observe(pane);
    resized();
    return () => observer.disconnect();
  }, [canSend, revealComposerFocus]);
  // chat.css sizes the field by its draft. Browsers without field-sizing
  // (Firefox, Safari before 26.2) get the same height from composerHeight.
  const draftHeight = useRef<DraftHeight | null>(null);
  useLayoutEffect(() => {
    const input = composerInput.current;
    const form = composerForm.current;
    if (!input || !form) return;
    const sizing = sizeByDraft(window, input, form);
    draftHeight.current = sizing;
    return () => {
      draftHeight.current = null;
      sizing?.stop();
    };
  }, [canSend]);
  useLayoutEffect(() => draftHeight.current?.fit(), [draft, canSend]);
  const { members, mentionable, roles, channels, me, keywords } = useMentions();
  // A paste over the limit, held back until the user says what to do with
  // it. The next edit or send drops it, and so does another conversation.
  const [pasted, setPasted] = useState<{
    channelId: string;
    text: string;
  } | null>(null);
  // A shared text over the limit (GEL-348) waits the same way, but only the
  // answer ends its wait.
  const longShare = useLanding(({ long }) =>
    long?.channelId === channelId && long.userId === author?.id
      ? long.text
      : null,
  );
  const longPaste = pasted?.channelId === channelId ? pasted.text : longShare;
  const settleLongPaste = () => {
    if (pasted?.channelId === channelId) setPasted(null);
    else holdLongText(null);
  };
  // The message that waits for "Senden" or "Planen" in the question whether
  // it should notify so many people; the next edit drops it.
  const [asked, setAsked] = useState<{
    channelId: string;
    draft: string;
    plan: Plan;
    reach: Reach;
    /** When it is to go out; none sends it now. */
    sendAt?: Date;
    /** Counts the times it was asked. */
    n: number;
  } | null>(null);
  if (asked && (asked.channelId !== channelId || asked.draft !== draft))
    setAsked(null);
  const commands = commandsIn({ gifs: gifsEnabled, polls: canPoll });
  const suggestions = useSuggestions(
    draft,
    (text, caret) => {
      // At once: a key typed before the next frame would land first, and the
      // caret then jump back before it.
      flushSync(() => setDraft(text));
      composerInput.current?.setSelectionRange(caret, caret);
      setPasted(null);
      onDraftChange?.(text);
    },
    commands,
  );
  // The field shows `@Name`, `#name` and `:name:`; what is sent and counted
  // is `<@id>`, `<#id>` and the emoji.
  const serverEmoji = useServerEmoji();
  const emojiCodes = useEmojiConversion(draft, serverEmoji);
  const named = useNamed(draft, suggestions.picked);
  const planOf = (text: string) =>
    planDraft(
      text,
      commands,
      (typed) =>
        emojiCodes.convert(
          typed === draft
            ? withTokens(draft, named)
            : toWire(typed, members, roles, suggestions.picked, channels),
        ),
      files.length > 0 || attachedGif !== undefined,
    );
  const isEmpty = (text: string) => text.trim().length === 0;
  const errorOf = (plan: Plan) =>
    plan.kind !== "send" ||
    plan.text.length === 0 ||
    (isEmpty(plan.text) && attachedGif)
      ? null
      : validateContent(plan.text);
  const plan = planOf(draft);
  const wire = plan.kind === "send" ? plan.text : "";
  const error = errorOf(plan);
  const remaining = CONTENT_MAX - Array.from(normalisedLength(wire)).length;
  // One offer at a time: the paste just held back, else the draft.
  const offer =
    longPaste !== null
      ? "paste"
      : error === "too_long" &&
          canSendFiles &&
          !attachedGif &&
          !commandName(draft)
        ? "draft"
        : null;
  const scheduling = useScheduling(channelId);
  const [pickingTime, setPickingTime] = useState(false);
  /** The channels whose picked pictures are being made smaller, once for
   *  each time some were picked. */
  const [shrinking, setShrinking] = useState<readonly string[]>([]);
  const blocked = (plan: Plan) =>
    !canSend ||
    !author ||
    // Its pictures are still to come.
    shrinking.includes(channelId) ||
    // What is here is being scheduled: it must not go out as well.
    scheduling.running !== undefined ||
    plan.kind === "incomplete" ||
    (plan.kind === "send" &&
      (Boolean(errorOf(plan)) ||
        (files.length > 0 && !canSendFiles) ||
        (isEmpty(plan.text) && files.length === 0 && !attachedGif)));
  const disabled = blocked(plan);
  // Only a message can wait, not what a command does.
  const unschedulable = disabled || plan.kind !== "send";

  /** Add files to the composer's files, as far as they fit. One note names
   *  every file left out, and the `folders` a drop brought along. Returns
   *  the files the draft holds now. */
  const addFiles = (next: File[], folders = 0): File[] => {
    fileNote.close();
    // As the draft is now: pictures made smaller first come later.
    const { files, gif } = loadDraft(author?.id ?? "", channelId);
    if (gif) {
      if (next.length > 0 || folders > 0)
        fileNote.show(t("composer.filesWithGif"));
      return files;
    }
    const { kept, notes } = fitFiles(files, next, limits);
    if (folders > 0) notes.unshift(t("composer.folder"));
    if (notes.length > 0) fileNote.show(notes.join(" "));
    setFiles(kept);
    return kept;
  };
  /** Pictures from the photo picker and the camera, made smaller first where
   *  this device saves data. */
  const addMedia = async (picked: File[]) => {
    if (!useInterfacePreferences.getState().uploadSaver) {
      addFiles(picked);
      return;
    }
    setShrinking((channels) => [...channels, channelId]);
    // One after the other: each is large in memory while it is open.
    const smaller: File[] = [];
    for (const file of picked) smaller.push(await shrinkPicture(file));
    setShrinking((channels) =>
      channels.toSpliced(channels.indexOf(channelId), 1),
    );
    addFiles(smaller);
  };
  /** Puts an edited picture in the place of `file`; says why it cannot. */
  const replaceFile = (file: File, edited: File): string | null => {
    const { files } = loadDraft(author?.id ?? "", channelId);
    const next = files.map((other) => (other === file ? edited : other));
    const over =
      validateAttachment({ name: edited.name, size: edited.size }, limits) ??
      validateAttachmentSet(next, limits);
    if (over) return fieldMessage(over.field, over.code, limits);
    moveMarks(file, edited);
    setFiles(next);
    return null;
  };
  const removeFile = (index: number) => {
    fileNote.close();
    setFiles(files.filter((_, i) => i !== index));
  };
  /** The draft over the limit becomes message.txt and leaves the field to a
   *  short comment. A file that does not fit leaves the draft as it is. */
  const draftToFile = () => {
    const file = textFile(draft);
    if (!addFiles([file]).includes(file)) return;
    setDraft("");
    onDraftStop?.();
    composerInput.current?.focus();
  };
  // The file whose name or alt text is being written.
  const [editing, setEditing] = useState<File | null>(null);
  // The picture being cropped or turned, straight from the tray.
  const [cropping, setCropping] = useState<File | null>(null);

  // Files dropped anywhere on the conversation attach like the paperclip.
  const [dropping, setDropping] = useState(false);
  const attachDropped = useEffectEvent((next: File[], folders: number) => {
    addFiles(next, folders);
    composerInput.current?.focus();
  });
  useEffect(() => {
    const pane = composerForm.current?.closest<HTMLElement>(".lr-message-pane");
    if (!pane || !canSendFiles) return;
    // enter/leave fire for every child the pointer crosses.
    let depth = 0;
    const show = (on: boolean) => {
      pane.classList.toggle("is-drop-target", on);
      setDropping(on);
    };
    const enter = (event: DragEvent) => {
      if (!carriesFiles(event.dataTransfer)) return;
      event.preventDefault();
      depth += 1;
      show(true);
    };
    const over = (event: DragEvent) => {
      if (!carriesFiles(event.dataTransfer) || !event.dataTransfer) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = "copy";
    };
    const leave = (event: DragEvent) => {
      if (!carriesFiles(event.dataTransfer)) return;
      depth = Math.max(0, depth - 1);
      if (depth === 0) show(false);
    };
    const drop = (event: DragEvent) => {
      if (!carriesFiles(event.dataTransfer)) return;
      event.preventDefault();
      depth = 0;
      show(false);
      const { files, folders } = droppedFiles(event.dataTransfer);
      if (files.length > 0 || folders > 0) attachDropped(files, folders);
    };
    pane.addEventListener("dragenter", enter);
    pane.addEventListener("dragover", over);
    pane.addEventListener("dragleave", leave);
    pane.addEventListener("drop", drop);
    return () => {
      pane.removeEventListener("dragenter", enter);
      pane.removeEventListener("dragover", over);
      pane.removeEventListener("dragleave", leave);
      pane.removeEventListener("drop", drop);
      show(false);
    };
  }, [canSend, canSendFiles]);

  /** Whom `text` notifies all at once, where the user is asked first. Who
   * will be online when it goes out `later` is not known. */
  const reachOf = (text: string, later = false): Reach | null =>
    keywords && serverId !== undefined
      ? massMentionReach(text, {
          memberCount: members.length,
          audience: mentionable,
          me,
          online: later
            ? undefined
            : usePresenceStore.getState().byServer[serverId],
        })
      : null;
  const ask = (plan: Plan, reach: Reach, sendAt?: Date) =>
    setAsked((was) => ({
      channelId,
      draft,
      plan,
      reach,
      sendAt,
      n: (was?.n ?? 0) + 1,
    }));
  const submit = (plan: Plan, confirmed = false) => {
    if (blocked(plan)) return;
    const reach =
      plan.kind === "send" && !confirmed ? reachOf(plan.text) : null;
    if (reach) {
      ask(plan, reach);
      return;
    }
    setAsked(null);
    switch (plan.kind) {
      case "unknown":
        if (!composerInput.current) return;
        composerInput.current.focus();
        suggestions.reopen(composerInput.current);
        return;
      case "send":
        send.mutate({
          content: plan.text,
          files,
          gif: attachedGif,
          replyTo: replyTarget,
        });
        onSent();
        updateDraft({ text: "", files: [], gif: undefined, reply: undefined });
        fileNote.close();
        break;
      case "gif":
        setGifSearch(plan.search);
        setDraft("");
        break;
      case "message":
        setWriteTo(plan.name);
        setDraft("");
        break;
      case "replace":
        if (!textCommands?.replace(plan.find, plan.by)) return;
        setDraft("");
        break;
      case "react":
        if (!textCommands?.react(plan.emoji)) return;
        setDraft("");
        break;
      case "poll":
        openPoll(plan.question);
        setDraft("");
        break;
    }
    setPasted(null);
    onDraftStop?.();
    if (keepKeyboard.current) composerInput.current?.focus();
    keepKeyboard.current = false;
  };

  // A tap on "Senden" would move focus to the button and close the on-screen
  // keyboard after every message.
  const holdKeyboard = (event: ReactPointerEvent) => {
    keepKeyboard.current =
      event.pointerType !== "mouse" &&
      document.activeElement === composerInput.current;
    if (keepKeyboard.current) event.preventDefault();
  };

  const submitReady = useWhenReady(
    emojiCodes.ready,
    `${channelId} ${draft}`,
    () => submit(plan),
  );
  /** Enter on a command of the list. */
  const runCommand = (text: string): boolean => {
    const plan = planOf(text);
    if (!emojiCodes.ready || blocked(plan)) return false;
    submit(plan);
    return true;
  };

  // Why the last scheduling failed, also one from before this composer.
  const { failure, takeFailure } = scheduling;
  const sayFailure = useEffectEvent((text: string) => {
    fileNote.show(text);
    takeFailure();
  });
  useEffect(() => {
    if (failure !== undefined) sayFailure(failure);
  }, [failure]);
  const scheduleAt = useRef<Date>(null);
  const schedule = (confirmed = false) => {
    const sendAt = scheduleAt.current;
    if (unschedulable || attachedGif || !sendAt) return;
    const reach = confirmed ? null : reachOf(wire, true);
    if (reach) {
      // The menu or the dialog gives focus back first, see below.
      requestAnimationFrame(() => ask(plan, reach, sendAt));
      return;
    }
    setAsked(null);
    void scheduling.schedule(wire, sendAt);
    fileNote.close();
    setPasted(null);
    onDraftStop?.();
    // The menu or the dialog gives focus back to its button first, which
    // has nothing to schedule next.
    if (keepKeyboard.current || !window.matchMedia("(pointer: coarse)").matches)
      requestAnimationFrame(() => composerInput.current?.focus());
    keepKeyboard.current = false;
  };
  const scheduleReady = useWhenReady(
    emojiCodes.ready,
    `${channelId} ${draft}`,
    () => schedule(),
  );

  const scheduleFor = (sendAt: Date) => {
    scheduleAt.current = sendAt;
    scheduleReady();
  };

  const pickGif = (pick: GifPick) => {
    setGifSearch(null);
    if (!canSend || !author) return;
    if (!isEmpty(draft) || attachedGif) {
      updateDraft({ gif: pick });
      fileNote.close();
      composerInput.current?.focus();
      return;
    }
    send.mutate({ content: "", gif: pick, replyTo: replyTarget });
    onSent();
    setReplyTarget(channelId, null);
    composerInput.current?.focus();
  };
  // "Bearbeiten" on a row that was not sent, and "Abbrechen" of its upload:
  // its text, files and reply come back here, after anything written since,
  // which must not be lost.
  useImperativeHandle(handle, () => ({
    takeBack: (attempt) => {
      // A message takes one GIF or files, and only so many: neither what
      // is here nor what comes back must be lost.
      const taken = attempt.gif
        ? attachedGif !== undefined || files.length > 0
        : attempt.files.length > 0 &&
          (attachedGif !== undefined ||
            (files.length > 0 &&
              validateAttachmentSet([...files, ...attempt.files], limits) !==
                null));
      if (taken) {
        fileNote.show(t("composer.takeBackBlocked"));
        return;
      }
      const text = fromWire(
        attempt.content,
        members,
        roles,
        channels,
        serverEmoji,
      );
      setDraft(draft.trim() ? `${draft}\n${text}` : literalDraft(text));
      setPasted(null);
      addFiles(attempt.files);
      if (attempt.gif) updateDraft({ gif: attempt.gif });
      const { reply } = attempt;
      if (reply?.author && !replyTarget)
        updateDraft({
          reply: {
            original: { ...reply, author: reply.author },
            notify: attempt.replyMention,
            // It may be deleted since (`useReplyCheck`).
            unchecked: true,
          },
        });
      discardAttempt(attempt.id);
      composerInput.current?.focus();
    },
  }));
  // Queued ones go by themselves once the connection is back.
  const unsent = attempts.filter((attempt) => attempt.status === "failed");

  /** `inserted` gets the draft up to the caret. */
  const insertText = (inserted: string | ((before: string) => string)) => {
    const input = composerInput.current;
    const start = input?.selectionStart ?? draft.length;
    const end = input?.selectionEnd ?? draft.length;
    const text =
      typeof inserted === "string" ? inserted : inserted(draft.slice(0, start));
    const next = draft.slice(0, start) + text + draft.slice(end);
    setDraft(next);
    fileNote.close();
    setPasted(null);
    onDraftChange?.(next);
    requestAnimationFrame(() => {
      input?.focus();
      input?.setSelectionRange(start + text.length, start + text.length);
    });
  };

  // "Erwähnen" in a person's menu (GEL-313): `@name ` at the caret, sent
  // as a mention of that person even where two share the name.
  const takeRequest = useEffectEvent((request: MentionRequest) => {
    takeMention();
    const { id, name } = request.person;
    suggestions.remember(name, id);
    insertText((before) =>
      before === "" || /\s$/.test(before) ? `@${name} ` : ` @${name} `,
    );
  });
  useEffect(
    () =>
      useMentionRequest.subscribe(({ request }) => {
        if (request?.channelId === channelId) takeRequest(request);
      }),
    [channelId],
  );

  const pasteToFile = () => {
    if (longPaste === null) return;
    const file = textFile(longPaste);
    // Without room for it, as beside a GIF, the offer stays.
    if (!addFiles([file]).includes(file)) return;
    settleLongPaste();
    composerInput.current?.focus();
  };
  const insertPaste = () => {
    if (longPaste === null) return;
    insertText(longPaste);
    settleLongPaste();
  };

  // What another app shared for this conversation (GEL-348) goes behind the
  // draft. Nothing is sent.
  const given = useLanding((state) => state.given);
  const landShare = useEffectEvent(() => {
    const share = author && takeShare(author.id, channelId);
    if (!share) return;
    if (canSendFiles) {
      if (share.files.length > 0) addFiles(share.files);
    } else if (share.files.length > 0)
      fileNote.show(
        t("composer.notAttached", {
          names: share.files.map(fileNameOf).join(", "),
          reason: t("composer.noFilesHere"),
        }),
      );
    if (!share.text) return;
    const behind = draft.trim() ? `\n${share.text}` : literalDraft(share.text);
    const tooLong = pasteTooLong(draft, draft.length, draft.length, behind);
    if (tooLong && canSendFiles && !attachedGif)
      holdLongText({ userId: author.id, channelId, text: share.text });
    else setDraft(draft.trim() ? draft + behind : behind);
  });
  useEffect(() => {
    if (given && canSend) landShare();
  }, [given, canSend]);

  const formatting = useFormatting(composerInput);
  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (suggestions.onKeyDown(event, runCommand) || formatting.onKeyDown(event))
      return;
    if (
      event.key === "ArrowUp" &&
      !event.shiftKey &&
      !event.ctrlKey &&
      !event.altKey &&
      !event.metaKey &&
      !event.nativeEvent.isComposing &&
      draft === "" &&
      onEditLast?.()
    ) {
      event.preventDefault();
      return;
    }
    // The note first, the reply with the next Escape.
    if (event.key === "Escape" && fileNote.text !== null) {
      event.preventDefault();
      fileNote.close();
      return;
    }
    if (event.key === "Escape" && replyTarget) {
      event.preventDefault();
      setReplyTarget(channelId, null);
      return;
    }
    if (
      event.key === "Enter" &&
      enterSends(
        {
          shiftKey: event.shiftKey,
          isComposing: event.nativeEvent.isComposing,
          code: event.nativeEvent.code,
          coarsePointer: window.matchMedia("(pointer: coarse)").matches,
        },
        event.currentTarget.value,
        event.currentTarget.selectionStart,
      )
    ) {
      event.preventDefault();
      submitReady();
    }
  };

  if (!canSend) {
    const note = (
      <p className="lr-composer-readonly">
        {readOnlyNote ?? t("composer.readOnly")}
      </p>
    );
    if (!preview) return note;
    const placeholder = voice
      ? t("composer.message")
      : t("composer.messageTo", { target: `${mention}${channelName}` });
    return (
      <div className="lr-composer lr-composer--preview">
        <FieldShell className="lr-composer-field">
          <div className="lr-composer-row">
            <Textarea
              bare
              disabled
              rows={1}
              aria-label={t("composer.messageTo", {
                target: `${mention}${channelName}`,
              })}
              placeholder={placeholder}
            />
          </div>
        </FieldShell>
        {note}
      </div>
    );
  }

  return (
    <>
      <form
        ref={composerForm}
        onFocusCapture={revealComposerFocus}
        onSubmit={(event: FormEvent) => {
          event.preventDefault();
          submitReady();
        }}
        className="lr-composer"
      >
        {unsent.length > 0 ? (
          <div role="alert" className="lr-send-summary">
            <WarningIcon size={14} />
            <span>{t("composer.unsent", { count: unsent.length })}</span>
            <button type="button" onClick={() => onShowAttempt(unsent[0]!.id)}>
              {t("composer.showUnsent")}
            </button>
          </div>
        ) : null}
        {asked ? (
          <MassMentionBar
            // Asked again, it takes the keyboard again.
            key={asked.n}
            reach={asked.reach}
            later={asked.sendAt !== undefined}
            onSend={() => {
              if (asked.sendAt) {
                scheduleAt.current = asked.sendAt;
                schedule(true);
              } else submit(asked.plan, true);
              composerInput.current?.focus();
            }}
            onEdit={() => {
              setAsked(null);
              composerInput.current?.focus();
            }}
          />
        ) : null}
        <label className="sr-only" htmlFor={`compose-${channelId}`}>
          {t("composer.messageTo", { target: `${mention}${channelName}` })}
        </label>
        <FieldShell className="lr-composer-field">
          {replyTarget && replied ? (
            <div className="lr-composer-reply">
              <ReplyIcon size={14} />
              <p>
                <T
                  catalog={chat}
                  k="composer.replyTo"
                  params={{ name: personName(replied.author) }}
                  tags={{ b: (name) => <strong>{name}</strong> }}
                />
                <span className="lr-composer-reply-hint">
                  {" "}
                  {t("composer.replyHint")}
                </span>
              </p>
              {/* Answering oneself notifies nobody (GEL-228). */}
              {replied.author.id !== author?.id ? (
                <label className="lr-composer-reply-notify">
                  <Switch
                    checked={replyTarget.notify}
                    onChange={(event) =>
                      setReplyNotify(channelId, event.currentTarget.checked)
                    }
                  />
                  {t("composer.replyNotify", {
                    name: personName(replied.author),
                  })}
                </label>
              ) : null}
              <button
                type="button"
                onClick={() => {
                  setReplyTarget(channelId, null);
                  composerInput.current?.focus();
                }}
                aria-label={t("composer.cancelReplyLabel")}
                title={t("composer.cancelReplyLabel")}
              >
                <CloseIcon size={14} />
              </button>
            </div>
          ) : null}
          {offer ? (
            <div className="lr-composer-offer">
              <FileIcon size={14} />
              <p role="status">
                {offer === "paste"
                  ? longPaste === longShare
                    ? t("composer.shareTooLong")
                    : t("composer.pasteTooLong")
                  : t("composer.draftTooLong")}
              </p>
              <div className="lr-composer-offer-actions">
                {offer === "paste" ? (
                  <Button size="sm" variant="ghost" onClick={insertPaste}>
                    {t("composer.pasteAnyway")}
                  </Button>
                ) : null}
                <Button
                  size="sm"
                  onClick={offer === "paste" ? pasteToFile : draftToFile}
                >
                  {t("composer.attachAsTextFile")}
                </Button>
              </div>
            </div>
          ) : null}
          {dropping ? (
            <p className="lr-composer-drop" aria-hidden="true">
              {t("composer.dropHint")}
            </p>
          ) : null}
          {files.length > 0 ? (
            <ul
              className="lr-composer-attachments"
              aria-label={t("composer.attachmentsLabel")}
            >
              {files.map((attached, index) => {
                const preview = previews.get(attached);
                const name = fileNameOf(attached);
                return (
                  <li
                    key={`${index}:${attached.name}:${attached.size}:${attached.lastModified}`}
                    className="lr-composer-attachment"
                  >
                    {preview ? (
                      <TrayPicture
                        file={attached}
                        preview={preview}
                        onEdit={() => setCropping(attached)}
                      />
                    ) : null}
                    <div>
                      <p>{name}</p>
                      <p>
                        {formatSize(attached.size)}
                        {isSpoiler(attached)
                          ? ` · ${t("attachment.spoiler")}`
                          : null}
                      </p>
                    </div>
                    <button
                      type="button"
                      onClick={() => setEditing(attached)}
                      aria-label={`${t("composer.editFile")}: ${name}`}
                      title={t("composer.editFile")}
                    >
                      <PencilIcon size={14} />
                    </button>
                    <button
                      type="button"
                      onClick={() => removeFile(index)}
                      aria-label={t("composer.removeFileLabel", { name })}
                      title={t("composer.removeFile")}
                    >
                      <CloseIcon size={14} />
                    </button>
                  </li>
                );
              })}
            </ul>
          ) : null}
          {attachedGif ? (
            <ul
              className="lr-composer-attachments"
              aria-label={t("composer.attachmentsLabel")}
            >
              <li className="lr-composer-attachment">
                <GifImage
                  gif={attachedGif.gif}
                  playing={!reducedMotion}
                  alt=""
                  width={64}
                  height={64}
                  fit="cover"
                />
                <div>
                  <p>{gifLabel(attachedGif.gif)}</p>
                </div>
                <button
                  type="button"
                  onClick={() => {
                    updateDraft({ gif: undefined });
                    fileNote.close();
                    composerInput.current?.focus();
                  }}
                  aria-label={t("composer.removeFileLabel", {
                    name: gifLabel(attachedGif.gif),
                  })}
                  title={t("composer.removeGif")}
                >
                  <CloseIcon size={14} />
                </button>
              </li>
            </ul>
          ) : null}
          {suggestions.list}
          {draft ? formatting.docked : null}
          <div className={`lr-composer-row${draft ? " has-text" : ""}`}>
            {canSendFiles || canPoll ? (
              <AttachPicker
                filesRef={attachInput}
                onFiles={
                  canSendFiles
                    ? (selected, media) => {
                        if (media) void addMedia(selected);
                        else addFiles(selected);
                        if (selected.length > 0) composerInput.current?.focus();
                      }
                    : undefined
                }
                onPoll={canPoll ? () => openPoll("") : undefined}
              />
            ) : null}
            <DraftField
              bare
              ref={composerInput}
              id={`compose-${channelId}`}
              value={draft}
              named={named}
              {...suggestions.fieldProps}
              onChange={(e) => {
                setDraft(e.target.value);
                // The note was read; writing on moves past it.
                fileNote.close();
                setPasted(null);
                onDraftChange?.(e.target.value);
                suggestions.track(e.target);
                formatting.track(e.target);
              }}
              onSelect={(event) => {
                suggestions.fieldProps.onSelect(event);
                formatting.track(event.currentTarget);
              }}
              onBlur={(event) => {
                suggestions.fieldProps.onBlur();
                formatting.onBlur(event);
                onDraftStop?.();
              }}
              onKeyDown={onKeyDown}
              onPaste={(event) => {
                if (!canSendFiles) return;
                const incoming = pastedFiles(event.clipboardData);
                if (incoming.length > 0) {
                  event.preventDefault();
                  addFiles(incoming);
                  return;
                }
                // A GIF is attached: the text could not become a file.
                if (attachedGif) return;
                // As the field will hold it: the caret goes after it.
                const text = plainLineBreaks(
                  event.clipboardData.getData("text/plain"),
                );
                const { selectionStart, selectionEnd } = event.currentTarget;
                // Nothing to offer for a clipboard without text, even
                // over a draft that is too long already.
                if (
                  !text ||
                  !pasteTooLong(draft, selectionStart, selectionEnd, text)
                )
                  return;
                event.preventDefault();
                setPasted({ channelId, text });
              }}
              rows={1}
              placeholder={
                voice
                  ? t("composer.message")
                  : t("composer.messageTo", {
                      target: `${mention}${channelName}`,
                    })
              }
            />
            {formatting.floating}
            {draft ? formatting.button : null}
            <button
              type="button"
              title={t("composer.insertEmoji")}
              aria-label={t("composer.insertEmoji")}
              onClick={() => setEmojiOpen(true)}
              className="lr-composer-icon"
            >
              <SmileIcon size={18} />
            </button>
            {gifsEnabled || gifsOff ? (
              <button
                type="button"
                title={gifBlocked ?? t("composer.sendGif")}
                aria-label={t("composer.sendGif")}
                // Focusable while off, so the reason can be read.
                aria-disabled={gifBlocked ? "true" : undefined}
                aria-description={gifBlocked}
                onClick={gifBlocked ? undefined : () => setGifSearch("")}
                className="lr-composer-icon lr-composer-gif"
              >
                <span aria-hidden="true">GIF{/* i18n-ok */}</span>
              </button>
            ) : null}
            {canSendFiles && author ? (
              <VoiceRecorder
                key={channelId}
                channelId={channelId}
                author={author}
                offered={isEmpty(draft) && files.length === 0 && !attachedGif}
                replyTo={replyTarget}
                field={composerInput}
                onSent={onSent}
              />
            ) : null}
            <ScheduleSend
              disabled={unschedulable}
              withGif={attachedGif !== undefined}
              onPointerDown={holdKeyboard}
              onSchedule={scheduleFor}
              onPick={() => setPickingTime(true)}
            >
              <button
                type="submit"
                disabled={disabled}
                aria-label={t("composer.send")}
                title={t("composer.send")}
                onPointerDown={holdKeyboard}
                className="lr-composer-send"
              >
                <SendIcon size={17} />
              </button>
            </ScheduleSend>
          </div>
        </FieldShell>
        <div className="lr-composer-status" role="status">
          {shrinking.includes(channelId) ? (
            <span>{t("composer.shrinking")}</span>
          ) : null}
          {remaining < 200 ? (
            <span
              className={remaining < 0 ? "lr-field-error" : undefined}
              // Read out only near the limit, not with every letter.
              aria-live={remaining < 20 ? "polite" : "off"}
            >
              {remaining < 0
                ? t("composer.charsOver", { count: -remaining })
                : t("composer.charsLeft", { count: remaining })}
            </span>
          ) : null}
          {/* The offer in the field says it already. */}
          {error && offer !== "draft" ? (
            <span className="lr-field-error">
              {fieldMessage("content", error)}
            </span>
          ) : null}
        </div>
        {scheduling.running ? (
          <SchedulingProgress {...scheduling.running} />
        ) : null}
        {fileNote.text !== null ? (
          <div className="lr-composer-file-error" {...fileNote.holdProps}>
            <p role="alert" className="lr-field-error">
              {fileNote.text}
            </p>
            <button
              type="button"
              onClick={() => {
                fileNote.close();
                composerInput.current?.focus();
              }}
              aria-label={t("composer.dismissFileError")}
              title={t("composer.dismissFileError")}
            >
              <CloseIcon size={14} />
            </button>
          </div>
        ) : null}
      </form>
      {suggestions.dialog}
      {/* Outside the form: Enter in a picker's search would submit it and
          send the half-written draft. */}
      <Modal
        open={emojiOpen}
        onClose={() => setEmojiOpen(false)}
        title={t("composer.insertEmoji")}
        wide
      >
        {emojiOpen ? (
          <EmojiPickerLoader
            onSelect={(emoji, keepOpen) => {
              if (!keepOpen) setEmojiOpen(false);
              recordEmojiUse(emoji, "insert");
              insertText((before) => emojiForDraft(emoji, before));
            }}
          />
        ) : null}
      </Modal>
      {gifsEnabled ? (
        <Modal
          open={gifSearch !== null}
          onClose={() => setGifSearch(null)}
          title={t("composer.sendGif")}
          wide
        >
          {gifSearch !== null ? (
            <GifPicker search={gifSearch} onSelect={pickGif} />
          ) : null}
        </Modal>
      ) : null}
      <NewMessageDialog
        open={writeTo !== null}
        name={writeTo ?? undefined}
        onClose={() => setWriteTo(null)}
      />
      <ScheduleDialog
        open={pickingTime}
        onClose={() => setPickingTime(false)}
        title={t("schedule.menu")}
        confirmLabel={t("schedule.confirm")}
        onConfirm={scheduleFor}
      />
      {canPoll ? (
        <PollDialog
          key={poll.times}
          open={poll.open}
          channelId={channelId}
          question={poll.question}
          onCreated={onSent}
          onClose={() => setPoll((was) => ({ ...was, open: false }))}
        />
      ) : null}
      {editing ? (
        <AttachmentDialog
          file={editing}
          preview={previews.get(editing)}
          onReplace={(edited) => {
            const refused = replaceFile(editing, edited);
            if (refused === null) setEditing(edited);
            return refused;
          }}
          onClose={() => setEditing(null)}
        />
      ) : null}
      {cropping ? (
        <PictureEditor
          file={cropping}
          onApply={(edited) => {
            const refused = replaceFile(cropping, edited);
            // Its place in the tray is new, and what opened this gone.
            if (refused === null)
              requestAnimationFrame(() => composerInput.current?.focus());
            return refused;
          }}
          onClose={() => setCropping(null)}
        />
      ) : null}
    </>
  );
}

/** A picture in the tray; a tap edits it, where that is possible. */
function TrayPicture({
  file,
  preview,
  onEdit,
}: {
  file: File;
  preview: string;
  onEdit: () => void;
}) {
  const t = useT(chat);
  const picture = <img src={preview} alt="" />;
  if (!useEditable(file)) return picture;
  return (
    <button
      type="button"
      className="lr-composer-picture"
      aria-label={`${t("picture.edit")}: ${fileNameOf(file)}`}
      title={t("picture.edit")}
      onClick={onEdit}
    >
      {picture}
    </button>
  );
}

/** "This notifies 40 people." above the field, before an `@everyone` or
 * `@here` goes out (GEL-340) or is scheduled. It has the keyboard: Enter
 * sends. */
function MassMentionBar({
  reach,
  later,
  onSend,
  onEdit,
}: {
  reach: Reach;
  /** It is scheduled, not sent. */
  later: boolean;
  onSend: () => void;
  onEdit: () => void;
}) {
  const t = useT(chat);
  const textId = useId();
  const { count } = reach;
  return (
    <div
      className="lr-composer-ask"
      onKeyDown={(event) => {
        // The Enter that asked, held down, does not answer.
        if (event.key === "Enter" && event.repeat) event.preventDefault();
        if (event.key !== "Escape") return;
        event.preventDefault();
        onEdit();
      }}
    >
      <p id={textId}>
        {reach.exact
          ? t("composer.notifies", { count })
          : t("composer.notifiesUpTo", { count })}
      </p>
      <Button size="sm" variant="ghost" onClick={onEdit}>
        {t("composer.notifiesEdit")}
      </Button>
      <Button
        size="sm"
        variant="primary"
        autoFocus
        aria-describedby={textId}
        onClick={onSend}
      >
        {later ? t("schedule.confirm") : t("composer.notifiesSend")}
      </Button>
    </div>
  );
}

function normalisedLength(raw: string): string {
  return raw.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
}

/** The paperclip (#574): a small menu. On touch screens "Fotos & Videos"
 *  opens the system photo picker (`image/*,video/*`, which Android gives
 *  its photo picker and not the file chooser), "Kamera" takes one picture and
 *  "Video aufnehmen" records one video; "Datei" is the full list of types.
 *  With nothing else to offer, a mouse opens the file dialog at once. */
function AttachPicker({
  filesRef: files,
  onFiles,
  onPoll,
}: {
  /** The input of "Datei": its click opens the file dialog. */
  filesRef: RefObject<HTMLInputElement | null>;
  /** `media`: from the photo picker or the camera, not from "Datei". */
  onFiles?: (files: File[], media: boolean) => void;
  onPoll?: () => void;
}) {
  const t = useT(chat);
  const touch = useMediaQuery("(pointer: coarse)");
  const asMenu = touch || onPoll !== undefined;
  const [open, setOpen] = useState(false);
  const photos = useRef<HTMLInputElement>(null);
  const camera = useRef<HTMLInputElement>(null);
  const video = useRef<HTMLInputElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    menu.current?.querySelector<HTMLElement>("[role=menuitem]")?.focus();
    const away = (event: PointerEvent) => {
      const target = event.target as Node;
      if (menu.current?.contains(target) || toggle.current?.contains(target))
        return;
      setOpen(false);
    };
    document.addEventListener("pointerdown", away);
    return () => document.removeEventListener("pointerdown", away);
  }, [open]);
  const picked = (event: ChangeEvent<HTMLInputElement>) => {
    const selected = Array.from(event.target.files ?? []);
    event.target.value = "";
    onFiles?.(selected, event.target !== files.current);
  };
  const choose = (input: RefObject<HTMLInputElement | null>) => {
    setOpen(false);
    input.current?.click();
  };
  return (
    <span className="lr-composer-attach">
      <input
        ref={files}
        type="file"
        multiple
        className="sr-only"
        tabIndex={-1}
        onChange={picked}
      />
      <input
        ref={photos}
        type="file"
        accept="image/*,video/*"
        multiple
        className="sr-only"
        tabIndex={-1}
        aria-hidden="true"
        onChange={picked}
      />
      <input
        ref={camera}
        type="file"
        accept="image/*"
        capture="environment"
        className="sr-only"
        tabIndex={-1}
        aria-hidden="true"
        onChange={picked}
      />
      <input
        ref={video}
        type="file"
        accept="video/*"
        capture="environment"
        className="sr-only"
        tabIndex={-1}
        aria-hidden="true"
        onChange={picked}
      />
      <button
        ref={toggle}
        type="button"
        title={t(asMenu ? "composer.attachMenu" : "composer.attachFile")}
        aria-label={t(asMenu ? "composer.attachMenu" : "composer.attachFile")}
        aria-haspopup={asMenu ? "menu" : undefined}
        aria-expanded={asMenu ? open : undefined}
        onClick={() => (asMenu ? setOpen((was) => !was) : choose(files))}
        className="lr-composer-icon"
      >
        <PaperclipIcon size={18} />
      </button>
      {open ? (
        <div
          ref={menu}
          role="menu"
          aria-label={t("composer.attachMenu")}
          className="lr-composer-attach-menu"
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              event.preventDefault();
              event.stopPropagation();
              setOpen(false);
              toggle.current?.focus();
            } else if (event.key === "Tab") {
              toggle.current?.focus();
              setOpen(false);
            } else moveFocus(event);
          }}
        >
          {onFiles && touch ? (
            <>
              <button
                type="button"
                role="menuitem"
                onClick={() => choose(photos)}
              >
                <span aria-hidden="true">🖼</span>
                {t("composer.attachPhotos")}
              </button>
              <button
                type="button"
                role="menuitem"
                onClick={() => choose(camera)}
              >
                <span aria-hidden="true">📷</span>
                {t("composer.attachCamera")}
              </button>
              <button
                type="button"
                role="menuitem"
                onClick={() => choose(video)}
              >
                <span aria-hidden="true">🎥</span>
                {t("composer.attachVideo")}
              </button>
            </>
          ) : null}
          {onFiles ? (
            <button type="button" role="menuitem" onClick={() => choose(files)}>
              <PaperclipIcon size={16} />
              {t("composer.attachDocument")}
            </button>
          ) : null}
          {onPoll ? (
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                // The dialog gives the keyboard back to what had it.
                toggle.current?.focus();
                setOpen(false);
                onPoll();
              }}
            >
              <PollIcon size={16} />
              {t("composer.attachPoll")}
            </button>
          ) : null}
        </div>
      ) : null}
    </span>
  );
}
