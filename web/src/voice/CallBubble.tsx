// A few words over one control of the call bar: the microphone nobody
// hears, a sound the browser holds back. It takes no focus and no room in
// the bar, which stays where it is.

import { useLayoutEffect, useRef, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";

import { CheckIcon, CloseIcon, WarningIcon } from "../components/Icons.tsx";
import { IconButton } from "../components/ui/IconButton.tsx";
import { useT } from "../i18n/catalog.ts";
import { voice as texts } from "../i18n/catalogs/voice.ts";
import { pageZoom } from "../interface/zoom.ts";
import "./room.css";

/** The parts of the bar a bubble can point at (`data-part`). */
export type BubblePart = "microphone" | "headset" | "live";

export function CallBubble({
  bar,
  part,
  text,
  good = false,
  action,
  onClose,
}: {
  bar: RefObject<HTMLElement | null>;
  part: BubblePart;
  text: string;
  /** Good news, with a check mark. */
  good?: boolean;
  action?: ReactNode;
  onClose?: () => void;
}) {
  const t = useT(texts);
  const bubble = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const dock = bar.current;
    const element = bubble.current;
    if (!element || !dock) return;
    const place = () => {
      const anchor = dock.querySelector(`[data-part="${part}"]`) ?? dock;
      const zoom = pageZoom(element);
      const box = anchor.getBoundingClientRect();
      const middle = (box.left + box.right) / 2 / zoom;
      const width = element.offsetWidth;
      const room = window.innerWidth / zoom - 8 - width;
      const left = Math.max(8, Math.min(middle - width / 2, room));
      element.style.left = `${left}px`;
      element.style.top = `${dock.getBoundingClientRect().top / zoom - 8 - element.offsetHeight}px`;
      element.style.setProperty("--tail", `${middle - left}px`);
    };
    place();
    // The bar as the window, its words and the sidebar change it.
    const observer = new ResizeObserver(place);
    observer.observe(dock);
    observer.observe(element);
    for (const each of dock.querySelectorAll("[data-part]"))
      observer.observe(each);
    window.addEventListener("resize", place);
    // A bar on its way up is not yet where it will stand.
    for (const animation of dock.getAnimations())
      animation.finished.then(place, () => {});
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", place);
    };
  }, [bar, part, text]);
  return createPortal(
    <div
      ref={bubble}
      role="status"
      className={`ui-float voice-bubble${good ? " is-good" : ""}`}
    >
      <div>
        {good ? <CheckIcon size={16} /> : <WarningIcon size={16} />}
        <p>{text}</p>
        {onClose ? (
          <IconButton
            label={t("dock.dismissNotice")}
            size="xs"
            icon={<CloseIcon size={14} />}
            onClick={onClose}
          />
        ) : null}
      </div>
      {action}
    </div>,
    document.body,
  );
}
