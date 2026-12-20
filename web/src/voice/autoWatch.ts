// "Neue Lives automatisch ansehen" (GEL-222): which of the Lives that start
// in the own call are watched without a click.

const MOST_AT_ONCE = 4;
/** An owner back with a Live this soon only lost the connection: it is the
 * Live from before, and whoever stopped it keeps it stopped. */
const SAME_LIVE_MS = 10_000;

export class AutoWatch {
  private readonly watched = new Set<string>();
  /** Who left the call while live, and when. */
  private readonly away = new Map<string, number>();

  /** Whether to watch the Live `owner` just started. */
  takes(owner: string): boolean {
    const left = this.away.get(owner);
    if (left !== undefined && Date.now() - left < SAME_LIVE_MS) return false;
    if (this.watched.size >= MOST_AT_ONCE) return false;
    this.watched.add(owner);
    return true;
  }

  /** `owner`'s Live is not watched any more. */
  released(owner: string): void {
    this.watched.delete(owner);
  }

  ownerLeft(owner: string): void {
    this.away.set(owner, Date.now());
  }

  /** `owner` ended the Live: their next one is a new one. */
  liveEnded(owner: string): void {
    this.away.delete(owner);
  }

  clear(): void {
    this.watched.clear();
    this.away.clear();
  }
}
