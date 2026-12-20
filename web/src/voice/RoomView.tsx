// Raum (GEL-205): the people in a call without pictures on seats around a
// table, each with the marks and the menu of their tile. A press on a free
// seat moves there. Where the room does not fit, as on a phone, the seats
// are a list in their order.

import {
  useEffect,
  useLayoutEffect,
  useRef,
  type CSSProperties,
  type ReactNode,
} from "react";

import { useT } from "../i18n/catalog.ts";
import { voice } from "../i18n/catalogs/voice.ts";
import { useReducedMotion } from "../interface/useReducedMotion.ts";
import { placeStyle, roomRects, seatAvatar, type Rect } from "./stage.ts";
import "./room.css";

const MOVE_MS = 240;

export function RoomView({
  seats,
  size,
  me,
  person,
  onTake,
}: {
  /** Who sits where; null is a free seat. */
  seats: readonly (string | null)[];
  /** The stage's size, null before the first measure. */
  size: { width: number; height: number } | null;
  me: string | undefined;
  /** Someone's `Participant`, on a seat at `rect` or in the list. */
  person: (
    id: string,
    seat: { rect: Rect | undefined; avatar: number } | null,
  ) => ReactNode;
  onTake: (seat: number) => void;
}) {
  const t = useT(voice);
  const ref = useRef<HTMLUListElement>(null);
  const still = useReducedMotion();
  const rects = size && roomRects(seats.length, size.width, size.height);
  const list = size !== null && !rects;
  const avatar = seatAvatar(rects?.seats[0]?.height ?? 0);

  const before = useRef({ seats, rects });
  useLayoutEffect(() => {
    const was = before.current;
    before.current = { seats, rects };
    if (still || !was.rects || !rects) return;
    for (const [seat, id] of seats.entries()) {
      const from = id === null ? -1 : was.seats.indexOf(id);
      const a = was.rects.seats[from];
      const b = rects.seats[seat];
      if (from === seat || !a || !b) continue;
      ref.current?.children[seat]?.animate(
        [{ translate: `${a.x - b.x}px ${a.y - b.y}px` }, { translate: "0 0" }],
        { duration: MOVE_MS, easing: "ease-out" },
      );
    }
  });

  // The button of a seat goes once someone sits there, and the focus with
  // it: it moves on to the own seat.
  const wanted = useRef<number | null>(null);
  useEffect(() => {
    if (wanted.current === null || !seats[wanted.current]) return;
    wanted.current = null;
    if (document.activeElement && document.activeElement !== document.body)
      return;
    ref.current?.children[seats.indexOf(me ?? "")]
      ?.querySelector<HTMLElement>("button:enabled")
      ?.focus({ preventScroll: true });
  }, [seats, me]);

  return (
    <>
      {rects ? (
        <div
          className="voice-table"
          style={placeStyle(rects.table)}
          aria-hidden="true"
        />
      ) : null}
      <ul
        ref={ref}
        className={
          list
            ? "voice-room-participants voice-seat-list"
            : "voice-stage voice-seats"
        }
        aria-label={t("room.seats")}
        data-view={list ? undefined : "people"}
        data-measured={size ? "" : undefined}
        style={{ "--person-avatar": `${avatar}px` } as CSSProperties}
      >
        {seats.map((id, seat) => {
          const rect = rects?.seats[seat];
          if (id) return person(id, list ? null : { rect, avatar });
          const label = t("room.takeSeat", { seat: seat + 1 });
          return (
            <li
              key={`free-${seat}`}
              className={list ? "voice-seat" : "voice-stage-item voice-seat"}
              style={placeStyle(rect)}
            >
              <button
                type="button"
                title={list ? undefined : label}
                onClick={() => {
                  wanted.current = seat;
                  onTake(seat);
                }}
              >
                <span className="voice-seat-cushion" />
                <span className={list ? undefined : "sr-only"}>{label}</span>
              </button>
            </li>
          );
        })}
      </ul>
    </>
  );
}
