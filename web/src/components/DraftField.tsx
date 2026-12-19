// The text field of the composer and of an edit, with the draft's look
// (GEL-336): the field stays a native <textarea>, and behind it lies a copy
// of its text with the formatting and the mentions drawn.
import {
  memo,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  type RefObject,
} from "react";

import { draftLook, type Run } from "../messages/draftLook.ts";
import type { Named } from "../messages/mentions.ts";
import { layDraft, type DraftLayer } from "./draftLayer.ts";
import { keepUnits } from "./keepUnits.ts";
import { useMentions } from "./mentionContext.ts";
import { Textarea, type TextareaProps } from "./ui/Textarea.tsx";

export function DraftField({
  ref,
  value,
  named,
  ...rest
}: Omit<TextareaProps, "ref" | "value"> & {
  ref: RefObject<HTMLTextAreaElement | null>;
  value: string;
  /** The names in `value` that are sent as tokens (`useNamed`). */
  named: readonly Named[];
}) {
  const { keywords } = useMentions();
  const { runs, units } = useMemo(
    () => draftLook(value, named, keywords),
    [value, named, keywords],
  );
  const box = useRef<HTMLDivElement>(null);
  const copy = useRef<HTMLDivElement>(null);
  const layer = useRef<DraftLayer>(null);
  const drawn = useRef({ text: value, units });
  useLayoutEffect(() => {
    drawn.current = { text: value, units };
  }, [value, units]);
  useEffect(
    () =>
      ref.current ? keepUnits(ref.current, () => drawn.current) : undefined,
    [ref],
  );
  useLayoutEffect(() => {
    if (!box.current || !copy.current || !ref.current) return;
    const laid = layDraft(box.current, copy.current, ref.current);
    layer.current = laid;
    return () => {
      layer.current = null;
      laid.stop();
    };
  }, [ref]);
  useLayoutEffect(() => layer.current?.sync(), [runs]);
  return (
    <div ref={box} className="lr-draft">
      <div ref={copy} className="lr-draft-look" aria-hidden="true" inert>
        <Look runs={runs} />
      </div>
      <Textarea ref={ref} value={value} {...rest} />
    </div>
  );
}

const Look = memo(function Look({ runs }: { runs: readonly Run[] }) {
  return (
    <>
      {runs.map(({ look, text }, index) => (
        <span key={index} data-look={look}>
          {look.split(" ").includes("em") ? <Slanted text={text} /> : text}
        </span>
      ))}
      {/* The line after a break at the end, which the field shows. */}
      {"\n"}
    </>
  );
});

/** What Gelabber's Inter has upright (index.css). Other fonts slant with
 * letters of other widths, so those characters stay as they are. */
const INTER =
  /((?:[\x20-\x7e\xa0-\u017f\u1e00-\u1e9f\u2010-\u2027\u20ac](?!\p{M}))+)/u;

function Slanted({ text }: { text: string }) {
  return text.split(INTER).map((part, index) =>
    index % 2 ? (
      <span key={index} data-slant="">
        {part}
      </span>
    ) : part ? (
      <span key={index} data-upright="">
        {part}
      </span>
    ) : null,
  );
}
