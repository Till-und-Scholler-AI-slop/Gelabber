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
import { parseNews, type Shape } from "./elements.ts";
import type { Point } from "./geometry.ts";
import { undo, withStep, type Kept, type Step, type Write } from "./undo.ts";

/** How long a missing change may still come by itself. */
const HOLE_MS = 300;
const READ_AGAIN_MS = 3_000;
const CURSOR_EVERY_MS = 120;
/** How long a cursor shows without a new frame. */
const CURSOR_LIFE_MS = 30_000;

/** An element as it shows, the own changes included. */
export type Drawn = Kept & { author_id: string };

export type BoardView = {
  status: "loading" | "ready" | "failed";
  /** By `z`: a later one covers an earlier one. */
  elements: readonly Drawn[];
  /** No new element fits. */
  full: boolean;
  canUndo: boolean;
};

export class Board {
  readonly view: StoreApi<BoardView> = createStore(() => ({
    status: "loading",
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
    if ("on" in news) return void this.read();
    this.copy = applyChange(this.copy, news);
    if ("reset" in news) {
      this.steps = [];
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
          ({ copy: this.copy, next: since } = applyPage(
            this.copy,
            asked,
            page,
          ));
        }
      } while (this.readAgain);
      this.reading = false;
      this.view.setState({ status: "ready" });
      this.publish();
      this.watchHole();
    } catch (error) {
      if (signal.aborted) return;
      this.reading = false;
      if (this.view.getState().status === "ready")
        this.retry = setTimeout(() => void this.read(), READ_AGAIN_MS);
      else {
        console.warn("[gelabber] the whiteboard did not load", error);
        this.view.setState({ status: "failed" });
      }
    }
  }

  private publish(): void {
    const elements: Drawn[] = [];
    let size = this.copy.elements.size;
    for (const { id, author_id, z, shape } of this.copy.elements.values()) {
      const wanted = this.wanted.get(id);
      if (wanted?.shape === null) size -= 1;
      const shown = wanted ? wanted.shape : shape;
      if (shown) elements.push({ id, author_id, z, shape: shown });
    }
    for (const wanted of this.wanted.values())
      if (wanted.shape && !this.copy.elements.has(wanted.id)) {
        size += 1;
        elements.push({ ...wanted, author_id: this.userId });
      }
    this.view.setState({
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
          const method = this.copy.elements.has(id) ? "PATCH" : "PUT";
          const element = await writeElement(
            this.serverId,
            id,
            method,
            wanted.shape,
          );
          this.copy = applyAnswer(this.copy, element);
        } else {
          await removeElement(this.serverId, id);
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
    const top = this.view.getState().elements.at(-1)?.z ?? 0;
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
