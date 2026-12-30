// What the page asked for while this script was still loading: the inline
// script in index.html starts the session read, and at a channel's address
// the reads of its server and newest messages. `send` takes each answer once
// in place of the same request, a refusal too. A read that got no answer is
// sent again: a very slow line may have been busy with this script.

type EarlyReads = {
  /** The shared cookie state's generation (client.ts) they were sent under. */
  generation: string;
  /** By path below `/api`. */
  answers: Partial<Record<string, Promise<Response>>>;
};

declare global {
  interface Window {
    earlyReads?: EarlyReads;
  }
}

const page = typeof window === "undefined" ? undefined : window;
let early = page?.earlyReads;
delete page?.earlyReads;

/** The early answer for `path`, null when there is none. It gives null too
 * when the browser's session has changed since it was asked for: the answer
 * may then be somebody else's. */
export function takeEarlyRead(
  path: string,
  sharedGeneration: () => string | undefined,
): Promise<Response | null> | null {
  const answer = early?.answers[path];
  if (!early || !answer) return null;
  delete early.answers[path];
  const { generation } = early;
  return answer
    .catch(() => null)
    .then((response) => (generation === sharedGeneration() ? response : null));
}

/** The live connection opened. A read asked for from now on has to be newer
 * than its subscriptions, or the messages in between are lost. */
export function dropEarlyReads(): void {
  early = undefined;
}
