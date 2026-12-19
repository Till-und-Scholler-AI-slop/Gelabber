import type { TypingStyle } from "../ws/live.ts";
import "./typingDots.css";

/** The typing dots in a typist's style. The text beside them says who. */
export function TypingDots({ style }: { style: TypingStyle }) {
  return (
    <span className={`typing-dots typing-dots--${style}`} aria-hidden="true">
      <i />
      <i />
      <i />
    </span>
  );
}
