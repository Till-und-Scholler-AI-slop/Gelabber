// A server's whiteboard while its page is open: the copy of the board with
// the own changes over it, kept up to date by the gateway, the steps to undo
// and the cursors of the others (docs/native/ui-whiteboard.md §3, §4).

import { createStore, type StoreApi } from "zustand/vanilla";

import { notifyError } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { randomUuid } from "../lib/uuid.ts";
import { getGateway } from "../ws/client.ts";
import {
  WHITEBOARD_REFUSED,
  type WhiteboardCursorFrame,
  type WhiteboardFrame,
} from "../ws/protocol.ts";
import { clearBoard, readBoard, removeElement, writeElement } from "./api.ts";
import {
  applyAnswer,
  applyChange,
  applyPage,
  applyRemoval,
  askFor,
  EMPTY,
  hasHole,
  type BoardCopy,
} from "./copy.ts";
import { parseNews, type BoardElement, type Shape } from "./elements.ts";
import type { Point } from "./geometry.ts";
import { undo, withStep, type Kept, type Step, type Write } from "./undo.ts";

/** How long a missing change may still come by itself. */
const HOLE_MS = 300;
const READ_AGAIN_MS = 3_000;
/** A board that is still coming is drawn again once twice as much is there, or
 * after this long: on a fast line its pages come faster than a slow device
 * draws them. */
const PART_EVERY_MS = 2_000;
const CURSOR_EVERY_MS = 120;
/** How long a cursor shows without a new frame. */
const CURSOR_LIFE_MS = 30_000;

/** An element as it shows, the own changes included. */
export type Drawn = Kept & { author_id: string };

export type BoardView = {
  status: "loading" | "ready" | "failed";
  /** More of the board is on its way; what came shows already. */
  partial: boolean;
  /** By `z`: a later one covers an earlier one. */
  elements: readonly Drawn[];
  /** No new element fits, or while the board is `partial`, maybe none. */
  full: boolean;
  canUndo: boolean;
};

export class Board {
  readonly view: StoreApi<BoardView> = createStore(() => ({
    status: "loading",
    partial: false,
    elements: [],
    full: false,
    canUndo: false,
  }));
  /** Where the others point, by user id. */
  readonly cursors: StoreApi<ReadonlyMap<string, Point>> = createStore(
    () => new Map(),
  );

  private copy: BoardCopy = EMPTY;
  private limit = Infinity;
  /** The newest revision heard of. */
  private newest = 0;
  /** The whole board was here once. */
  private whole = false;
  /** When a part was last shown, and how many elements it had. */
  private part = { at: 0, size: 0 };
  private partLater: ReturnType<typeof setTimeout> | undefined;
  /** What a read from the start still has to bring again. */
  private before: Map<string, BoardElement> | null = null;
  /** The own changes on their way. */
  private wanted = new Map<string, Write>();
  private writing = new Set<string>();
  private steps: readonly Step[] = [];

  /** Ends the reads when the page closes. */
  private closing: AbortController | null = null;
  private reading = false;
  private readAgain = false;
  private hole: { have: number; timer: ReturnType<typeof setTimeout> } | null =
    null;
  private retry: ReturnType<typeof setTimeout> | undefined;
  private expiry = new Map<string, ReturnType<typeof setTimeout>>();
  private pointed: ReturnType<typeof setTimeout> | undefined;
  private pointNext: Point | null = null;

  constructor(
    private readonly serverId: string,
    private readonly userId: string,
  ) {}

  /** Opens the board; the returned function closes it. */
  open(): () => void {
    const gateway = getGateway();
    const closing = new AbortController();
    this.closing = closing;
    const offs = [
      gateway.onReady(this.ask),
      gateway.onResync(this.ask),
      gateway.onWhiteboard((frame) => {
        if (frame.s !== this.serverId) return;
        if (frame.op === "wb") this.onNews(frame);
        else this.onCursor(frame);
      }),
      gateway.onErr((err) => {
        if (err.r === WHITEBOARD_REFUSED && err.s === this.serverId)
          this.view.setState({ status: "failed" });
      }),
    ];
    this.ask();
    return () => {
      for (const off of offs) off();
      gateway.send({ op: "wb", s: this.serverId, on: false });
      closing.abort();
      this.reading = false;
      this.stopHole();
      clearTimeout(this.retry);
      clearTimeout(this.partLater);
      clearTimeout(this.pointed);
      this.pointed = undefined;
      for (const timer of this.expiry.values()) clearTimeout(timer);
      this.expiry.clear();
      this.cursors.setState(new Map(), true);
    };
  }

