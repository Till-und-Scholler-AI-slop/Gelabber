// A person's status (GEL-285, GEL-111): an optional emoji and text, which
// end together.

type Status = {
  status_text?: string | null | undefined;
  status_emoji?: string | null | undefined;
};

/** The status as shown: its emoji, then its text; `""` when none is set. */
export function statusLine({ status_text, status_emoji }: Status): string {
  return [status_emoji, status_text?.trim()].filter(Boolean).join(" ");
}
