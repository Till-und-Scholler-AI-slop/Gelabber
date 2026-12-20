// "Vorschaubild zeigen" (GEL-222): while the own Live runs and the switch is
// on, the server gets a still picture of it at the start, after each change
// of its source and every minute. All requests go out one after another, so a
// picture on its way never lands behind its removal.

import { api, ApiError } from "../api/client.ts";
import { livePreviewImage } from "./livePreviewImage.ts";
import { useLivePreviewSupport } from "./livePreviewSupport.ts";
import { useMediaSettings } from "./settings.ts";
import { useVoice } from "./voiceStore.ts";

export const PREVIEW_EVERY_MS = 60_000;
/** The server may hear of the Live a moment after the picture: it refuses
 * one without a Live. */
const REFUSED_RETRY_MS = 1_000;
const REFUSED_RETRIES = 5;
const REMOVE_RETRY_MS = 5_000;

/** The own Live as announced, with the source it shows. A new object for
 * each announcement and each source, so a picture taken before is told
 * apart. */
type OwnLive = { channelId: string; stream: MediaStream; refusals: number };

const enabled = (): boolean =>
  useMediaSettings.getState().livePreview &&
  useLivePreviewSupport.getState().supported;

export class LivePreviewSender {
  private live: OwnLive | null = null;
  /** The source whose picture the server may have. */
  private shown: MediaStream | null = null;
  /** A picture is to go out now. */
  private due = false;
  private busy = false;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private unfollow: (() => void)[] = [];
  private readonly log: (error: unknown) => void;

  constructor(log: (error: unknown) => void) {
    this.log = log;
  }

  /** The gateway was told of the own Live, at its start or again: a server
   * that lost the Live meanwhile lost the picture too. */
  announced(): void {
    const { channelId, localScreen } = useVoice.getState();
    if (!channelId || !localScreen) return;
    if (!this.live) this.follow();
    this.show({ channelId, stream: localScreen, refusals: 0 });
  }

  private follow(): void {
    const switched = () => {
      if (enabled()) this.due = true;
      void this.run();
    };
    this.unfollow = [
      useVoice.subscribe(({ localScreen }, before) => {
        if (localScreen === before.localScreen || !this.live) return;
        if (localScreen) this.show({ ...this.live, stream: localScreen });
        else this.end();
      }),
      useMediaSettings.subscribe((next, before) => {
        if (next.livePreview !== before.livePreview) switched();
      }),
      useLivePreviewSupport.subscribe(switched),
    ];
  }

  private show(live: OwnLive): void {
    this.live = live;
    clearTimeout(this.timer);
    this.due = true;
    void this.run();
  }

  /** The server drops the picture with the Live. */
  private end(): void {
    this.live = null;
    clearTimeout(this.timer);
    for (const stop of this.unfollow) stop();
    this.unfollow = [];
    void this.run();
  }

  private async run(): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    while (await this.step());
    this.busy = false;
  }

  private again(live: OwnLive, ms: number): void {
    if (this.live !== live) return;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.due = true;
      void this.run();
    }, ms);
  }

  /** The next request. False when there is none for now. */
  private async step(): Promise<boolean> {
    const { live } = this;
    if (!live) {
      this.shown = null;
      return false;
    }
    if (!enabled()) {
      clearTimeout(this.timer);
      this.due = false;
      if (!this.shown || !useLivePreviewSupport.getState().supported)
        return false;
      if (await this.remove(live)) return true;
      this.again(live, REMOVE_RETRY_MS);
      return this.live !== live;
    }
    if (!this.due) return false;
    this.due = false;
    this.again(live, await this.send(live));
    return true;
  }

  /** Sends what `live` shows now. Returns how long to wait for the next
   * picture. */
  private async send(live: OwnLive): Promise<number> {
    const current = () => this.live === live && enabled();
    try {
      const image = await livePreviewImage(live.stream);
      if (!current()) return PREVIEW_EVERY_MS;
      this.due = false;
      await api(`/channels/${live.channelId}/live-preview`, {
        method: "PUT",
        body: image,
      });
      this.shown = live.stream;
    } catch (error) {
      if (!this.live) return PREVIEW_EVERY_MS;
      // The other source's picture does not wait for the next try.
      if (this.shown && this.shown !== live.stream) await this.remove(live);
      const code = error instanceof ApiError ? error.code : null;
      if (code === "rate_limited")
        return ((error as ApiError).retryAfter ?? 10) * 1000;
      if (code === "forbidden") {
        live.refusals += 1;
        if (live.refusals <= REFUSED_RETRIES) return REFUSED_RETRY_MS;
      }
      // Without an answer the picture may have arrived all the same.
      if (code === "network" || code === "timeout") this.shown ??= live.stream;
      if (current()) this.log(error);
    }
    return PREVIEW_EVERY_MS;
  }

  private async remove(live: OwnLive): Promise<boolean> {
    try {
      await api(`/channels/${live.channelId}/live-preview`, {
        method: "DELETE",
      });
      this.shown = null;
      return true;
    } catch (error) {
      this.log(error);
      return false;
    }
  }
}
