// Client-side mirror of `backend/api/src/messages/validate.rs` and
// `backend/api/src/attachments/validate.rs`.

import type { FieldCode } from "../api/client.ts";
import { formatNumber } from "../i18n/format.ts";

export const CONTENT_MAX = 2000;
export const PAGE_SIZE = 50;
/** The most rows one read of a history answers with. */
export const LIMIT_MAX = 100;
export const FILENAME_MAX = 255;
/** Files per message (issue #255). */
export const ATTACHMENTS_MAX = 10;

/** The largest file and the largest message, all its files together, in
 *  bytes: the server's `API_ATTACHMENT_MAX_MB` (GEL-614), which it names
 *  in `GET /api/me/upload-quota`. */
export type AttachmentLimits = { file: number; message: number };

/** The limits without the setting, and until the server has named its own. */
export const DEFAULT_ATTACHMENT_LIMITS: AttachmentLimits = {
  file: 25 * 1024 * 1024,
  message: 100 * 1024 * 1024,
};
/** Text files up to this size get a preview in the chat. */
export const TEXT_PREVIEW_MAX = 100 * 1024;

const IMAGE_TYPES = new Set([
  "image/jpeg",
  "image/png",
  "image/gif",
  "image/webp",
]);

/** Source code and other text: stored as text/plain, the name keeps the
 *  extension. HTML, SVG and XML are deliberately absent: they are only ever
 *  a download, never a preview. */
const TEXT_EXTENSIONS = [
  "txt",
  "log",
  "ini",
  "cfg",
  "conf",
  "toml",
  "yaml",
  "yml",
  "env",
  "rs",
  "py",
  "js",
  "mjs",
  "cjs",
  "ts",
  "tsx",
  "jsx",
  "c",
  "h",
  "cc",
  "cpp",
  "hpp",
  "cs",
  "java",
  "kt",
  "go",
  "rb",
  "php",
  "swift",
  "lua",
  "sh",
  "bash",
  "zsh",
  "fish",
  "ps1",
  "sql",
  "css",
  "scss",
  "diff",
  "patch",
  "nix",
  "zig",
  "hs",
  "ex",
  "exs",
  "dart",
  "r",
  "pl",
  "vue",
  "svelte",
  "gradle",
  "lock",
];

const EXT_TYPE: Record<string, string> = {
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  png: "image/png",
  gif: "image/gif",
  webp: "image/webp",
  heic: "image/heic",
  heif: "image/heif",
  avif: "image/avif",
  pdf: "application/pdf",
  md: "text/markdown",
  markdown: "text/markdown",
  csv: "text/csv",
  json: "application/json",
  zip: "application/zip",
  gz: "application/gzip",
  tgz: "application/gzip",
  tar: "application/x-tar",
  "7z": "application/x-7z-compressed",
  mp3: "audio/mpeg",
  wav: "audio/wav",
  ogg: "audio/ogg",
  oga: "audio/ogg",
  opus: "audio/ogg",
  flac: "audio/flac",
  m4a: "audio/mp4",
  aac: "audio/aac",
  weba: "audio/webm",
  mp4: "video/mp4",
  m4v: "video/mp4",
  webm: "video/webm",
  mov: "video/quicktime",
  ...Object.fromEntries(TEXT_EXTENSIONS.map((ext) => [ext, "text/plain"])),
};

/** The types the API keeps as declared. */
const KNOWN_TYPES = new Set(Object.values(EXT_TYPE));

/** Every other file (GEL-305): attached like any, and only ever a download. */
const OTHER_TYPE = "application/octet-stream";

/** Other names browsers and systems use for a known type (same list as
 *  the API's). */
const ALIASES: Record<string, string> = {
  "image/jpg": "image/jpeg",
  "image/pjpeg": "image/jpeg",
  "audio/mp3": "audio/mpeg",
  "audio/x-mpeg": "audio/mpeg",
  "audio/x-wav": "audio/wav",
  "audio/wave": "audio/wav",
  "audio/vnd.wave": "audio/wav",
  "audio/x-flac": "audio/flac",
  "audio/x-m4a": "audio/mp4",
  "audio/m4a": "audio/mp4",
  "audio/x-aac": "audio/aac",
  "application/x-zip-compressed": "application/zip",
  "application/x-zip": "application/zip",
  "application/x-gzip": "application/gzip",
  "application/x-tgz": "application/gzip",
  "text/x-markdown": "text/markdown",
};

