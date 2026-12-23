// Which files fit into a message, beside those it has: the composer and the
// picker of a share (GEL-348) say the same about the rest.

import { fieldMessage } from "../auth/rules.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { fileNameOf } from "./fileName.ts";
import {
  type AttachmentLimits,
  validateAttachment,
  validateAttachmentSet,
} from "./rules.ts";

/**
 * `held` and what of `next` goes with it: empty and invalid files are left
 * out, and so is whatever would go over the message's limits. The notes name
 * every file left out, and why.
 */
export function fitFiles(
  held: readonly File[],
  next: readonly File[],
  limits: AttachmentLimits,
): { kept: File[]; notes: string[] } {
  let kept = [...held];
  const notes: string[] = [];
  const over = new Map<string, string[]>();
  for (const candidate of next) {
    const name = fileNameOf(candidate);
    // Before any upload: the server would refuse it as a missing size.
    if (candidate.size === 0) {
      notes.push(translate(chat, "composer.empty", { name }));
      continue;
    }
    const invalid = validateAttachment({ name, size: candidate.size }, limits);
    if (invalid) {
      notes.push(
        `${name}: ${fieldMessage(invalid.field, invalid.code, limits)}`,
      );
      continue;
    }
    // A smaller file further on may still fit under the size limit.
    const limit = validateAttachmentSet([...kept, candidate], limits);
    if (limit) {
      const reason = fieldMessage(limit.field, limit.code, limits);
      over.set(reason, [...(over.get(reason) ?? []), name]);
      continue;
    }
    kept = [...kept, candidate];
  }
  for (const [reason, names] of over)
    notes.push(
      translate(chat, "composer.notAttached", {
        names: names.join(", "),
        reason,
      }),
    );
  return { kept, notes };
}
