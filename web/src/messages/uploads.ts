// The files of a message before it exists: each goes up by itself, and the
// message, sent now or scheduled (GEL-96), then names them by id.

import { ApiError } from "../api/client.ts";
import { fieldMessage } from "../auth/rules.ts";
import { altTextOf } from "./altText.ts";
import * as remote from "./api.ts";
import { fileNameOf } from "./fileName.ts";
import { inferContentType, isImageType } from "./rules.ts";
import { isSpoiler } from "./spoilers.ts";
import { fileLabel, voiceOf } from "./voiceMessage.ts";

/** Uploads that arrived, by file. A retry, or a draft taken back from a
 *  failed send, binds them again instead of uploading (and reserving
 *  quota for) the same file twice; an upload waits an hour for its
 *  message on the server, under the name it went up with. One the bind
 *  turns down is forgotten. */
const arrived = new WeakMap<
  File,
  { userId: string; channelId: string; id: string; name: string }
>();

type UploadSteps = {
  userId: string;
  signal: AbortSignal;
  /** Throws once nobody wants the upload any more. */
  check: () => void;
  onStage: (stage: "presign" | "upload") => void;
  /** Whole percents only: every step draws again. */
  onPercent: (percent: number) => void;
};

/** Uploads a file and gives its id; at once where it arrived before. */
export async function uploadFile(
  channelId: string,
  file: File,
  { userId, signal, check, onStage, onPercent }: UploadSteps,
): Promise<string> {
  const name = fileNameOf(file);
  const known = arrived.get(file);
  if (
    known &&
    known.userId === userId &&
    known.channelId === channelId &&
    known.name === name
  )
    return known.id;
  onStage("presign");
  const presign = await remote.presignAttachment(channelId, {
    filename: name,
    content_type: inferContentType(file),
    size: file.size,
    voice: voiceOf(file),
  });
  check();
  onStage("upload");
  let shown = -1;
  await remote.putPresigned(
    presign.upload_url,
    file,
    presign.headers,
    signal,
    (share) => {
      const percent = Math.floor(share * 100);
      if (percent === shown) return;
      shown = percent;
      onPercent(percent);
    },
  );
  check();
  arrived.set(file, { userId, channelId, id: presign.id, name });
  return presign.id;
}

/** Small files go up this many at a time: their time is mostly round trips. */
const AT_ONCE = 3;
/** Together they hold at most this much. A larger file goes alone, as
 *  overlapping would only make files share the upload link, and their time
 *  limits. */
const AT_ONCE_BYTES = 1024 * 1024;
/** Where the first file takes longer the line is slow: the others then go
 *  one after another, which leaves pauses for messages, and loses one upload
 *  when the line breaks. */
const SLOW_MS = 1000;

/** Uploads the files from `from` on, started in order, and says of each that
 *  it arrived. The first goes alone: where the connection or the server fails
 *  it, one upload is lost, not several. After a failure no other file starts,
 *  and it is thrown once the running ones ended, so a retry finds what
 *  arrived and nothing under way. Of several failures the first file's
 *  counts. */
export function uploadEach(
  files: readonly File[],
  from: number,
  upload: (file: File, index: number) => Promise<string>,
  arrived: (index: number, id: string) => void,
): Promise<void> {
  return new Promise((resolve, reject) => {
    const failures: { index: number; error: unknown }[] = [];
    const began = performance.now();
    let next = from;
    let atOnce = 1;
    let running = 0;
    let bytes = 0;
    const start = (file: File, index: number) => {
      running += 1;
      bytes += file.size;
      // Starts the next file at once, before anything is drawn.
      const ended = () => {
        running -= 1;
        bytes -= file.size;
        if (index === from && performance.now() - began < SLOW_MS)
          atOnce = AT_ONCE;
        goOn();
      };
      upload(file, index).then(
        (id) => {
          arrived(index, id);
          ended();
        },
        (error: unknown) => {
          failures.push({ index, error });
          ended();
        },
      );
    };
    const goOn = () => {
      while (failures.length === 0) {
        const file = files[next];
        const room =
          running === 0 ||
          (running < atOnce && bytes + (file?.size ?? 0) <= AT_ONCE_BYTES);
        if (!file || !room) break;
        start(file, next);
        next += 1;
      }
      if (running > 0) return;
      const [first] = failures.sort((a, b) => a.index - b.index);
      if (first) reject(first.error as Error);
      else resolve();
    };
    goOn();
  });
}

/** Bound to a message now; attaching a file again needs a new upload. */
export function forgetUploads(files: readonly File[]): void {
  for (const file of files) arrived.delete(file);
}

/** The pictures' alt texts by the id each file went up with (#575). */
export function altTextsById(
  files: readonly File[],
  ids: readonly string[],
): Record<string, string> {
  return Object.fromEntries(
    files.flatMap((file, index) => {
      const text = altTextOf(file);
      const id = ids[index];
      return text && id && isImageType(inferContentType(file))
        ? [[id, text] as const]
        : [];
    }),
  );
}

/** The files sent as spoilers, by the id each went up with (GEL-112). */
export function spoilersById(
  files: readonly File[],
  ids: readonly string[],
): Record<string, true> {
  return Object.fromEntries(
    ids.flatMap((id, index) => {
      const file = files[index];
      return file && isSpoiler(file) ? [[id, true] as const] : [];
    }),
  );
}

/** The files a rejection is about: those the server pointed at, or all of
 *  them when it could not say which (expired, gone, wrong size). */
function rejectedFiles(error: unknown, files: readonly File[]): File[] {
  if (!(error instanceof ApiError)) return [];
  const named = Object.keys(error.fields).flatMap((field) => {
    const at = /^attachment_ids\.(\d+)$/.exec(field);
    const file = at ? files[Number(at[1])] : undefined;
    return file ? [file] : [];
  });
  const blanket = Object.entries(error.fields).some(
    ([field, code]) =>
      (field === "attachment_ids" && code === "invalid") ||
      (field === "size" && code === "invalid"),
  );
  return blanket ? [...files] : named;
}

/** The bind's complaints about uploaded files, naming each file the
 *  server pointed at (`attachment_ids.<n>`); null when it had none. The
 *  files it turned down go up again on the next try. */
export function rejectedUploads(
  error: unknown,
  files: readonly File[],
): string[] | null {
  if (!(error instanceof ApiError) || error.code !== "validation_failed")
    return null;
  const fields = Object.entries(error.fields);
  if (
    !fields.some(
      ([field, code]) =>
        field.startsWith("attachment_ids.") ||
        (field === "attachment_ids" && code === "invalid") ||
        // The bind's: an upload of another size than announced. The
        // presign's `size` (empty, too large) is about the file itself.
        (field === "size" && code === "invalid"),
    )
  )
    return null;
  forgetUploads(rejectedFiles(error, files));
  return fields.flatMap(([field, code]) => {
    const at = /^attachment_ids\.(\d+)$/.exec(field);
    const file = at ? files[Number(at[1])] : undefined;
    return file && code
      ? [`${fileLabel(file)}: ${fieldMessage(field, code)}`]
      : [];
  });
}