  /** Its answer starts the read. */
  private ask = () =>
    getGateway().send({ op: "wb", s: this.serverId, on: true });

  /** After a failed load. */
  reload(): void {
    this.view.setState({ status: "loading" });
    this.ask();
  }

  private onNews(frame: WhiteboardFrame): void {
    const news = parseNews(frame);
    if (!news) return;
    this.newest = Math.max(this.newest, news.n);
    if ("on" in news) return void this.read();
    this.copy = applyChange(this.copy, news);
    if ("reset" in news) {
      this.steps = [];
      this.before = null;
      void this.read();
    }
    this.publish();
    this.watchHole();
  }

  private stopHole(): void {
    clearTimeout(this.hole?.timer);
    this.hole = null;
  }

  private watchHole(): void {
    if (!hasHole(this.copy) || this.reading) return this.stopHole();
    const { have } = this.copy;
    if (this.hole?.have === have) return;
    this.stopHole();
    this.hole = {
      have,
      timer: setTimeout(() => {
        this.hole = null;
        void this.read();
      }, HOLE_MS),
    };
  }

  /** Reads what changed since `have`, page by page. */
  private async read(): Promise<void> {
    const signal = this.closing?.signal;
    if (!signal || signal.aborted) return;
    if (this.reading) {
      this.readAgain = true;
      return;
    }
    this.reading = true;
    this.stopHole();
    clearTimeout(this.retry);
    try {
      do {
        this.readAgain = false;
        let since: number | null = this.copy.have;
        while (since !== null) {
          const asked = askFor(this.copy, since);
          const page = await readBoard(this.serverId, since, signal);
          if (signal.aborted) return;
          this.limit = page.limit;
          this.newest = Math.max(this.newest, page.revision);
          const was = this.copy;
          ({ copy: this.copy, next: since } = applyPage(
            this.copy,
            asked,
            page,
          ));
          if (since === 0 && asked.resets === was.resets)
            this.before = new Map([...(this.before ?? []), ...was.elements]);
          if (since) this.showPart();
        }
      } while (this.readAgain);
      this.reading = false;
      clearTimeout(this.partLater);
      this.before = null;
      this.whole = true;
      this.publish({ status: "ready", partial: false });
      this.watchHole();
    } catch (error) {
      if (signal.aborted) return;
      this.reading = false;
      if (this.view.getState().status === "ready") {
        this.retry = setTimeout(() => void this.read(), READ_AGAIN_MS);
      } else {
        console.warn("[gelabber] the whiteboard did not load", error);
        this.view.setState({ status: "failed" });
      }
    }
  }

  /** Shows the pages that came, before the last one is here. */
  private showPart(): void {
    const { status } = this.view.getState();
    if (status === "failed") return;
    const { size } = this.held();
    const wait = this.part.at + PART_EVERY_MS - performance.now();
    if (status === "ready" && size < 2 * this.part.size && wait > 0) {
      this.view.setState({ partial: true });
      clearTimeout(this.partLater);
      this.partLater = setTimeout(() => this.showPart(), wait);
      return;
    }
    this.part = { at: performance.now(), size };
    this.publish({ status: "ready", partial: true });
  }

  /** The elements known of, the own changes aside. */
  private held(): ReadonlyMap<string, BoardElement> {
    if (!this.before) return this.copy.elements;
    const held = new Map([...this.before, ...this.copy.elements]);
    for (const id of this.copy.removed.keys())
      if (!this.copy.elements.has(id)) held.delete(id);
    return held;
  }

  private publish(part: Partial<BoardView> = {}): void {
    const held = this.held();
    const elements: Drawn[] = [];
    let size = held.size;
    for (const { id, author_id, z, shape } of held.values()) {
      const wanted = this.wanted.get(id);
      if (wanted?.shape === null) size -= 1;
      const shown = wanted ? wanted.shape : shape;
      if (shown) elements.push({ id, author_id, z, shape: shown });
    }
    for (const wanted of this.wanted.values())
      if (wanted.shape && !held.has(wanted.id)) {
        size += 1;
        elements.push({ ...wanted, author_id: this.userId });
      }
    // Every element still to come has a revision of its own over `have`.
    if (!this.whole) size += Math.max(0, this.newest - this.copy.have);
    this.view.setState({
      ...part,
      elements: elements.sort((a, b) => a.z - b.z),
      full: size >= this.limit,
      canUndo: this.steps.length > 0,
    });
  }

