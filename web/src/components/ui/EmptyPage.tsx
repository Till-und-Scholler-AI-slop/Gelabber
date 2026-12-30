import type { ReactNode } from "react";

import "./ui.css";

/** A page or list with nothing on it: one sentence in the middle, and under
 * it the buttons that change that. */
export function EmptyPage({
  title,
  heading: Heading = "p",
  children,
}: {
  title: ReactNode;
  /** `h1` where it is the whole page and names it. */
  heading?: "h1" | "p";
  children?: ReactNode;
}) {
  return (
    <div className="ui-empty-page">
      <Heading>{title}</Heading>
      {children ? <div className="ui-empty-page__do">{children}</div> : null}
    </div>
  );
}