const chars = (value: string): number => Array.from(value).length;

/** Same normalisation as the API: CRLF → LF, trim, then the length check. */
export function normaliseContent(raw: string): string {
  return raw.replace(/\r\n/g, "\n").replace(/\r/g, "\n").trim();
}

export function validateContent(
  raw: string,
  max: number = CONTENT_MAX,
): FieldCode | null {
  const value = normaliseContent(raw);
  if (value.length === 0) return "required";
  if (chars(value) > max) return "too_long";
  // eslint-disable-next-line no-control-regex
  if (/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/.test(value))
    return "invalid";
  return null;
}

/** The type to declare: the browser's when the API knows it, else the
 *  extension's, else `OTHER_TYPE`. Browsers name source files
 *  `text/x-rust`, `text/javascript` or nothing at all; those become
 *  `text/plain`. */
export function inferContentType(file: { name: string; type: string }): string {
  const raw = file.type.trim().toLowerCase().split(";")[0]?.trim() ?? "";
  const typed = ALIASES[raw] ?? raw;
  if (KNOWN_TYPES.has(typed)) return typed;
  const ext = /\.([^.]+)$/.exec(file.name)?.[1]?.toLowerCase() ?? "";
  return (Object.hasOwn(EXT_TYPE, ext) && EXT_TYPE[ext]) || OTHER_TYPE;
}

export function isImageType(contentType: string): boolean {
  return IMAGE_TYPES.has(contentType);
}

export function isVideoType(contentType: string): boolean {
  return contentType.startsWith("video/");
}

export function isAudioType(contentType: string): boolean {
  return contentType.startsWith("audio/");
}

export function isTextType(contentType: string): boolean {
  return contentType.startsWith("text/") || contentType === "application/json";
}

/** A text file's bytes as text. The server accepts text in any encoding
 *  and serves it without a charset: UTF-16 by its byte order mark, then
 *  UTF-8, and anything else as Windows-1252 (Excel CSV on German systems,
 *  which also reads Latin-1 logs correctly). */
export function decodeText(bytes: ArrayBuffer | Uint8Array): string {
  const view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  if (view[0] === 0xff && view[1] === 0xfe)
    return new TextDecoder("utf-16le").decode(view);
  if (view[0] === 0xfe && view[1] === 0xff)
    return new TextDecoder("utf-16be").decode(view);
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(view);
  } catch {
    return new TextDecoder("windows-1252").decode(view);
  }
}

export function validateAttachment(
  file: { name: string; size: number },
  limits: AttachmentLimits,
): { field: "filename" | "size"; code: FieldCode } | null {
  const name = file.name.replace(/^.*[/\\]/, "").trim();
  if (!name) return { field: "filename", code: "required" };
  if (chars(name) > FILENAME_MAX)
    return { field: "filename", code: "too_long" };
  if (file.size <= 0) return { field: "size", code: "required" };
  if (file.size > limits.file) return { field: "size", code: "too_long" };
  return null;
}

/** Limits of one message's files together; null when they fit. */
export function validateAttachmentSet(
  files: readonly { size: number }[],
  limits: AttachmentLimits,
): { field: "attachment_ids"; code: FieldCode } | null {
  if (files.length > ATTACHMENTS_MAX)
    return { field: "attachment_ids", code: "too_long" };
  const total = files.reduce((sum, file) => sum + file.size, 0);
  if (total > limits.message)
    return { field: "attachment_ids", code: "too_large" };
  return null;
}

/** A file size as the chat shows it: "2,5 MB", "12 KB" ("2.5 MB" in
 *  English). */
export function formatSize(bytes: number): string {
  if (bytes >= 1024 * 1024)
    return `${formatNumber(bytes / (1024 * 1024), {
      minimumFractionDigits: 1,
      maximumFractionDigits: 1,
      useGrouping: false,
    })} MB`;
  return `${formatNumber(Math.max(1, Math.round(bytes / 1024)), {
    useGrouping: false,
  })} KB`;
}