  private find = (id: string) =>
    this.view.getState().elements.find((element) => element.id === id);

  /** Shows an own change and sends it; a newer one of the same element waits
   * for the one on its way. */
  private want(write: Write): void {
    this.wanted.set(write.id, write);
    this.publish();
    if (!this.writing.has(write.id)) void this.write(write.id);
  }

  private async write(id: string): Promise<void> {
    this.writing.add(id);
    try {
      let sent: Write | undefined;
      for (;;) {
        const wanted = this.wanted.get(id);
        if (!wanted || wanted === sent) break;
        sent = wanted;
        if (wanted.shape) {
          const method = this.held().has(id) ? "PATCH" : "PUT";
          const element = await writeElement(
            this.serverId,
            id,
            method,
            wanted.shape,
          );
          this.copy = applyAnswer(this.copy, element);
        } else {
          await removeElement(this.serverId, id);
          this.before?.delete(id);
          this.copy = applyRemoval(this.copy, id);
        }
      }
    } catch (error) {
      notifyError(
        error,
        translate(servers, "whiteboard.notSaved"),
        translate(servers, "whiteboard.gone"),
      );
    }
    this.writing.delete(id);
    this.wanted.delete(id);
    this.publish();
  }

  private step(step: Step): void {
    this.steps = withStep(this.steps, step);
    this.publish();
  }

  /** Puts new elements on top, as one step; answers their ids. */
  add(shapes: readonly Shape[]): string[] {
    // Over what is still to come as well.
    const top = Math.max(
      this.newest,
      this.view.getState().elements.at(-1)?.z ?? 0,
    );
    const ids = shapes.map((shape, index) => {
      const id = randomUuid();
      this.want({ id, shape, z: top + 1 + index });
      return id;
    });
    this.step({ kind: "added", ids });
    return ids;
  }

  change(id: string, shape: Shape): void {
    const before = this.find(id);
    if (!before) return;
    this.want({ id, shape, z: before.z });
    this.step({ kind: "changed", before });
  }

  /** Removes an element at once; `erased` makes the step of it. */
  erase(id: string): Drawn | null {
    const element = this.find(id);
    if (!element) return null;
    this.want({ id, shape: null });
    return element;
  }

  /** What one drag of the eraser removed. Only one's own can come back. */
  erased(elements: readonly Drawn[]): void {
    const own = elements.filter(({ author_id }) => author_id === this.userId);
    if (own.length > 0) this.step({ kind: "erased", elements: own });
  }

  undo(): void {
    const { steps, writes } = undo(
      this.steps,
      (id) => this.find(id) !== undefined,
    );
    this.steps = steps;
    this.publish();
    for (const write of writes) this.want(write);
  }

  async clear(): Promise<void> {
    try {
      await clearBoard(this.serverId);
      this.steps = [];
      this.publish();
    } catch (error) {
      notifyError(error, translate(servers, "whiteboard.clearFailed"));
    }
  }

  /** The own cursor moved: the others see the last place always. */
  point(at: Point): void {
    if (this.pointed) {
      this.pointNext = at;
      return;
    }
    getGateway().send({ op: "wbc", s: this.serverId, ...at });
    this.pointNext = null;
    this.pointed = setTimeout(() => {
      this.pointed = undefined;
      if (this.pointNext) this.point(this.pointNext);
    }, CURSOR_EVERY_MS);
  }

  private onCursor({ u, x, y }: WhiteboardCursorFrame): void {
    if (u === this.userId) return;
    clearTimeout(this.expiry.get(u));
    this.expiry.delete(u);
    const cursors = new Map(this.cursors.getState());
    if (typeof x === "number" && typeof y === "number") {
      cursors.set(u, { x, y });
      this.expiry.set(
        u,
        setTimeout(
          () => this.onCursor({ op: "wbc", s: "", u }),
          CURSOR_LIFE_MS,
        ),
      );
    } else cursors.delete(u);
    this.cursors.setState(cursors, true);
  }
}
